use std::collections::BTreeSet;

use reqwest::{Method, RequestBuilder, StatusCode, header};
use serde_json::{Value, json};

use crate::{Service, cookie, json as read};

/// Somebody with a browser. Without a cookie, a stranger on the internet.
pub struct Person<'a> {
    pub service: &'a Service,
    pub cookie: String,
}

impl Person<'_> {
    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let request = self.service.http.request(method, format!("{}{path}", self.service.url));
        let request = request.header(header::ORIGIN, &self.service.url);
        if self.cookie.is_empty() { request } else { request.header(header::COOKIE, &self.cookie) }
    }

    pub async fn status(&self, method: Method, path: &str, body: &Value) -> StatusCode {
        self.request(method, path).json(body).send().await.unwrap().status()
    }

    pub async fn get(&self, path: &str) -> Value {
        read(self.request(Method::GET, path).send().await.unwrap()).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Value {
        read(self.request(Method::POST, path).json(&body).send().await.unwrap()).await
    }

    pub async fn id(&self) -> i64 {
        self.get("/api/me").await["user"]["id"].as_i64().unwrap()
    }
}

impl Service {
    pub fn nobody(&self) -> Person<'_> {
        Person { service: self, cookie: String::new() }
    }

    pub fn owner(&self) -> Person<'_> {
        Person { service: self, cookie: self.cookie.clone() }
    }

    /// Invites a person, who then signs in with the link.
    pub async fn join(&self, name: &str, invitation: Value) -> Person<'_> {
        let token = self.invite(invitation).await;
        let answer = self.sign_in_as(name, &format!("invitation={token}")).await;
        assert_eq!(answer.status(), 303, "{}", answer.text().await.unwrap());
        Person { service: self, cookie: cookie(&answer, "cfbrello-session") }
    }

    /// Returns the secret of the link.
    pub async fn invite(&self, invitation: Value) -> String {
        let url = self.post("/api/invitations", invitation).await["url"].as_str().unwrap().to_owned();
        url.rsplit_once("/invite/").unwrap().1.to_owned()
    }

    pub async fn team(&self, name: &str) -> i64 {
        self.post("/api/teams", json!({ "name": name, "color": "blue" })).await["id"].as_i64().unwrap()
    }

    /// Returns the board and its list.
    pub async fn team_board(&self, team: i64) -> (i64, i64) {
        let new = json!({ "name": "Songs", "color": "blue", "lists": ["Open"], "team_id": team });
        let board = self.post("/api/boards", new).await["id"].as_i64().unwrap();
        let list = self.get(&format!("/api/boards/{board}")).await["lists"][0]["id"].as_i64().unwrap();
        (board, list)
    }
}

/// Who can use a route.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Need {
    /// The role on the board, from 1 to 4.
    Role(usize),
    TeamAdmin,
    /// A member of the team, but not a guest of one board.
    Member,
    SiteAdmin,
    /// Everybody who is signed in, for own things.
    Anybody,
    /// Only the app, and not a browser. See push.rs.
    App,
    /// Also without a sign-in.
    Public,
}
use Need::*;

