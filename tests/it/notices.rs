use cfbrello::db::Statement;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::{Service, backend::Backend, people::Person};

impl Service {
    /// Sends all mails that wait, without the usual delay. Returns false if the backend has no mails.
    async fn send_mails(&self) -> bool {
        let Backend::Server { app, .. } = &self.backend else { return false };
        let now = "UPDATE notification SET mail_after = 0 WHERE mail_after IS NOT NULL";
        app.db.run(Statement { sql: now.into(), params: Vec::new() }).await.unwrap();
        cfbrello::notify::run(app).await.unwrap();
        true
    }
}

/// The kinds and the cards of the notifications, the newest first.
async fn notices(person: &Person<'_>) -> Vec<(String, i64)> {
    let found = person.get("/api/notifications").await;
    let one =
        |notice: &Value| (notice["kind"].as_str().unwrap().to_owned(), notice["card_id"].as_i64().unwrap_or_default());
    found["notifications"].as_array().unwrap().iter().map(one).collect()
}

fn kinds(found: &[(String, i64)]) -> Vec<&str> {
    found.iter().map(|(kind, _)| kind.as_str()).collect()
}

#[tokio::test]
async fn people_hear_about_their_cards() {
    let service = Service::start().await;
    let team = service.team("Band").await;
    let (_, list) = service.team_board(team).await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let boris = service.join("boris", json!({ "team_id": team })).await;
    let stranger = service.join("stranger", json!({})).await;
    let (anna_id, stranger_id) = (anna.id().await, stranger.id().await);

    let new = json!({ "list_id": list, "title": "Song", "assignee_ids": [anna_id, 1], "description": "For @boris and @stranger" });
    let card = service.post("/api/cards", new).await;
    assert_eq!(card["assignees"].as_array().unwrap().len(), 2);
    let id = card["id"].as_i64().unwrap();
    assert_eq!(notices(&anna).await, [("assigned".to_owned(), id)]);
    assert_eq!(notices(&boris).await, [("mentioned".to_owned(), id)]);
    // Nobody hears about own changes or about cards that they cannot see.
    assert!(notices(&service.owner()).await.is_empty());
    assert!(notices(&stranger).await.is_empty());
    let path = format!("/api/cards/{id}");
    let wrong = service.owner().status(Method::PATCH, &path, &json!({ "assignee_ids": [stranger_id] })).await;
    assert_eq!(wrong, StatusCode::BAD_REQUEST);

    // A mention is enough, without a second notification about the comment.
    boris.post(&format!("{path}/comments"), json!({ "body": "@anna listen" })).await;
    assert_eq!(kinds(&notices(&anna).await), ["mentioned", "assigned"]);
    assert_eq!(kinds(&notices(&service.owner()).await), ["commented"]);
    assert_eq!(anna.get("/api/me").await["unread"], 2);
    // Who writes hears the answers, until they do not want it.
    assert_eq!(boris.get(&path).await["watching"], true);
    service.post(&format!("{path}/comments"), json!({ "body": "Good" })).await;
    assert_eq!(kinds(&notices(&boris).await), ["commented", "mentioned"]);
    assert!(boris.status(Method::PUT, &format!("{path}/watch"), &json!({ "on": false })).await.is_success());
    service.post(&format!("{path}/comments"), json!({ "body": "Very good" })).await;
    assert_eq!(notices(&boris).await.len(), 2);

    assert!(anna.status(Method::POST, "/api/notifications/read", &json!({ "card_id": id })).await.is_success());
    assert_eq!(anna.get("/api/me").await["unread"], 0);
    assert_eq!(boris.get("/api/me").await["unread"], 2);

    // Without access, the old notifications also tell nothing.
    let leave = format!("/api/teams/{team}/members/{}", boris.id().await);
    assert!(boris.status(Method::DELETE, &leave, &json!({})).await.is_success());
    assert!(notices(&boris).await.is_empty());
    // A card in an Inbox is only for one person.
    let back = service.post(&format!("{path}/move"), json!({ "list_id": 1 })).await;
    assert_eq!(back["assignees"].as_array().unwrap().len(), 1);
    assert_eq!(back["assignees"][0]["id"], 1);
}

