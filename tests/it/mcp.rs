use std::time::Duration;

use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::Method;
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
        let new = json!({ "list_id": todo, "title": "Next", "description": format!("After #{card}") });
        ok(&client, "create_card", new).await;
        let details = ok(&client, "get_card", json!({ "card_id": card })).await;
        assert_eq!(details["mentioned_in"][0]["title"], "Next");
        assert_eq!(ok(&client, "search_cards", json!({ "query": "works" })).await["cards"][0]["id"], card);
        assert_eq!(ok(&client, "list_due_cards", json!({ "to": "2027-01-01" })).await["cards"][0]["id"], card);
        client.cancel().await.unwrap();
    }
}

#[tokio::test]
async fn many_cards_change_at_once() {
    let service = Service::start().await;
    let client = connect(&service, true, ProtocolVersion::V_2026_07_28).await;
    let titles = |cards: &Value| -> Vec<String> {
        cards.as_array().unwrap().iter().map(|card| card["title"].as_str().unwrap().to_owned()).collect()
    };
    let board = ok(&client, "create_board", json!({ "name": "Work", "lists": ["To do", "Done"] })).await["id"].clone();
    let lists = async |board: &Value| ok(&client, "get_board", json!({ "board_id": board })).await["lists"].clone();
    let first = lists(&board).await;
    let [todo, done] = [0, 1].map(|index| first[index]["id"].clone());
    ok(&client, "update_list", json!({ "list_id": done, "collects_done": true, "mark_cards": "done" })).await;

    let new: Vec<_> = ["a", "b", "c", "d"].map(|title| json!({ "list_id": todo, "title": title })).into();
    let cards = ok(&client, "create_cards", json!({ "cards": new })).await["cards"].clone();
    assert_eq!(titles(&cards), ["a", "b", "c", "d"]);
    let id = |index: usize| cards[index]["id"].clone();
    ok(&client, "move_cards", json!({ "card_ids": [id(3), id(2)], "list_id": todo, "before_card_id": id(0) })).await;
    assert_eq!(titles(&lists(&board).await[0]["cards"]), ["d", "c", "a", "b"]);

    // One wrong change stops all of them, and the answer names it.
    let wrong = json!([{ "card_id": id(0), "title": "x" }, { "card_id": id(1), "due": "soon" }]);
    let result = call(&client, "update_cards", json!({ "cards": wrong })).await;
    assert!(result.content[0].as_text().unwrap().text.starts_with(&format!("Card {}:", id(1))));
    assert_eq!(titles(&lists(&board).await[0]["cards"]), ["d", "c", "a", "b"]);

    // Both cards go to the list for done cards, in their order.
    let changes = json!([{ "card_id": id(1), "done": true }, { "card_id": id(0), "done": true, "due": "2027-02-01" }]);
    ok(&client, "update_cards", json!({ "cards": changes })).await;
    let now = lists(&board).await;
    assert_eq!(
        (titles(&now[0]["cards"]), titles(&now[1]["cards"])),
        (vec!["d".into(), "c".into()], vec!["b".into(), "a".into()])
    );

    let find = async |filter: Value| titles(&ok(&client, "search_cards", filter).await["cards"]);
    assert_eq!(find(json!({ "board_id": board, "due_from": "2027-01-01", "done": true })).await, ["a"]);
    assert_eq!(find(json!({ "query": "d", "list_id": todo })).await, ["d"]);
    assert_eq!(find(json!({ "query": "d", "done": true })).await, [""; 0]);
    ok(&client, "update_card", json!({ "card_id": id(3), "archived": true })).await;
    assert_eq!(find(json!({ "archived": true })).await, ["d"]);
    assert_eq!(titles(&ok(&client, "list_archive", json!({})).await["cards"]), ["d"]);

    let changes =
        ok(&client, "list_changes", json!({ "since": "2020-01-01T03:00:00+03:00", "board_id": board, "limit": 1 }));
    let changes = changes.await["changes"].clone();
    assert_eq!(
        (&changes[0]["kind"], &changes[0]["card"], &changes[0]["board"]),
        (&json!("archived"), &json!("d"), &json!("Work"))
    );
    assert_eq!(ok(&client, "list_changes", json!({ "since": "2100-01-01T00:00:00Z" })).await["changes"], json!([]));
}