/// All routes of the API for browsers. `{…}` are things on a board of a team.
#[rustfmt::skip]
fn routes() -> Vec<(&'static str, &'static str, Value, Need)> {
    let none = || json!({});
    vec![
        ("GET", "/me", none(), Anybody),
        ("GET", "/sync", none(), Anybody),
        ("GET", "/events", none(), Anybody),
        ("GET", "/boards", none(), Anybody),
        ("POST", "/boards", json!({ "name": "B", "color": "red" }), Anybody),
        ("GET", "/boards/{board}", none(), Role(1)),
        ("PATCH", "/boards/{board}", json!({ "name": "B" }), Role(4)),
        ("DELETE", "/boards/{old_board}", none(), Role(4)),
        ("POST", "/boards/{board}/move", none(), Role(1)),
        ("POST", "/boards/{board}/lists", json!({ "name": "L" }), Role(3)),
        ("PATCH", "/lists/{list}", json!({ "name": "L" }), Role(3)),
        ("DELETE", "/lists/{old_list}", none(), Role(4)),
        ("POST", "/lists/{list}/move", none(), Role(3)),
        ("GET", "/inbox", none(), Anybody),
        ("GET", "/cards", none(), Anybody),
        ("POST", "/cards", json!({ "list_id": "{list}", "title": "C" }), Role(3)),
        ("GET", "/cards/{card}", none(), Role(1)),
        ("PATCH", "/cards/{card}", json!({ "title": "C", "due": "2027-01-01" }), Role(3)),
        ("DELETE", "/cards/{old_card}", none(), Role(4)),
        ("POST", "/cards/{card}/move", json!({ "list_id": "{list}" }), Role(3)),
        ("POST", "/cards/{card}/checklists", json!({ "name": "L", "items": [] }), Role(3)),
        ("PUT", "/cards/{card}/checklists/{checklist}", json!({ "name": "L", "items": [] }), Role(3)),
        ("POST", "/cards/{card}/comments", json!({ "body": "Hi" }), Role(2)),
        ("DELETE", "/checklists/{checklist}", none(), Role(3)),
        ("PATCH", "/items/{item}", json!({ "done": true }), Role(3)),
        // The comment is from another person. `comments_belong_to_their_authors` has the other case.
        ("PATCH", "/comments/{comment}", json!({ "body": "No" }), Role(5)),
        ("DELETE", "/comments/{comment}", none(), Role(4)),
        ("DELETE", "/attachments/{attachment}", none(), Role(3)),
        ("GET", "/attachments/{attachment}/{name}", none(), Role(1)),
        ("POST", "/cards/{card}/attachments?name=a.txt", none(), Role(3)),
        // As for the text, only the author adds files to a comment.
        ("POST", "/comments/{comment}/attachments?name=a.txt", none(), Role(5)),
        ("GET", "/push?package=dev.cofob.cfbrello", none(), Anybody),
        ("PUT", "/push", json!({ "id": "a" }), App),
        ("DELETE", "/push", none(), App),
        ("GET", "/backgrounds", none(), Anybody),
        ("GET", "/images/{image}", none(), Role(1)),
        ("POST", "/images?name=a.txt", none(), Anybody),
        ("PUT", "/preferences", none(), Anybody),
        // The picture belongs to the administrator of the site, and nobody else can delete it.
        ("DELETE", "/backgrounds/{image}", none(), SiteAdmin),
        ("GET", "/labels", none(), Anybody),
        ("POST", "/labels", json!({ "name": "L", "color": "red", "team_id": "{team}" }), Member),
        ("PUT", "/labels/{label}", json!({ "name": "L", "color": "red" }), Member),
        ("DELETE", "/labels/{label}", none(), Member),
        ("GET", "/search?q=a", none(), Anybody),
        ("GET", "/due", none(), Anybody),
        ("GET", "/archive", none(), Anybody),
        ("GET", "/archive/cards", none(), Anybody),
        ("GET", "/connections", none(), Anybody),
        ("DELETE", "/connections/{id}", none(), Anybody),
        ("GET", "/consent/{id}", none(), Anybody),
        ("POST", "/consent/{id}", json!({ "allow": false, "write": false }), Anybody),
        ("GET", "/google", none(), Anybody),
        ("PATCH", "/google", none(), Anybody),
        ("DELETE", "/google", none(), Anybody),
        ("POST", "/google/sync", none(), Anybody),
        ("GET", "/google/events?from=2027-01-01&to=2027-01-02", none(), Anybody),

        ("GET", "/notifications", none(), Anybody),
        ("POST", "/notifications/read", none(), Anybody),
        ("PUT", "/cards/{card}/watch", json!({ "on": true }), Role(1)),
        ("GET", "/mail", none(), Anybody),
        ("PUT", "/mail", none(), Anybody),
        ("POST", "/mail/test", none(), SiteAdmin),
        ("POST", "/stop-mail/{mail_key}", none(), Public),
        // `public_boards_show_only_what_they_should` has more about these.
        ("GET", "/public/{key}", none(), Public),
        ("GET", "/public/{key}/image", none(), Public),
        ("GET", "/public/{key}/cards/{card}", none(), Public),
        ("GET", "/public/{key}/files/{attachment}/{name}", none(), Public),

        ("GET", "/people", none(), Anybody),
        ("PUT", "/time-zone", json!({ "time_zone": "Europe/Warsaw" }), Anybody),
        ("GET", "/teams", none(), Anybody),
        ("POST", "/teams", json!({ "name": "T", "color": "red" }), Anybody),
        ("GET", "/teams/{team}", none(), Member),
        ("PATCH", "/teams/{team}", json!({ "name": "T" }), TeamAdmin),
        ("DELETE", "/teams/{empty_team}", none(), TeamAdmin),
        ("POST", "/teams/{team}/members", json!({ "handle": "owner", "admin": true }), TeamAdmin),
        ("PUT", "/teams/{team}/members/{owner}", json!({ "admin": true }), TeamAdmin),
        ("DELETE", "/teams/{team}/members/{zoe}", none(), TeamAdmin),
        ("GET", "/boards/{board}/access", none(), Role(1)),
        ("PATCH", "/boards/{board}/access", json!({ "public": { "on": false } }), Role(4)),
        ("POST", "/boards/{board}/members", json!({ "handle": "zoe", "role": "viewer" }), Role(4)),
        ("PUT", "/boards/{board}/members/{zoe}", json!({ "role": "viewer" }), Role(4)),
        ("DELETE", "/boards/{board}/members/{zoe}", none(), Role(4)),
        ("PUT", "/boards/{board}/team", json!({ "team_id": "{team}" }), TeamAdmin),
        ("GET", "/invitations", none(), SiteAdmin),
        ("GET", "/invitations?team={team}", none(), TeamAdmin),
        ("GET", "/invitations?board={board}", none(), Role(4)),
        ("POST", "/invitations", none(), SiteAdmin),
        ("POST", "/invitations", json!({ "team_id": "{team}" }), TeamAdmin),
        ("POST", "/invitations", json!({ "board_id": "{board}" }), Role(4)),
        ("DELETE", "/invitations/{invitation}", none(), TeamAdmin),
        ("POST", "/invitations/{invitation}/link", none(), TeamAdmin),
        ("POST", "/invitations/accept", json!({ "token": "{token}" }), Anybody),
        ("POST", "/open-invitation", json!({ "token": "{token}" }), Public),
        ("GET", "/accounts", none(), SiteAdmin),
        ("PATCH", "/accounts/{zoe}", none(), SiteAdmin),
        ("DELETE", "/accounts/{zoe}", none(), SiteAdmin),
        ("GET", "/settings", none(), Anybody),
        ("PUT", "/settings", none(), SiteAdmin),
    ]
}

