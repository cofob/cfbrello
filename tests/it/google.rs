use std::time::Duration;

use reqwest::{Method, Response, StatusCode, header};
use serde_json::{Value, json};

use crate::{
    Service, cookie, json, location,
    mock_google::{Data, Google},
};

const PRIMARY: &str = "me@example.com";

struct Connected {
    service: Service,
    google: Google,
}

async fn connect(service: &Service) -> Response {
    let start = service.request(Method::GET, "/auth/google").send().await.unwrap();
    let consent = service.http.get(location(&start)).send().await.unwrap();
    let cookies = format!("{}; {}", service.cookie, cookie(&start, "cfbrello-google"));
    service.http.get(location(&consent)).header(header::COOKIE, cookies).send().await.unwrap()
}

impl Connected {
    async fn start() -> Self {
        let (service, google) = Service::start_with_google().await;
        assert_eq!(location(&connect(&service).await), "/settings?tab=connections");
        let connected = Self { service, google };
        connected.sync().await;
        connected
    }

    /// The Worker also synchronizes after each change, so perhaps this must wait.
    async fn sync(&self) {
        for _ in 0..100 {
            if self.service.post("/api/google/sync", json!({})).await["synced"] == true {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the synchronization does not end");
    }

    async fn patch(&self, card: i64, patch: Value) {
        let request = self.service.request(Method::PATCH, &format!("/api/cards/{card}"));
        json(request.json(&patch).send().await.unwrap()).await;
    }

    async fn card(&self, title: &str, due: &str) -> i64 {
        let new = json!({ "list_id": 1, "title": title, "due": due, "description": "Text" });
        self.service.post("/api/cards", new).await["id"].as_i64().unwrap()
    }

    async fn read(&self, card: i64) -> Value {
        self.service.get(&format!("/api/cards/{card}")).await
    }

    async fn inbox(&self) -> Vec<Value> {
        self.service.get("/api/inbox").await["cards"].as_array().unwrap().clone()
    }

    /// Events in the calendar for cards that nobody deleted.
    fn events(&self) -> Vec<Value> {
        let data = self.google.data();
        let events = data.events.get(&data.ours()).into_iter().flat_map(|events| events.values());
        events.map(|(_, event)| event.clone()).filter(|event| event["status"] != "cancelled").collect()
    }

    fn tasks(&self) -> Vec<Value> {
        let data = self.google.data();
        data.tasks.values().map(|(_, task)| task.clone()).filter(|task| task["deleted"] != true).collect()
    }

    /// Changes an event in the calendar for cards.
    fn put_event(&self, id: &Value, changes: Value) {
        let mut data = self.google.data();
        let ours = data.ours();
        data.put_event(&ours, id.as_str().unwrap(), changes);
    }

    fn put_task(&self, id: &Value, changes: Value) {
        self.google.data().put_task(id.as_str().unwrap(), changes);
    }
}

#[tokio::test]
async fn the_connection_is_only_for_the_owner_and_this_browser() {
    let (service, google) = Service::start_with_google().await;
    for path in ["/auth/google", "/auth/google/callback?code=a&state=b", "/api/google", "/api/google/events"] {
        let answer = service.http.get(format!("{}{path}", service.url)).send().await.unwrap();
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    assert_eq!(service.get("/api/google").await["available"], true);
    assert_eq!(service.get("/api/google/events?from=2027-03-01&to=2027-03-31").await, json!([]));

    // Everybody can make a state at the sign-in, but it is not for Google.
    let login = service.http.get(format!("{}/auth/login", service.url)).send().await.unwrap();
    let state = cookie(&login, "cfbrello-login").split_once('=').unwrap().1.to_owned();
    let foreign = service.request(Method::GET, &format!("/auth/google/callback?code=a&state={state}"));
    assert_eq!(foreign.send().await.unwrap().status(), StatusCode::BAD_REQUEST);
    let start = service.request(Method::GET, "/auth/google").send().await.unwrap();
    let consent = service.http.get(location(&start)).send().await.unwrap();
    let without_cookie = service.http.get(location(&consent)).header(header::COOKIE, &service.cookie);
    assert_eq!(without_cookie.send().await.unwrap().status(), StatusCode::BAD_REQUEST);

    google.data().refused_scope = Some("https://www.googleapis.com/auth/tasks".into());
    let answer = connect(&service).await;
    assert_eq!(answer.status(), StatusCode::BAD_REQUEST);
    assert!(answer.text().await.unwrap().contains("needs all permissions"));
    assert_eq!(service.get("/api/google").await["connected"], false);
}

#[tokio::test]
async fn cards_go_to_google() {
    let connected = Connected::start().await;
    let timed = connected.card("Call", "2027-03-01T10:00").await;
    let day = connected.card("Buy", "2027-03-02").await;
    connected.service.card("Without a date").await;
    connected.sync().await;

    let [event] = &connected.events()[..] else { panic!() };
    assert_eq!(event["summary"], "Call");
    assert_eq!(event["start"], json!({ "dateTime": "2027-03-01T10:00:00", "timeZone": "Europe/Berlin" }));
    assert_eq!(event["end"]["dateTime"], "2027-03-01T10:30:00");
    assert_eq!(event["description"], format!("Text\n\n{}/?card={timed}", connected.service.url));
    let [task] = &connected.tasks()[..] else { panic!() };
    assert_eq!((&task["title"], &task["due"]), (&json!("Buy"), &json!("2027-03-02T00:00:00.000Z")));

    // Without a change, nothing goes to Google.
    let writes = connected.google.data().writes;
    connected.sync().await;
    connected.sync().await;
    assert_eq!(connected.google.data().writes, writes);

    connected.patch(timed, json!({ "done": true, "description": "New" })).await;
    connected.patch(day, json!({ "done": true })).await;
    connected.sync().await;
    assert_eq!(connected.events()[0]["summary"], "✓ Call");
    assert!(connected.events()[0]["description"].as_str().unwrap().starts_with("New\n"));
    assert_eq!(connected.tasks()[0]["status"], "completed");

    // What is done stays in Google, also when the card goes to the archive.
    connected.patch(timed, json!({ "archived": true })).await;
    connected.sync().await;
    assert_eq!(connected.events().len(), 1);
    connected.sync().await;
    assert_eq!(connected.inbox().await.len(), 2);
}

#[tokio::test]
async fn a_card_changes_its_place_in_google() {
    let connected = Connected::start().await;
    let card = connected.card("Call", "2027-03-01T10:00").await;
    connected.sync().await;
    connected.patch(card, json!({ "due": "2027-03-01" })).await;
    connected.sync().await;
    assert_eq!((connected.events().len(), connected.tasks().len()), (0, 1));
    connected.patch(card, json!({ "due": "2027-03-01T11:00" })).await;
    connected.sync().await;
    assert_eq!((connected.events().len(), connected.tasks().len()), (1, 0));

    // In the other direction, the event becomes an event for the whole day.
    let whole_day = json!({
        "start": { "date": "2027-03-04", "dateTime": null },
        "end": { "date": "2027-03-05", "dateTime": null },
    });
    connected.put_event(&connected.events()[0]["id"], whole_day);
    connected.sync().await;
    assert_eq!(connected.read(card).await["due"], "2027-03-04");
    assert_eq!((connected.events().len(), connected.tasks().len()), (0, 1));

    // A task without a date stays, but an event goes away.
    connected.patch(card, json!({ "due": "" })).await;
    connected.sync().await;
    assert!(connected.tasks()[0]["due"].is_null());
    connected.patch(card, json!({ "due": "2027-03-01T11:00" })).await;
    connected.sync().await;
    connected.patch(card, json!({ "due": "" })).await;
    connected.sync().await;
    assert_eq!((connected.events().len(), connected.tasks().len()), (0, 0));

    connected.patch(card, json!({ "due": "2027-03-01T11:00" })).await;
    connected.sync().await;
    connected.patch(card, json!({ "archived": true })).await;
    let deleted = connected.service.request(Method::DELETE, &format!("/api/cards/{card}")).send().await.unwrap();
    assert!(deleted.status().is_success());
    connected.sync().await;
    assert_eq!(connected.events().len(), 0);
}

#[tokio::test]
async fn changes_in_google_come_into_cards() {
    let connected = Connected::start().await;
    let timed = connected.card("Call", "2027-03-01T10:00").await;
    let day = connected.card("Buy", "2027-03-02").await;
    connected.sync().await;
    let event = connected.events()[0]["id"].clone();
    let task = connected.tasks()[0]["id"].clone();

    let moved = json!({
        "summary": "Call home",
        "start": { "dateTime": "2027-03-03T12:00:00" },
        "end": { "dateTime": "2027-03-03T14:00:00" },
    });
    connected.put_event(&event, moved);
    connected.put_task(&task, json!({ "status": "completed" }));
    let writes = connected.google.data().writes;
    connected.sync().await;
    let card = connected.read(timed).await;
    assert_eq!((&card["title"], &card["due"]), (&json!("Call home"), &json!("2027-03-03T12:00")));
    assert_eq!(card["history"][0]["actor"], "google");
    assert_eq!(connected.read(day).await["done"], true);
    assert_eq!(connected.google.data().writes, writes, "a change does not go back");

    // The length of the event stays.
    connected.patch(timed, json!({ "due": "2027-03-04T09:00" })).await;
    connected.sync().await;
    assert_eq!(connected.events()[0]["end"]["dateTime"], "2027-03-04T11:00:00");

    connected.put_event(&event, json!({ "status": "cancelled" }));
    connected.put_task(&task, json!({ "status": "needsAction" }));
    connected.sync().await;
    assert!(connected.read(timed).await["due"].is_null());
    assert_eq!(connected.read(day).await["done"], false);
    connected.put_task(&task, json!({ "deleted": true }));
    connected.sync().await;
    assert_eq!(connected.read(day).await["archived"], true);
    assert_eq!((connected.events().len(), connected.tasks().len()), (0, 0));
}

#[tokio::test]
async fn new_things_in_google_become_cards() {
    let (service, google) = Service::start_with_google().await;
    google.data().put_task("old", json!({ "title": "Old task" }));
    connect(&service).await;
    let connected = Connected { service, google };
    connected.sync().await;
    connected.sync().await;
    assert!(connected.inbox().await.is_empty(), "old tasks stay in Google");

    connected.put_task(&json!("new"), json!({ "title": "From the phone", "notes": "Details" }));
    connected.put_task(&json!("part"), json!({ "title": "Part", "parent": "new" }));
    connected.put_task(&json!("empty"), json!({ "title": "" }));
    let event = |title: &str| {
        let time = |clock: &str| json!({ "dateTime": format!("2027-03-01T{clock}:00") });
        json!({ "summary": title, "start": time("10:00"), "end": time("11:00") })
    };
    connected.put_event(&json!("meeting"), event("Meeting"));
    let mut weekly = event("Weekly");
    weekly["recurrence"] = json!(["RRULE:FREQ=WEEKLY"]);
    connected.put_event(&json!("weekly"), weekly);
    connected.sync().await;
    connected.sync().await;
    let inbox = connected.inbox().await;
    let titles: Vec<_> = inbox.iter().map(|card| card["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Meeting", "From the phone"]);
    assert_eq!(inbox[0]["due"], "2027-03-01T10:00");
    let card = inbox[1]["id"].as_i64().unwrap();
    assert_eq!(connected.read(card).await["description"], "Details");

    // The task stays connected, and its notes stay as they are.
    connected.patch(card, json!({ "done": true })).await;
    connected.sync().await;
    let task = connected.google.data().tasks["new"].1.clone();
    assert_eq!((&task["status"], &task["notes"]), (&json!("completed"), &json!("Details")));
}

#[tokio::test]
async fn both_sides_change_at_the_same_time() {
    let connected = Connected::start().await;
    let card = connected.card("Buy", "2027-03-02").await;
    connected.sync().await;
    let task = connected.tasks()[0]["id"].clone();
    // The Worker synchronizes after the change of the card, so Google must be first.
    connected.put_task(&task, json!({ "title": "Google", "due": "2027-03-05T00:00:00.000Z" }));
    connected.patch(card, json!({ "title": "Card" })).await;
    connected.sync().await;
    let result = connected.read(card).await;
    assert_eq!((&result["title"], &result["due"]), (&json!("Card"), &json!("2027-03-05")));
    let task = &connected.tasks()[0];
    assert_eq!((&task["title"], &task["due"]), (&json!("Card"), &json!("2027-03-05T00:00:00.000Z")));
}

#[tokio::test]
async fn problems_make_no_duplicates() {
    let connected = Connected::start().await;
    connected.google.data().lose_next_answer = true;
    connected.card("Buy", "2027-03-02").await;
    connected.sync().await;
    connected.sync().await;
    connected.sync().await;
    assert_eq!(connected.tasks().len(), 1);
    assert_eq!(connected.inbox().await.len(), 1);

    // Google does not accept one card, but the next one arrives.
    connected.card("refuse", "2027-03-01T10:00").await;
    let good = connected.card("Good", "2027-03-01T10:00").await;
    connected.sync().await;
    assert_eq!(connected.events().len(), 1);
    let error = connected.service.get("/api/google").await["error"].clone();
    assert_eq!(error, "Google answered with status 400: Bad summary");

    // All events come again after the end of the token.
    let end = |data: &mut Data| data.oldest_token = u64::MAX;
    end(&mut connected.google.data());
    let id = connected.events()[0]["id"].clone();
    connected.put_event(&id, json!({ "summary": "Better" }));
    connected.sync().await;
    assert_eq!(connected.read(good).await["title"], "Better");
    connected.google.data().oldest_token = 0;

    // Without the calendar, the cards get a new one.
    let ours = connected.google.data().ours();
    connected.google.data().calendars.remove(&ours);
    connected.sync().await;
    assert_ne!(connected.google.data().ours(), ours);
    assert_eq!(connected.events().len(), 1);
}

#[tokio::test]
async fn many_cards_need_more_than_one_time() {
    let connected = Connected::start().await;
    let cards: Vec<_> = (0..45).map(|n| json!({ "title": format!("Card {n}"), "due": "2027-03-02" })).collect();
    for card in cards {
        connected.card(card["title"].as_str().unwrap(), "2027-03-02").await;
    }
    connected.sync().await;
    connected.sync().await;
    assert_eq!(connected.tasks().len(), 45);
}

#[tokio::test]
async fn a_new_connection_continues() {
    let connected = Connected::start().await;
    let Connected { service, google } = &connected;
    let card = connected.card("Call", "2027-03-01T10:00").await;
    connected.sync().await;
    google.data().grants.clear();
    connected.sync().await;
    let status = service.get("/api/google").await;
    assert_eq!(
        (&status["connected"], &status["error"]),
        (&json!(false), &json!("Google ended the access. Connect again."))
    );

    connected.patch(card, json!({ "title": "Call home" })).await;
    connect(service).await;
    connected.sync().await;
    assert_eq!(connected.events().len(), 1);
    assert_eq!(connected.events()[0]["summary"], "Call home");
    assert_eq!(google.data().calendars.len(), 2);

    let answer = service.request(Method::DELETE, "/api/google").send().await.unwrap();
    assert_eq!(answer.status(), StatusCode::NO_CONTENT);
    assert!(google.data().grants.is_empty());
    let status = service.get("/api/google").await;
    assert_eq!((&status["connected"], &status["error"]), (&json!(false), &json!(null)));
}

#[tokio::test]
async fn the_planner_shows_events() {
    let connected = Connected::start().await;
    let time = |time: &str| json!({ "dateTime": time });
    let me = |answer: &str| json!([{ "self": true, "responseStatus": answer }]);
    let put = |calendar: &str, id: &str, event: Value| connected.google.data().put_event(calendar, id, event);
    let trip = json!({ "summary": "Trip", "start": { "date": "2027-03-05" }, "end": { "date": "2027-03-08" } });
    put(PRIMARY, "trip", trip);
    let (start, end) = (time("2027-03-01T22:00:00"), time("2027-03-02T00:00:00"));
    let party = json!({ "summary": "Party", "start": start, "end": end, "attendees": me("accepted"), "htmlLink": "https://calendar.google.com/x" });
    put(PRIMARY, "party", party);
    put(PRIMARY, "declined", json!({ "summary": "No", "start": start, "end": end, "attendees": me("declined") }));
    connected.google.data().calendars.insert("team/a".into(), json!({ "summary": "Team" }));
    put("team/a", "review", json!({ "summary": "Review", "start": start, "end": end }));

    let path = "/api/google/events?from=2027-03-01&to=2027-03-31";
    let expected = json!([
        { "id": "party", "title": "Party", "start": "2027-03-01T22:00", "last_day": "2027-03-01", "url": "https://calendar.google.com/x" },
        { "id": "trip", "title": "Trip", "start": "2027-03-05", "last_day": "2027-03-07", "url": "" },
    ]);
    assert_eq!(connected.service.get(path).await, expected);

    let status = connected.service.get("/api/google").await;
    let expected = json!([
        { "id": PRIMARY, "name": "Personal", "shown": true },
        { "id": "team/a", "name": "Team", "shown": false },
    ]);
    assert_eq!(status["calendars"], expected, "the calendar for cards is not here");
    assert!(!status.to_string().contains("refresh"));
    let shown = connected.service.request(Method::PATCH, "/api/google").json(&json!({ "calendars": ["team/a"] }));
    assert_eq!(shown.send().await.unwrap().status(), StatusCode::NO_CONTENT);
    assert_eq!(connected.service.get(path).await[0]["title"], "Review");
}
