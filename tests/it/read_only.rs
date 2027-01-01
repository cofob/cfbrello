use reqwest::{Method, Response, StatusCode, header};
use serde_json::json;

use super::Service;

async fn frozen(answer: Response) {
    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.headers()[header::RETRY_AFTER], "600");
    let body: serde_json::Value = answer.json().await.unwrap();
    assert!(body["error"].as_str().unwrap().contains("read-only"));
}

#[tokio::test]
async fn freeze_preserves_reads_and_stops_writes_and_jobs() {
    let (mut service, google) = Service::prepare_mode("owner", true).await;
    service.cookie = "cfbrello-session=fixture-session".into();
    let mcp = |name, arguments| {
        service.http.post(format!("{}/mcp", service.url)).bearer_auth("fixture-mcp")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": arguments}}))
    };

    let health = service.request(Method::GET, "/healthz").send().await.unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    let card = service.request(Method::GET, "/api/cards/42").send().await.unwrap();
    assert!(!card.headers().contains_key(header::SET_COOKIE));
    assert_eq!(super::json(card).await["title"], "Keep this card");
    let read = super::json(mcp("get_card", json!({"card_id": 42})).send().await.unwrap()).await;
    assert_eq!(read["result"]["structuredContent"]["title"], "Keep this card");
    let read = super::json(mcp("read_updates", json!({})).send().await.unwrap()).await;
    assert_eq!(read["result"]["isError"], false);

    frozen(service.request(Method::POST, "/api/cards").send().await.unwrap()).await;
    frozen(service.request(Method::GET, "/auth/login").send().await.unwrap()).await;
    frozen(service.request(Method::POST, "/api/google/sync").send().await.unwrap()).await;
    frozen(mcp("create_card", json!({"title": "New", "list_id": 1})).send().await.unwrap()).await;
    service.backend.clean_up().await;
    assert!(service.get("/api/cards/42").await["archived_at"].is_null());
    assert_eq!(service.get("/api/google").await["synced_at"], 0);
    assert_eq!(google.data().writes, 0);
}