/// The routes in the source, as `GET /boards/{}`.
fn declared() -> BTreeSet<String> {
    // The routes of the first files are below /api.
    let sources = [
        (true, include_str!("../../src/api.rs")),
        (true, include_str!("../../src/people.rs")),
        (true, include_str!("../../src/notify.rs")),
        (true, include_str!("../../src/push.rs")),
        (false, include_str!("../../src/public.rs")),
        (false, include_str!("../../src/lib.rs")),
        (false, include_str!("../../src/google/mod.rs")),
    ];
    let mut found = BTreeSet::new();
    for (nested, source) in sources {
        for part in source.split(".route(").skip(1) {
            let mut pieces = part.splitn(3, '"');
            let (path, handlers) = (pieces.nth(1).unwrap(), pieces.next().unwrap());
            let path = match path.strip_prefix("/api") {
                Some(path) => path,
                None if nested => path,
                None => continue,
            };
            let handlers = handlers.split(".route").next().unwrap().split("\n}").next().unwrap();
            for method in ["get", "post", "put", "patch", "delete"] {
                let is_there = [format!(" {method}("), format!(".{method}("), format!("\n{method}(")]
                    .iter()
                    .any(|call| handlers.contains(call));
                if is_there {
                    found.insert(format!("{} {}", method.to_uppercase(), shape(path)));
                }
            }
        }
    }
    found
}