#[tokio::test]
async fn cards_and_boards_can_be_copied() {
    let service = Service::start().await;
    let client = connect(&service, true, ProtocolVersion::V_2026_07_28).await;
    let board =
        ok(&client, "create_board", json!({ "name": "Template", "lists": ["First", "Last"] })).await["id"].clone();
    let view = ok(&client, "get_board", json!({ "board_id": board })).await;
    let list = view["lists"][1]["id"].clone();
    ok(&client, "update_list", json!({ "list_id": list, "collects_done": true })).await;
    let label = ok(&client, "save_label", json!({ "name": "Bug", "color": "red" })).await["id"].clone();
    let new =
        json!({ "list_id": list, "title": "Card", "description": "Text", "due": "2027-01-01", "label_ids": [label] });
    let card = ok(&client, "create_card", new).await["id"].clone();
    for name in ["One", "Two"] {
        let items = json!([{ "text": format!("{name} 1"), "done": true }, { "text": format!("{name} 2") }]);
        ok(&client, "set_checklist", json!({ "card_id": card, "name": name, "items": items })).await;
    }
    ok(&client, "update_card", json!({ "card_id": card, "done": true })).await;

    let copy = ok(&client, "copy_card", json!({ "card_id": card, "list_id": 1, "title": "Copy" })).await;
    let copy = ok(&client, "get_card", json!({ "card_id": copy["id"] })).await;
    assert_eq!((&copy["title"], &copy["description"], &copy["done"]), (&json!("Copy"), &json!("Text"), &json!(false)));
    assert_eq!((&copy["due"], &copy["labels"][0]["id"]), (&json!("2027-01-01"), &label));
    assert_eq!(copy["checklists"][1]["items"][1]["text"], "Two 2");
    assert_eq!((&copy["checklist_total"], &copy["checklist_done"]), (&json!(4), &json!(0)));

    let new = json!({ "board_id": board, "name": "New", "with_cards": true });
    let new = ok(&client, "copy_board", new).await["id"].clone();
    let view = ok(&client, "get_board", json!({ "board_id": new })).await;
    assert_eq!((&view["name"], &view["lists"][0]["name"]), (&json!("New"), &json!("First")));
    assert_eq!(
        (&view["lists"][1]["collects_done"], &view["lists"][1]["cards"][0]["title"]),
        (&json!(true), &json!("Card"))
    );
    ok(&client, "update_board", json!({ "board_id": new, "before_board_id": board })).await;
    assert_eq!(ok(&client, "list_boards", json!({})).await["boards"][0]["id"], new);

    let comment = ok(&client, "add_comment", json!({ "card_id": card, "body": "x" })).await["id"].clone();
    let change = |id: &Value| json!({ "comment_id": id, "body": "y" });
    assert_eq!(ok(&client, "update_comment", change(&comment)).await["body"], "y");
    let other = service.post(&format!("/api/cards/{card}/comments"), json!({ "body": "mine" })).await["id"].clone();
    assert_eq!(call(&client, "update_comment", change(&other)).await.is_error, Some(true));
}

