use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::{Service, backend::Backend, mock_google::Google};

impl Service {
    async fn as_app(&self, method: Method, body: Value, token: &str) -> StatusCode {
        let request = self.http.request(method, format!("{}/api/push", self.url)).bearer_auth(token).json(&body);
        request.send().await.unwrap().status()
    }

    /// Sends the messages that wait. A Worker does it after the answer, so this waits for it.
    async fn pushes(&self, google: &Google) -> Vec<Value> {
        match &self.backend {
            Backend::Server { app, .. } => cfbrello::push::run(app).await.unwrap(),
            Backend::Worker { .. } => tokio::time::sleep(Duration::from_secs(1)).await,
        }
        std::mem::take(&mut google.data().pushes)
    }
}

#[tokio::test]
async fn firebase_only_wakes_the_app() {
    let (mut service, google) = Service::start_with_google().await;
    let team = service.team("Band").await;
    let (_, list) = service.team_board(team).await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let (anna_id, cookie) = (anna.id().await, anna.cookie);
    let owner = std::mem::replace(&mut service.cookie, cookie);

    let keys = service.get("/api/push?package=dev.cofob.cfbrello").await;
    assert_eq!(
        keys,
        json!({ "project_id": "board-push", "sender_id": "123", "app_id": "1:123:android:1", "api_key": "key" })
    );
    let other = service.request(Method::GET, "/api/push?package=other").send().await.unwrap();
    assert_eq!(other.status(), StatusCode::NOT_FOUND);

    let token = service.app_token().await;
    assert_eq!(service.as_app(Method::PUT, json!({ "id": "" }), &token).await, StatusCode::BAD_REQUEST);
    assert_eq!(service.as_app(Method::PUT, json!({ "id": "phone" }), &token).await, StatusCode::NO_CONTENT);
    service.cookie = owner;
    let give = async |title: &str| {
        service.post("/api/cards", json!({ "list_id": list, "title": title, "assignee_ids": [anna_id] })).await;
    };
    assert!(service.pushes(&google).await.is_empty());
    give("Secret song").await;
    // Nothing in the message says what happened, or to whom.
    let only = [json!({
        "fid": "phone",
        "data": { "sync": "1" },
        "android": { "priority": "HIGH", "ttl": "86400s", "collapse_key": "sync" },
    })];
    assert_eq!(service.pushes(&google).await, only);
    assert!(service.pushes(&google).await.is_empty());

    // Own changes wake nobody, and a message that failed comes later.
    service.card("Own").await;
    assert!(service.pushes(&google).await.is_empty());
    google.data().push_error = Some((503, "UNAVAILABLE"));
    give("Second").await;
    assert!(service.pushes(&google).await.is_empty());
    google.data().push_error = None;
    if let Backend::Server { app, .. } = &service.backend {
        assert!(service.pushes(&google).await.is_empty());
        let now = "UPDATE push_device SET wake_at = 0 WHERE wake_at > unixepoch() + 50";
        app.db.run(cfbrello::db::Statement { sql: now.into(), params: Vec::new() }).await.unwrap();
        assert_eq!(service.pushes(&google).await, only);
    }

    // The same phone after another sign-in, and then without the app.
    service.cookie = service.sign_in_cookie("anna").await;
    let second = service.app_token().await;
    assert_eq!(service.as_app(Method::PUT, json!({ "id": "phone" }), &second).await, StatusCode::NO_CONTENT);
    service.cookie = service.sign_in_cookie("owner").await;
    let give = async |title: &str| {
        service.post("/api/cards", json!({ "list_id": list, "title": title, "assignee_ids": [anna_id] })).await;
    };
    give("Third").await;
    assert_eq!(service.pushes(&google).await.len(), 1);
    google.data().push_error = Some((404, "UNREGISTERED"));
    give("Fourth").await;
    assert!(service.pushes(&google).await.is_empty());
    google.data().push_error = None;
    give("Fifth").await;
    assert!(service.pushes(&google).await.is_empty());

    // A sign-out of the app ends the messages.
    assert_eq!(service.as_app(Method::PUT, json!({ "id": "phone" }), &second).await, StatusCode::NO_CONTENT);
    let revoke = service.http.post(format!("{}/oauth/revoke", service.url)).form(&[("token", &second)]);
    assert_eq!(revoke.send().await.unwrap().status(), StatusCode::OK);
    give("Sixth").await;
    assert!(service.pushes(&google).await.is_empty());
}