/// A path without the names of its variables.
fn shape(path: &str) -> String {
    let parts = path.split('?').next().unwrap().split('/');
    parts.map(|part| if part.starts_with('{') { "{}" } else { part }).collect::<Vec<_>>().join("/")
}

#[test]
fn the_table_has_all_routes() {
    let tested: BTreeSet<String> =
        routes().iter().map(|(method, path, ..)| format!("{method} {}", shape(path))).collect();
    let declared = declared();
    assert!(declared.len() > 70, "{declared:#?}");
    assert_eq!(declared.difference(&tested).collect::<Vec<_>>(), Vec::<&String>::new(), "routes without a test");
    assert_eq!(tested.difference(&declared).collect::<Vec<_>>(), Vec::<&String>::new(), "tests without a route");
}

/// Makes new things for the variables in a request.
async fn things(service: &Service, team: i64, board: i64, list: i64, text: &str) -> String {
    let mut text = text.to_owned();
    let mut put = |name: &str, value: String| {
        text = text.replace(&format!("\"{{{name}}}\""), &value).replace(&format!("{{{name}}}"), &value)
    };
    let id = |value: &Value| value["id"].as_i64().unwrap().to_string();
    let card = id(&service.post("/api/cards", json!({ "list_id": list, "title": "Card" })).await);
    let old_card = id(&service.post("/api/cards", json!({ "list_id": list, "title": "Old" })).await);
    let archived = json!({ "archived": true });
    let archive = async |path: String| {
        assert!(service.request(Method::PATCH, &path).json(&archived).send().await.unwrap().status().is_success());
    };
    archive(format!("/api/cards/{old_card}")).await;
    let old_list = id(&service.post(&format!("/api/boards/{board}/lists"), json!({ "name": "Old" })).await);
    archive(format!("/api/lists/{old_list}")).await;
    let items = json!({ "name": "List", "items": [{ "text": "One" }] });
    let checklist = service.post(&format!("/api/cards/{card}/checklists"), items).await;
    let upload = service.request(Method::POST, &format!("/api/cards/{card}/attachments?name=a.txt")).body("a");
    let label = json!({ "name": "Label", "color": "red", "team_id": team });
    let invitation = service.post("/api/invitations", json!({ "team_id": team })).await;
    put("old_card", old_card);
    put("old_list", old_list);
    put("checklist", id(&checklist));
    put("item", id(&checklist["items"][0]));
    put("comment", id(&service.post(&format!("/api/cards/{card}/comments"), json!({ "body": "Hi" })).await));
    put("attachment", id(&read(upload.send().await.unwrap()).await));
    put("label", id(&service.post("/api/labels", label).await));
    put("invitation", id(&invitation));
    put("empty_team", service.team("Empty").await.to_string());
    put("card", card);
    put("board", board.to_string());
    put("list", list.to_string());
    put("team", team.to_string());
    put("owner", "1".into());
    put("name", "a.txt".into());
    put("id", "1".into());
    text.replace("{token}", invitation["url"].as_str().unwrap().rsplit_once('/').unwrap().1)
}