#[tokio::test]
async fn mails_bring_notifications_together() {
    let service = Service::start().await;
    let team = service.team("Band").await;
    let (_, list) = service.team_board(team).await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let anna_id = anna.id().await;
    let card = async |title: &str| {
        let new = json!({ "list_id": list, "title": title, "assignee_ids": [anna_id] });
        service.post("/api/cards", new).await["id"].as_i64().unwrap()
    };
    let (first, second) = (card("<b>Song</b>").await, card("Dance").await);
    if !service.send_mails().await {
        return;
    }
    let mails = service.mails.all();
    assert_eq!(mails.len(), 1);
    let mail = mails[0].replace("=\n", "").replace("=3D", "=");
    assert!(mail.contains("To: anna@example.com") && mail.contains("Subject: 2 notifications"), "{mail}");
    assert!(mail.contains(&format!("/?card={first}")) && mail.contains(&format!("/?card={second}")), "{mail}");
    assert!(mail.contains("&lt;b&gt;Song"), "{mail}");
    assert!(mail.contains("List-Unsubscribe-Post: List-Unsubscribe=One-Click"), "{mail}");

    // What the person read needs no mail, and what they do not want too.
    card("Read").await;
    assert!(anna.status(Method::POST, "/api/notifications/read", &json!({})).await.is_success());
    service.send_mails().await;
    assert_eq!(service.mails.all().len(), 1);
    let choice = json!({ "assigned": false });
    assert!(anna.status(Method::PUT, "/api/mail", &choice).await.is_success());
    card("Quiet").await;
    service.send_mails().await;
    assert_eq!(service.mails.all().len(), 1);

    // The link in the mail needs no sign-in.
    let header = mail.split("List-Unsubscribe: <").nth(1).unwrap().split('>').next().unwrap();
    let path = header.split_once("/api/").unwrap().1.replace(['\n', ' '], "");
    assert!(service.nobody().status(Method::POST, &format!("/api/{path}"), &json!({})).await.is_success());
    assert_eq!(anna.get("/api/mail").await["commented"], false);
    let wrong = service.nobody().status(Method::POST, "/api/stop-mail/wrong", &json!({})).await;
    assert_eq!(wrong, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn invitations_have_a_link_also_without_mail() {
    let service = Service::start().await;
    let invite = async |email: &str| service.post("/api/invitations", json!({ "email": email })).await;
    let good = invite("anna@example.com").await;
    assert_eq!(good["mailed"], true);
    // Only the server has a mail server that the test can ask.
    let smtp = matches!(service.backend, Backend::Server { .. });
    assert!(good["url"].as_str().unwrap().contains("/invite/"));
    // The mail server refuses this one, and the link still works.
    let failed = invite("nobody@example.com").await;
    assert_eq!(failed["mailed"], !smtp);
    let token = failed["url"].as_str().unwrap().rsplit_once('/').unwrap().1.to_owned();
    assert_eq!(service.sign_in_as("anna", &format!("invitation={token}")).await.status(), 303);
    let wrong =
        service.owner().status(Method::POST, "/api/invitations", &json!({ "email": "a@b.c\nBcc: d@e.f" })).await;
    assert_eq!(wrong, StatusCode::BAD_REQUEST);
    assert!(service.owner().status(Method::POST, "/api/mail/test", &json!({})).await.is_success());
    if smtp {
        let mails = service.mails.all();
        assert_eq!(mails.len(), 2);
        assert!(mails[0].contains("To: anna@example.com"));
    }
}

#[tokio::test]
async fn public_boards_show_only_what_they_should() {
    let service = Service::start().await;
    let team = service.team("Band").await;
    let (board, list) = service.team_board(team).await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let secret = service.card("Secret").await;
    // The card comes from a private list, with a comment, a file, and a person.
    let card = service.card("Song").await;
    let path = format!("/api/cards/{card}");
    service.post(&format!("{path}/move"), json!({ "list_id": list })).await;
    let patch =
        json!({ "assignee_ids": [anna.id().await], "description": format!("After #{secret}"), "due": "2027-01-01" });
    assert!(service.owner().status(Method::PATCH, &path, &patch).await.is_success());
    let comment = anna.post(&format!("{path}/comments"), json!({ "body": "Nice comment" })).await["id"].clone();
    let sketch = anna.request(Method::POST, &format!("/api/comments/{comment}/attachments?name=sketch.txt")).body("s");
    let sketch = crate::json(sketch.send().await.unwrap()).await["id"].as_i64().unwrap();
    let upload = service.request(Method::POST, &format!("{path}/attachments?name=a.txt")).body("content");
    let file = crate::json(upload.send().await.unwrap()).await["id"].as_i64().unwrap();

    let access = format!("/api/boards/{board}/access");
    let nobody = service.nobody();
    let set = async |public: Value| {
        let request = service.request(Method::PATCH, &access).json(&json!({ "public": public }));
        crate::json(request.send().await.unwrap()).await["public"].clone()
    };
    let key = set(json!({ "on": true })).await["key"].as_str().unwrap().to_owned();
    assert!(key.len() > 40);
    let open = format!("/api/public/{key}");
    // Other people on the board know that it is public, but do not get the address.
    assert_eq!(anna.get(&access).await["public"]["key"], "");

    let view = nobody.get(&open).await;
    assert_eq!(view["lists"][0]["cards"][0]["title"], "Song");
    let details = nobody.get(&format!("{open}/cards/{card}")).await;
    assert_eq!((&details["due"], &details["files"][0]["name"]), (&json!("2027-01-01"), &json!("a.txt")));
    for hidden in ["Anna", "anna", "Owner", "Nice comment", "sketch", "Secret", "Inbox", "team", "example.com"] {
        assert!(!view.to_string().contains(hidden) && !details.to_string().contains(hidden), "{hidden}: {details}");
    }
    assert_eq!((&details["comments"], &details["history"]), (&json!(0), &json!([])));
    let get = async |path: &str| nobody.status(Method::GET, path, &json!({})).await;
    assert_eq!(get(&format!("{open}/files/{file}/a.txt")).await, StatusCode::OK);
    assert_eq!(get(&format!("{open}/files/{sketch}/sketch.txt")).await, StatusCode::NOT_FOUND);
    assert_eq!(get(&format!("{open}/cards/{secret}")).await, StatusCode::NOT_FOUND);
    assert_eq!(get("/api/public/wrong").await, StatusCode::NOT_FOUND);
    assert_eq!(nobody.status(Method::POST, &open, &json!({})).await, StatusCode::METHOD_NOT_ALLOWED);

    // An open page asks often, and gets an answer only after a change.
    let answer = nobody.request(Method::GET, &open).send().await.unwrap();
    let tag = answer.headers()["etag"].clone();
    assert_eq!(answer.headers()["x-robots-tag"], "noindex");
    let again = nobody.request(Method::GET, &open).header("if-none-match", tag).send().await.unwrap();
    assert_eq!(again.status(), StatusCode::NOT_MODIFIED);

    set(json!({ "comments": true })).await;
    assert_eq!(get(&format!("{open}/files/{sketch}/sketch.txt")).await, StatusCode::OK);
    set(json!({ "comments": true, "people": true, "history": true, "files": false })).await;
    let details = nobody.get(&format!("{open}/cards/{card}")).await;
    assert_eq!(details["discussion"][0]["author"], "Anna");
    assert_eq!(details["assignees"], json!(["Anna"]));
    let history = details["history"].to_string();
    assert!(history.contains("assigned") && !history.contains("Inbox") && !history.contains("a.txt"), "{history}");
    assert!(!details.to_string().contains("example.com") && !details.to_string().contains("handle"));
    assert_eq!(details["files"], json!([]));
    assert_eq!(get(&format!("{open}/files/{file}/a.txt")).await, StatusCode::NOT_FOUND);

    // What is in the archive is not public anymore.
    assert!(service.owner().status(Method::PATCH, &path, &json!({ "archived": true })).await.is_success());
    assert_eq!(get(&format!("{open}/cards/{card}")).await, StatusCode::NOT_FOUND);

    let new = set(json!({ "new_key": true })).await["key"].as_str().unwrap().to_owned();
    assert_eq!(get(&open).await, StatusCode::NOT_FOUND);
    let open = format!("/api/public/{new}");
    assert_eq!(get(&open).await, StatusCode::OK);
    let settings = json!({ "public_boards": false });
    assert!(service.owner().status(Method::PUT, "/api/settings", &settings).await.is_success());
    assert_eq!(get(&open).await, StatusCode::NOT_FOUND);
    assert!(service.owner().status(Method::PUT, "/api/settings", &json!({})).await.is_success());
    assert_eq!(get(&open).await, StatusCode::OK);
    set(json!({ "on": false })).await;
    assert_eq!(get(&open).await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn cards_of_tomorrow_remind_their_people() {
    let service = Service::start().await;
    let team = service.team("Band").await;
    let (_, list) = service.team_board(team).await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    // The reminder comes in the morning, so the test looks for a zone where it is the middle of the day.
    let now = jiff::Timestamp::now();
    let hour = |zone: &str| now.in_tz(zone).unwrap().hour();
    let zones = ["UTC", "Asia/Tokyo", "America/New_York", "Pacific/Honolulu", "Asia/Dubai"];
    let zone = zones.into_iter().find(|zone| (10..23).contains(&hour(zone))).unwrap();
    let set = json!({ "time_zone": zone });
    assert!(anna.status(Method::PUT, "/api/time-zone", &set).await.is_success());
    let day = |days: i64| (now.in_tz(zone).unwrap().date() + jiff::ToSpan::days(days)).to_string();
    let people = json!([anna.id().await]);
    for (title, due) in [("Tomorrow", day(1)), ("Later", day(2)), ("Today", day(0))] {
        let new = json!({ "list_id": list, "title": title, "due": due, "assignee_ids": people });
        anna.post("/api/cards", new).await;
    }
    assert!(notices(&anna).await.is_empty());
    // The second run finds nothing new.
    for _ in 0..2 {
        match &service.backend {
            Backend::Server { app, .. } => cfbrello::notify::run(app).await.unwrap(),
            Backend::Worker { .. } => service.backend.clean_up().await,
        }
    }
    let found = anna.get("/api/notifications").await;
    assert_eq!(found["notifications"].as_array().unwrap().len(), 1, "{found}");
    assert_eq!(
        (&found["notifications"][0]["kind"], &found["notifications"][0]["card"]),
        (&json!("due"), &json!("Tomorrow"))
    );
}
