use std::time::Duration;

use base64::{Engine, prelude::BASE64_STANDARD};
use rmcp::{
    ClientLifecycleMode, ClientServiceExt, RoleClient,
    model::{CallToolRequestParams, CallToolResult, ClientConfig, ContentBlock, ProtocolVersion},
    service::RunningService,
    transport::{StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig},
};
use serde_json::{Value, json};

use crate::{Service, json};

type Client = RunningService<RoleClient, ClientConfig>;

async fn connect(service: &Service, write: bool, version: ProtocolVersion) -> Client {
    let config = StreamableHttpClientTransportConfig::with_uri(format!("{}/mcp", service.url))
        .auth_header(service.access_token(write).await);
    // Old clients start with `initialize`, new ones with `server/discover`.
    let mode = match version == ProtocolVersion::V_2026_07_28 {
        true => ClientLifecycleMode::Discover { preferred_versions: vec![version.clone()] },
        false => ClientLifecycleMode::Initialize,
    };
    let info = ClientConfig::default().with_protocol_version(version);
    info.serve_with_lifecycle(StreamableHttpClientTransport::from_config(config), mode).await.unwrap()
}

async fn call(client: &Client, name: &'static str, arguments: Value) -> CallToolResult {
    let arguments = arguments.as_object().unwrap().clone();
    client.call_tool(CallToolRequestParams::new(name).with_arguments(arguments)).await.unwrap()
}

/// Calls a tool that must succeed, and returns its structured result.
async fn ok(client: &Client, name: &'static str, arguments: Value) -> Value {
    let result = call(client, name, arguments).await;
    assert_ne!(result.is_error, Some(true), "{name}: {result:?}");
    result.structured_content.unwrap()
}

#[tokio::test]
async fn tools_work_with_old_and_new_protocols() {
    for version in [ProtocolVersion::V_2026_07_28, ProtocolVersion::V_2025_11_25] {
        let service = Service::start().await;
        let client = connect(&service, true, version).await;
        let tools = client.list_all_tools().await.unwrap();
        let without_schema: Vec<_> =
            tools.iter().filter(|tool| tool.output_schema.is_none()).map(|tool| &tool.name).collect();
        assert_eq!(without_schema, ["get_attachment"]);
        assert!(tools.iter().all(|tool| tool.description.is_some() && tool.annotations.is_some()));

        let board = ok(&client, "create_board", json!({ "name": "Work", "lists": ["To do", "Done"] })).await;
        let view = ok(&client, "get_board", json!({ "board_id": board["id"] })).await;
        let [todo, done] = [0, 1].map(|index| view["lists"][index]["id"].clone());
        let label = ok(&client, "save_label", json!({ "name": "Bug", "color": "red" })).await;
        let new = json!({ "list_id": todo, "title": "Fix it", "due": "2027-01-01", "label_ids": [label["id"]] });
        let card = ok(&client, "create_card", new).await["id"].clone();
        ok(&client, "move_card", json!({ "card_id": card, "list_id": done })).await;
        ok(&client, "add_comment", json!({ "card_id": card, "body": "It works" })).await;
        let items = json!([{ "text": "one" }, { "text": "two", "done": true }]);
        let list = ok(&client, "set_checklist", json!({ "card_id": card, "name": "Steps", "items": items })).await;
        ok(&client, "check_item", json!({ "item_id": list["items"][0]["id"], "done": true })).await;
        let wrong = call(&client, "update_card", json!({ "card_id": card, "due": "tomorrow" })).await;
        assert_eq!(wrong.is_error, Some(true));

        let details = ok(&client, "get_card", json!({ "card_id": card })).await;
        assert_eq!((&details["list"], &details["checklist_done"]), (&json!("Done"), &json!(2)));
        assert_eq!(details["history"][0]["actor"], "mcp:Test");
        assert_eq!(ok(&client, "search_cards", json!({ "query": "works" })).await["cards"][0]["id"], card);
        assert_eq!(ok(&client, "list_due_cards", json!({ "to": "2027-01-01" })).await["cards"][0]["id"], card);
        client.cancel().await.unwrap();
    }
}

#[tokio::test]
async fn readers_cannot_write() {
    let service = Service::start().await;
    for version in [ProtocolVersion::V_2026_07_28, ProtocolVersion::V_2025_11_25] {
        let client = connect(&service, false, version).await;
        let tools = client.list_all_tools().await.unwrap();
        assert_eq!(tools.len(), 7);
        let new = json!({ "list_id": 1, "title": "x" }).as_object().unwrap().clone();
        assert!(client.call_tool(CallToolRequestParams::new("create_card").with_arguments(new)).await.is_err());
        assert_eq!(ok(&client, "list_boards", json!({})).await["inbox"]["cards"], json!([]));
    }
}

#[tokio::test]
async fn attachments_go_in_and_out() {
    let service = Service::start().await;
    let client = connect(&service, true, ProtocolVersion::V_2026_07_28).await;
    let card = service.card("Task").await;
    let data = BASE64_STANDARD.encode("hello");
    let file = ok(&client, "add_attachment", json!({ "card_id": card, "name": "a.txt", "data": data })).await;
    let result = call(&client, "get_attachment", json!({ "attachment_id": file["id"] })).await;
    assert_eq!(result.content[1].as_text().unwrap().text, "hello");
    let ContentBlock::ResourceLink(link) = &result.content[0] else { panic!("the first block is a link") };
    assert_eq!(service.http.get(&link.uri).send().await.unwrap().text().await.unwrap(), "hello");

    let upload = ok(&client, "create_upload_url", json!({ "card_id": card, "name": "b.png" })).await;
    let url = upload["url"].as_str().unwrap();
    let put = || service.http.put(url).body("image").send();
    let image = json(put().await.unwrap()).await;
    assert_eq!(image["mime"], "image/png");
    assert_eq!(put().await.unwrap().status(), 404);
    let result = call(&client, "get_attachment", json!({ "attachment_id": image["id"] })).await;
    assert_eq!(result.content[1].as_image().unwrap().data, BASE64_STANDARD.encode("image"));

    let private = json!({ "card_id": card, "name": "x", "url": "https://169.254.169.254/latest" });
    assert_eq!(call(&client, "add_attachment", private).await.is_error, Some(true));
}

#[tokio::test]
async fn resources_can_be_read_and_watched() {
    use rmcp::model::{ReadResourceRequestParams, SubscriptionFilter};

    let service = Service::start().await;
    let client = connect(&service, true, ProtocolVersion::V_2026_07_28).await;
    let card = service.card("Task").await;
    let uri = format!("cfbrello://cards/{card}");
    let result = client.read_resource(ReadResourceRequestParams::new(&uri)).await.unwrap();
    assert!(serde_json::to_string(&result).unwrap().contains("Task"));
    assert!(client.read_resource(ReadResourceRequestParams::new("cfbrello://cards/99")).await.is_err());

    let filter = SubscriptionFilter::builder().resource_subscription(&uri).build();
    let mut subscription = client.listen(filter).await.unwrap();
    service.card("Another").await;
    service.post(&format!("/api/cards/{card}/comments"), json!({ "body": "x" })).await;
    let event = tokio::time::timeout(Duration::from_secs(5), subscription.next()).await.unwrap();
    assert!(format!("{event:?}").contains(&uri));
}