#[tokio::test]
async fn readers_cannot_write() {
    let service = Service::start().await;
    for version in [ProtocolVersion::V_2026_07_28, ProtocolVersion::V_2025_11_25] {
        let client = connect(&service, false, version).await;
        let tools = client.list_all_tools().await.unwrap();
        assert_eq!(tools.len(), 12);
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

#[tokio::test]
async fn each_connection_reads_its_own_updates() {
    let service = Service::start().await;
    let first = connect(&service, true, ProtocolVersion::V_2026_07_28).await;
    // It has the same name, but it is another connection, and it can only read.
    let second = connect(&service, false, ProtocolVersion::V_2026_07_28).await;
    let read = async |client: &Client, input: Value| {
        let updates = ok(client, "read_updates", input).await;
        let kinds = updates["changes"].as_array().unwrap().iter();
        let kinds: Vec<String> = kinds.map(|change| change["kind"].as_str().unwrap().to_owned()).collect();
        (kinds, updates["more"].as_bool().unwrap())
    };
    let nothing = || (Vec::<String>::new(), false);
    let one = |kind: &str| (vec![kind.to_owned()], false);

    let card = service.card("Task").await;
    assert_eq!(read(&first, json!({})).await, one("created"));
    assert_eq!(read(&first, json!({})).await, nothing());
    ok(&first, "add_comment", json!({ "card_id": card, "body": "mine" })).await;
    let upload = ok(&first, "create_upload_url", json!({ "card_id": card, "name": "b.png" })).await;
    json(service.http.put(upload["url"].as_str().unwrap()).body("image").send().await.unwrap()).await;
    assert_eq!(read(&first, json!({})).await, nothing());
    let all = ["created", "commented", "attachment_added"].map(str::to_owned).to_vec();
    assert_eq!(read(&second, json!({})).await, (all, false));

    let comment = service.post(&format!("/api/cards/{card}/comments"), json!({ "body": "Hello" })).await;
    let updates = ok(&first, "read_updates", json!({})).await;
    let change = &updates["changes"][0];
    assert_eq!(
        (&change["comment"], &change["actor"], &change["card"]),
        (&json!("Hello"), &json!("ui"), &json!("Task"))
    );
    let details = ok(&first, "get_card", json!({ "card_id": card })).await;
    assert_eq!(details["history"][0]["kind"], "attachment_added");
    let gone = service.request(Method::DELETE, &format!("/api/comments/{}", comment["id"])).send().await.unwrap();
    assert!(gone.status().is_success());
    assert_eq!(read(&second, json!({})).await, nothing());

    // The history of a deleted card goes away and its IDs come again, but nothing new gets lost.
    let label = service.post("/api/labels", json!({ "name": "Bug", "color": "red" })).await["id"].clone();
    for body in [json!({ "label_ids": [label] }), json!({ "archived": true })] {
        json(service.request(Method::PATCH, &format!("/api/cards/{card}")).json(&body).send().await.unwrap()).await;
    }
    let both = ["labels_changed", "archived"].map(str::to_owned).to_vec();
    assert_eq!(read(&first, json!({})).await, (both, false));
    service.request(Method::DELETE, &format!("/api/cards/{card}")).send().await.unwrap();
    assert_eq!(read(&first, json!({})).await, one("card_deleted"));
    for title in ["a", "b", "c"] {
        service.card(title).await;
    }
    assert_eq!(read(&first, json!({ "limit": 2 })).await, (vec!["created".to_owned(); 2], true));
    assert_eq!(read(&first, json!({ "limit": 2 })).await, one("created"));
    assert_eq!(read(&first, json!({})).await, nothing());

    let since = json!({ "since": "2020-01-01T03:00:00+03:00", "limit": 1 });
    assert_eq!(read(&first, since).await, (vec!["card_deleted".to_owned()], true));
    assert_eq!(read(&first, json!({})).await.0.len(), 3);
    assert_eq!(call(&first, "read_updates", json!({ "since": "yesterday" })).await.is_error, Some(true));
}

/// Each tool that changes something, with the weakest role that can use it.
fn write_tools(
    list: &Value,
    card: &Value,
    item: &Value,
    comment: &Value,
    board: i64,
) -> Vec<(&'static str, Value, usize)> {
    vec![
        ("create_board", json!({ "name": "B" }), 0),
        ("copy_board", json!({ "board_id": board, "name": "B" }), 1),
        ("update_board", json!({ "board_id": board, "name": "B" }), 4),
        ("create_list", json!({ "board_id": board, "name": "L" }), 3),
        ("update_list", json!({ "list_id": list, "name": "L" }), 3),
        ("create_card", json!({ "list_id": list, "title": "C" }), 3),
        ("update_card", json!({ "card_id": card, "title": "C" }), 3),
        ("move_card", json!({ "card_id": card, "list_id": list }), 3),
        ("create_cards", json!({ "cards": [{ "list_id": list, "title": "C" }] }), 3),
        ("update_cards", json!({ "cards": [{ "card_id": card, "title": "C" }] }), 3),
        ("move_cards", json!({ "card_ids": [card], "list_id": list }), 3),
        ("copy_card", json!({ "card_id": card }), 3),
        ("set_checklist", json!({ "card_id": card, "name": "L", "items": [] }), 3),
        ("check_item", json!({ "item_id": item, "done": true }), 3),
        ("save_label", json!({ "name": "L", "color": "red" }), 0),
        ("watch_card", json!({ "card_id": card, "watch": true }), 1),
        ("mark_notifications_read", json!({}), 0),
        ("add_comment", json!({ "card_id": card, "body": "Hi" }), 2),
        // The comment is from the owner.
        ("update_comment", json!({ "comment_id": comment, "body": "Hi" }), 5),
        ("add_attachment", json!({ "card_id": card, "name": "a.txt", "data": "YQ==" }), 3),
        ("create_upload_url", json!({ "card_id": card, "name": "a.txt" }), 3),
    ]
}

#[tokio::test]
async fn agents_have_the_rights_of_their_person() {
    let mut service = Service::start().await;
    let team = service.team("Band").await;
    let (board, list) = service.team_board(team).await;
    let card = service.post("/api/cards", json!({ "list_id": list, "title": "Song" })).await["id"].clone();
    let items = json!({ "name": "L", "items": [{ "text": "a" }] });
    let item = service.post(&format!("/api/cards/{card}/checklists"), items).await["items"][0]["id"].clone();
    let comment = service.post(&format!("/api/cards/{card}/comments"), json!({ "body": "Hi" })).await["id"].clone();
    let secret = service.card("Secret").await;
    let mut cookies = vec![service.join("stranger", json!({})).await.cookie];
    for role in ["viewer", "commenter", "editor", "admin"] {
        cookies.push(service.join(role, json!({ "board_id": board, "role": role })).await.cookie);
    }
    let owner = service.cookie.clone();
    for (role, cookie) in cookies.into_iter().enumerate() {
        service.cookie = cookie;
        let client = connect(&service, true, ProtocolVersion::V_2025_11_25).await;
        let tools = write_tools(&json!(list), &card, &item, &comment, board);
        if role == 0 {
            let writes = client.list_all_tools().await.unwrap().into_iter();
            let writes = writes.filter(|tool| tool.annotations.as_ref().unwrap().read_only_hint != Some(true));
            let mut names: Vec<_> = writes.map(|tool| tool.name.to_string()).collect();
            let mut tested: Vec<_> = tools.iter().map(|(name, ..)| name.to_string()).collect();
            names.sort();
            tested.sort();
            assert_eq!(names, tested);
        }
        for (name, arguments, need) in tools {
            let failed = call(&client, name, arguments).await.is_error == Some(true);
            assert_eq!(failed, role < need, "{name} with role {role}");
        }
        for name in ["list_boards", "search_cards", "list_archive", "list_changes", "read_updates", "list_due_cards"] {
            let text = ok(&client, name, json!({})).await.to_string();
            assert!(!text.contains("Secret"), "{name}: {text}");
            assert!(role > 0 || !text.contains("Band") && !text.contains("Song"), "{name}: {text}");
        }
        assert_eq!(call(&client, "get_card", json!({ "card_id": secret })).await.is_error, Some(true));
        client.cancel().await.unwrap();
    }
    service.cookie = owner;
}

#[tokio::test]
async fn agents_work_with_people() {
    let mut service = Service::start().await;
    let team = service.team("Band").await;
    let (_, list) = service.team_board(team).await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let (anna_id, cookie) = (anna.id().await, anna.cookie);
    let client = connect(&service, true, ProtocolVersion::V_2025_11_25).await;
    let teams = ok(&client, "list_teams", json!({})).await;
    assert_eq!(teams["teams"][0]["members"].as_array().unwrap().len(), 2);
    let new = json!({ "list_id": list, "title": "Song", "assignee_ids": [anna_id] });
    let card = ok(&client, "create_card", new).await;
    assert_eq!(card["assignees"][0]["handle"], "anna");
    let comment = json!({ "card_id": card["id"], "body": "", "with_files": true });
    let comment = ok(&client, "add_comment", comment).await["id"].clone();
    let file = json!({ "comment_id": comment, "name": "a.txt", "data": "YQ==" });
    assert_eq!(ok(&client, "add_attachment", file).await["comment_id"], comment);
    let link = ok(&client, "create_upload_url", json!({ "comment_id": comment, "name": "b.txt" })).await["url"].clone();
    let sent = service.http.put(link.as_str().unwrap()).body("b").send().await.unwrap();
    assert_eq!(crate::json(sent).await["comment_id"], comment);
    let both = json!({ "card_id": card["id"], "comment_id": comment, "name": "a.txt", "data": "YQ==" });
    assert_eq!(call(&client, "add_attachment", both).await.is_error, Some(true));
    assert_eq!(ok(&client, "search_cards", json!({ "assignee_id": anna_id })).await["cards"][0]["id"], card["id"]);
    client.cancel().await.unwrap();

    service.cookie = cookie;
    let client = connect(&service, true, ProtocolVersion::V_2025_11_25).await;
    let notices = ok(&client, "list_notifications", json!({})).await;
    // The newest is first. A comment without a text has none here either.
    let kinds: Vec<_> =
        notices["notifications"].as_array().unwrap().iter().map(|one| one["kind"].as_str().unwrap()).collect();
    assert_eq!((kinds, &notices["unread"]), (vec!["commented", "assigned"], &json!(2)));
    assert_eq!(notices["notifications"][0]["text"], Value::Null);
    // The agent of another person has its own name and that of the person.
    let history = ok(&client, "get_card", json!({ "card_id": card["id"] })).await["history"].clone();
    assert_eq!((&history[0]["actor"], &history[0]["author"]["handle"]), (&json!("mcp:Test"), &json!("owner")));
    assert_eq!(ok(&client, "mark_notifications_read", json!({})).await["unread"], 0);
    client.cancel().await.unwrap();
}