#[tokio::test]
async fn each_route_checks_the_role() {
    let service = Service::start().await;
    let team = service.team("Band").await;
    let (board, list) = service.team_board(team).await;
    let picture = service.request(Method::POST, "/api/images?name=a.png").body("a");
    let image = read(picture.send().await.unwrap()).await["id"].as_i64().unwrap();
    let look = service.request(Method::PATCH, &format!("/api/boards/{board}")).json(&json!({ "image_id": image }));
    assert!(look.send().await.unwrap().status().is_success());

    let stranger = service.join("stranger", json!({})).await;
    let zoe = service.join("zoe", json!({ "team_id": team })).await.id().await;
    let roles = ["viewer", "commenter", "editor", "admin"];
    let mut guests = Vec::new();
    for role in roles {
        guests.push(service.join(role, json!({ "board_id": board, "role": role })).await);
    }
    let member = service.join("member", json!({ "team_id": team })).await;
    let (owner, nobody) = (service.owner(), service.nobody());
    let refused = [StatusCode::NOT_FOUND, StatusCode::FORBIDDEN];

    for (method, path, body, need) in routes() {
        let name = format!("{method} {path}");
        let things = async || {
            let text = things(&service, team, board, list, &json!([path, body]).to_string()).await;
            let text =
                text.replace("\\\"", "\"").replace("{zoe}", &zoe.to_string()).replace("{image}", &image.to_string());
            let (path, body) = text[1..text.len() - 1].split_once("\",").unwrap();
            let body = if body.contains('"') { body.replace("\"{", "{") } else { body.to_owned() };
            (format!("/api{}", &path[1..]), serde_json::from_str::<Value>(&body).unwrap())
        };
        let method: Method = method.parse().unwrap();
        // These would end a connection or take a long time, and have no board in them.
        let (url, body) = things().await;
        let status = async |person: &Person| person.status(method.clone(), &url, &body).await;
        if need == Public {
            let wanted = if path == "/open-invitation" { StatusCode::OK } else { StatusCode::NOT_FOUND };
            assert_eq!(status(&nobody).await, wanted, "{name}");
            continue;
        }
        assert_eq!(status(&nobody).await, StatusCode::UNAUTHORIZED, "{name}");
        if need == Anybody {
            let status = status(&stranger).await;
            assert!(
                status != StatusCode::UNAUTHORIZED && status != StatusCode::FORBIDDEN && !status.is_server_error(),
                "{name} {status}"
            );
            continue;
        }
        if need == App {
            assert_eq!(status(&stranger).await, StatusCode::FORBIDDEN, "{name}");
            continue;
        }
        if path.contains("{old_board}") {
            continue;
        }
        let first = status(&stranger).await;
        if matches!(need, Role(_)) {
            assert_eq!(first, StatusCode::NOT_FOUND, "{name}");
        } else {
            assert!(refused.contains(&first), "{name} {first}");
        }
        for (index, guest) in guests.iter().enumerate() {
            let allowed = matches!(need, Role(role) if index + 1 >= role);
            // What one person deleted is not there for the next one.
            let (url, body) = if allowed { things().await } else { (url.clone(), body.clone()) };
            let status = guest.status(method.clone(), &url, &body).await;
            if allowed {
                assert!(status.is_success(), "{name} as {}: {status}", roles[index]);
            } else if matches!(need, Role(_)) {
                assert_eq!(status, StatusCode::FORBIDDEN, "{name} as {}", roles[index]);
            } else {
                assert!(refused.contains(&status), "{name} as {}: {status}", roles[index]);
            }
        }
        if need == TeamAdmin || need == SiteAdmin {
            assert!(refused.contains(&status(&member).await), "{name} as a member");
        }
        if need == Member {
            assert!(status(&member).await.is_success(), "{name} as a member");
        } else if !matches!(need, Role(_)) {
            let (url, body) = things().await;
            let status = owner.status(method.clone(), &url, &body).await;
            // Zoe is active, so nobody can delete the account.
            assert!(status.is_success() || name == "DELETE /accounts/{zoe}", "{name} as an administrator: {status}");
        }
        // The changes of this table must not take the access away from the others.
        let back = json!({ "user_id": zoe });
        assert!(owner.status(Method::POST, &format!("/api/teams/{team}/members"), &back).await.is_success());
    }
}

#[tokio::test]
async fn nothing_private_leaks() {
    let service = Service::start().await;
    let team = service.team("Band").await;
    let (_, list) = service.team_board(team).await;
    let secret = service.card("Secret plan").await;
    let note = json!({ "list_id": list, "title": "Shared", "description": format!("See #{secret}") });
    let shared = service.post("/api/cards", note).await["id"].as_i64().unwrap();
    service.post(&format!("/api/cards/{secret}/comments"), json!({ "body": format!("Secret about #{shared}") })).await;
    let upload = service.request(Method::POST, &format!("/api/cards/{secret}/attachments?name=a.txt")).body("a");
    let file = read(upload.send().await.unwrap()).await["id"].as_i64().unwrap();
    let archive = service.request(Method::PATCH, &format!("/api/cards/{secret}")).json(&json!({ "archived": true }));
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let due = json!({ "due": "2027-01-01" });
    assert!(
        service
            .request(Method::PATCH, &format!("/api/cards/{secret}"))
            .json(&due)
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let paths = [
        "/api/boards".into(),
        "/api/sync".into(),
        "/api/sync?after=1".into(),
        "/api/search?q=secret".into(),
        "/api/search?q=".into(),
        format!("/api/search?q={secret}"),
        "/api/due".into(),
        "/api/archive".into(),
        "/api/archive/cards".into(),
        "/api/archive/cards?list=1".into(),
        format!("/api/cards?ids={secret}"),
        format!("/api/cards/{shared}"),
        "/api/inbox".into(),
    ];
    for archived in [false, true] {
        if archived {
            assert!(archive.try_clone().unwrap().send().await.unwrap().status().is_success());
        }
        for path in &paths {
            let answer = anna.get(path).await.to_string();
            assert!(!answer.contains("Secret"), "{path}: {answer}");
        }
    }
    assert_eq!(anna.get("/api/search?q=shared").await[0]["id"], shared);
    let status = anna.status(Method::GET, &format!("/api/attachments/{file}/a.txt"), &json!({})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn people_come_with_an_invitation() {
    let service = Service::start().await;
    let refused = service.sign_in_as("anna", "return_to=/").await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert!(refused.text().await.unwrap().contains("ID of the account: anna"));

    let team = service.team("Band").await;
    let token = service.invite(json!({ "team_id": team, "role": "editor", "email": "anna@example.com" })).await;
    let page = service.nobody().post("/api/open-invitation", json!({ "token": token })).await;
    assert_eq!((&page["by"], &page["team"]), (&json!("Owner"), &json!("Band")));
    assert!(page.get("email").is_none());
    let answer = service.sign_in_as("anna", &format!("invitation={token}&return_to=/")).await;
    assert_eq!(answer.status(), 303);
    let anna = Person { service: &service, cookie: cookie(&answer, "cfbrello-session") };
    let me = anna.get("/api/me").await["user"].clone();
    assert_eq!(
        (&me["name"], &me["handle"], &me["email"]),
        (&json!("Anna"), &json!("anna"), &json!("anna@example.com"))
    );
    assert_eq!(me["admin"], false);
    assert_eq!(anna.get("/api/teams").await["teams"][0]["members"].as_array().unwrap().len(), 2);
    // The link is used, but the account stays.
    assert_eq!(service.sign_in_as("boris", &format!("invitation={token}")).await.status(), StatusCode::FORBIDDEN);
    assert_eq!(service.sign_in_as("anna", "return_to=/").await.status(), 303);

    // An address that the provider did not verify can belong to somebody else.
    let mallory = service.join("mallory", json!({})).await;
    assert_eq!(mallory.get("/api/me").await["user"]["email"], Value::Null);
    // A person with an account takes an invitation on its page.
    let token = service.invite(json!({ "team_id": team, "role": "admin" })).await;
    assert_eq!(mallory.post("/api/invitations/accept", json!({ "token": token })).await["team_id"], team);
    assert_eq!(mallory.get(&format!("/api/teams/{team}")).await["admin"], true);

    // An invitation ends with the rights of the person who made it.
    let token = mallory.post("/api/invitations", json!({ "team_id": team })).await["url"].as_str().unwrap().to_owned();
    let token = token.rsplit_once('/').unwrap().1;
    let weaker = service.request(Method::PUT, &format!("/api/teams/{team}/members/{}", mallory.id().await));
    assert!(weaker.json(&json!({ "admin": false })).send().await.unwrap().status().is_success());
    assert_eq!(service.sign_in_as("boris", &format!("invitation={token}")).await.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_disabled_person_is_out_at_once() {
    let service = Service::start().await;
    let team = service.team("Band").await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let id = anna.id().await;
    let set = async |path: String, body: Value| {
        service.request(Method::PATCH, &path).json(&body).send().await.unwrap().status()
    };
    assert!(set(format!("/api/accounts/{id}"), json!({ "disabled": true })).await.is_success());
    assert_eq!(anna.status(Method::GET, "/api/me", &json!({})).await, StatusCode::UNAUTHORIZED);
    assert_eq!(service.sign_in_as("anna", "return_to=/").await.status(), StatusCode::FORBIDDEN);
    assert!(set(format!("/api/accounts/{id}"), json!({ "disabled": false })).await.is_success());
    // The old session does not come back.
    assert_eq!(anna.status(Method::GET, "/api/me", &json!({})).await, StatusCode::UNAUTHORIZED);
    assert_eq!(service.sign_in_as("anna", "return_to=/").await.status(), 303);
    // Nobody can lock out the owner.
    assert_eq!(set("/api/accounts/1".into(), json!({ "disabled": true })).await, StatusCode::BAD_REQUEST);
    assert!(set(format!("/api/accounts/{id}"), json!({ "admin": true })).await.is_success());
    let answer = service.sign_in_as("anna", "return_to=/").await;
    let anna = Person { service: &service, cookie: cookie(&answer, "cfbrello-session") };
    assert_eq!(
        anna.status(Method::PATCH, "/api/accounts/1", &json!({ "admin": false })).await,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn an_open_stream_ends_with_the_access() {
    use futures_util::StreamExt;
    use std::time::Duration;
    let service = Service::start().await;
    let team = service.team("Band").await;
    let (_, list) = service.team_board(team).await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let id = anna.id().await;
    let after = anna.get("/api/me").await["revision"].as_i64().unwrap();
    let events = anna.request(Method::GET, &format!("/api/events?after={after}"));
    let mut stream = events.send().await.unwrap().bytes_stream();
    let disable = service.request(Method::PATCH, &format!("/api/accounts/{id}")).json(&json!({ "disabled": true }));
    assert!(disable.send().await.unwrap().status().is_success());
    service.post("/api/cards", json!({ "list_id": list, "title": "Song" })).await;
    let mut text = String::new();
    while let Ok(Some(Ok(chunk))) = tokio::time::timeout(Duration::from_secs(3), stream.next()).await {
        text += std::str::from_utf8(&chunk).unwrap();
    }
    assert!(!text.contains("cards"), "{text}");
}

#[tokio::test]
async fn comments_belong_to_their_authors() {
    let service = Service::start().await;
    let team = service.team("Band").await;
    let (board, list) = service.team_board(team).await;
    let card = service.post("/api/cards", json!({ "list_id": list, "title": "Song" })).await["id"].as_i64().unwrap();
    let anna = service.join("anna", json!({ "board_id": board, "role": "commenter" })).await;
    let comment = anna.post(&format!("/api/cards/{card}/comments"), json!({ "body": "Nice" })).await;
    assert_eq!((&comment["actor"], &comment["author"]["handle"]), (&json!("ui"), &json!("anna")));
    let seen = service.get(&format!("/api/cards/{card}")).await["discussion"][0].clone();
    assert_eq!((&seen["actor"], &seen["author"]["name"]), (&json!("@Anna"), &json!("Anna")));
    let path = format!("/api/comments/{}", comment["id"]);
    assert!(anna.status(Method::PATCH, &path, &json!({ "body": "Very nice" })).await.is_success());
    assert_eq!(service.owner().status(Method::PATCH, &path, &json!({ "body": "Bad" })).await, StatusCode::FORBIDDEN);

    // A comment can have files, also without a text.
    let upload = async |person: &Person, comment: &Value, name: &str| {
        let request = person.request(Method::POST, &format!("/api/comments/{comment}/attachments?name={name}"));
        request.body("content").send().await.unwrap()
    };
    let comments = format!("/api/cards/{card}/comments");
    assert_eq!(anna.status(Method::POST, &comments, &json!({ "body": "" })).await, StatusCode::BAD_REQUEST);
    let empty = anna.post(&comments, json!({ "body": "", "with_files": true })).await;
    let file = read(upload(&anna, &empty["id"], "a.txt").await).await;
    assert_eq!(file["comment_id"], empty["id"]);
    assert_eq!(upload(&service.owner(), &empty["id"], "b.txt").await.status(), StatusCode::FORBIDDEN);
    let edit = format!("/api/comments/{}", empty["id"]);
    assert!(anna.status(Method::PATCH, &edit, &json!({ "body": "" })).await.is_success());
    let seen = service.get(&format!("/api/cards/{card}")).await;
    assert_eq!((&seen["files"][0]["id"], &seen["attachments"]), (&file["id"], &json!(0)));
    assert!(!seen["history"].to_string().contains("a.txt"));
    // An editor cannot take the file of another person away, but the author can.
    let editor = service.join("editor", json!({ "board_id": board, "role": "editor" })).await;
    let gone = format!("/api/attachments/{}", file["id"]);
    assert_eq!(editor.status(Method::DELETE, &gone, &json!({})).await, StatusCode::FORBIDDEN);
    assert!(anna.status(Method::DELETE, &gone, &json!({})).await.is_success());
    let last = read(upload(&anna, &empty["id"], "c.txt").await).await;
    // The files go away with their comment.
    assert!(anna.status(Method::DELETE, &edit, &json!({})).await.is_success());
    let gone = service.owner().status(Method::GET, &format!("/api/attachments/{}/c.txt", last["id"]), &json!({})).await;
    assert_eq!(gone, StatusCode::NOT_FOUND);
    assert!(anna.status(Method::DELETE, &path, &json!({})).await.is_success());
}

#[tokio::test]
async fn events_are_only_for_people_with_access() {
    use futures_util::StreamExt;
    let service = Service::start().await;
    let team = service.team("Band").await;
    let (board, list) = service.team_board(team).await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let after = anna.get("/api/me").await["revision"].as_i64().unwrap();
    service.card("Private").await;
    let card = service.post("/api/cards", json!({ "list_id": list, "title": "Song" })).await["id"].as_i64().unwrap();
    let request = anna.request(Method::GET, &format!("/api/events?after={after}"));
    let mut stream = request.send().await.unwrap().bytes_stream();
    let mut text = String::new();
    while !text.contains("]}") {
        text += std::str::from_utf8(&stream.next().await.unwrap().unwrap()).unwrap();
    }
    assert!(text.contains(&format!("id: {}", after + 2)), "{text}");
    assert!(text.contains(&format!(r#"{{"boards":[{board}],"cards":[{card}]}}"#)), "{text}");
}
