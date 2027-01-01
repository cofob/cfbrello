use std::{sync::LazyLock, time::Duration};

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
    // The event ends when the card is due.
    assert_eq!(event["start"]["dateTime"], "2027-03-01T09:30:00");
    assert_eq!(event["end"], json!({ "dateTime": "2027-03-01T10:00:00", "timeZone": "Europe/Berlin" }));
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

    // Several days are an event.
    connected.patch(card, json!({ "start": "2027-03-03" })).await;
    connected.sync().await;
    assert_eq!((connected.events().len(), connected.tasks().len()), (1, 0));
    assert_eq!(connected.events()[0]["start"], json!({ "date": "2027-03-03" }));
    assert_eq!(connected.events()[0]["end"], json!({ "date": "2027-03-05" }));
    connected.patch(card, json!({ "start": "" })).await;
    connected.sync().await;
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
    assert_eq!((&card["title"], &card["due"]), (&json!("Call home"), &json!("2027-03-03T14:00")));
    assert_eq!(card["start"], "2027-03-03T12:00");
    assert_eq!(card["history"][0]["actor"], "google");
    assert_eq!(connected.read(day).await["done"], true);
    assert_eq!(connected.google.data().writes, writes, "a change does not go back");

    // The length of the event stays.
    connected.patch(timed, json!({ "due": "2027-03-04T11:00" })).await;
    connected.sync().await;
    assert_eq!(connected.events()[0]["start"]["dateTime"], "2027-03-04T09:00:00");

    // Without a start, a card gets one only if the event has another length.
    connected.patch(timed, json!({ "start": "" })).await;
    connected.sync().await;
    let times = |start: &str, end: &str| json!({ "start": { "dateTime": start }, "end": { "dateTime": end } });
    connected.put_event(&event, times("2027-03-05T15:52:00", "2027-03-05T16:22:00"));
    connected.sync().await;
    let card = connected.read(timed).await;
    assert_eq!((&card["start"], &card["due"]), (&json!(null), &json!("2027-03-05T16:22")));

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
    assert_eq!((&inbox[0]["start"], &inbox[0]["due"]), (&json!("2027-03-01T10:00"), &json!("2027-03-01T11:00")));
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
        { "id": PRIMARY, "name": "Personal", "shown": true, "board_id": null, "label_id": null },
        { "id": "team/a", "name": "Team", "shown": false, "board_id": null, "label_id": null },
    ]);
    assert_eq!(status["calendars"], expected, "the calendar for cards is not here");
    assert!(!status.to_string().contains("refresh"));
    let shown = connected.service.request(Method::PATCH, "/api/google").json(&json!({ "calendars": ["team/a"] }));
    assert_eq!(shown.send().await.unwrap().status(), StatusCode::NO_CONTENT);
    assert_eq!(connected.service.get(path).await[0]["title"], "Review");
}

/// Times relative to now, in the zone of the mock.
fn moment(minutes: i64) -> Value {
    // All times of a test start at the same moment.
    static NOW: LazyLock<jiff::Timestamp> = LazyLock::new(jiff::Timestamp::now);
    let time = *NOW + jiff::SignedDuration::from_mins(minutes + 60);
    json!({ "dateTime": time.strftime("%Y-%m-%dT%H:%M:00").to_string() })
}

fn local(minutes: i64) -> String {
    moment(minutes)["dateTime"].as_str().unwrap()[..16].to_owned()
}

const DAY: i64 = 24 * 60;

struct Imported {
    connected: Connected,
    board: i64,
}

impl Imported {
    /// The events of the primary calendar are on a board with a label.
    async fn start() -> Self {
        let connected = Connected::start().await;
        let lists = json!(["Later", "Done"]);
        let board =
            connected.service.post("/api/boards", json!({ "name": "Main", "color": "blue", "lists": lists })).await;
        let imported = Self { connected, board: board["id"].as_i64().unwrap() };
        let done = imported.list("Done").await["id"].as_i64().unwrap();
        let rule = imported.connected.service.request(Method::PATCH, &format!("/api/lists/{done}"));
        json(rule.json(&json!({ "collects_done": true })).send().await.unwrap()).await;
        let label = imported.connected.service.post("/api/labels", json!({ "name": "Own", "color": "red" })).await;
        imported.choose(json!([{ "id": PRIMARY, "board_id": imported.board, "label_id": label["id"] }])).await;
        imported
    }

    async fn choose(&self, imports: Value) {
        let request = self.connected.service.request(Method::PATCH, "/api/google").json(&json!({ "imports": imports }));
        assert_eq!(request.send().await.unwrap().status(), StatusCode::NO_CONTENT);
    }

    async fn list(&self, name: &str) -> Value {
        let board = self.connected.service.get(&format!("/api/boards/{}", self.board)).await;
        board["lists"].as_array().unwrap().iter().find(|list| list["name"] == name).unwrap().clone()
    }

    async fn cards(&self, list: &str) -> Vec<Value> {
        self.list(list).await["cards"].as_array().unwrap().clone()
    }

    fn put(&self, id: &str, title: &str, start: i64, end: i64) {
        let event = json!({ "summary": title, "start": moment(start), "end": moment(end) });
        self.change(id, event);
    }

    /// An event of the series "lesson".
    fn put_lesson(&self, id: &str, start: i64) {
        self.put(id, "Lesson", start, start + 60);
        self.change(id, json!({ "recurringEventId": "lesson", "originalStartTime": moment(start) }));
    }

    fn change(&self, id: &str, event: Value) {
        self.connected.google.data().put_event(PRIMARY, id, event);
    }
}

#[tokio::test]
async fn events_of_other_calendars_become_cards() {
    let imported = Imported::start().await;
    let connected = &imported.connected;
    imported.put("repair", "Repair", DAY, DAY + 120);
    imported.change(
        "repair",
        json!({ "location": "Warsaw", "description": "Take the box", "htmlLink": "https://calendar.google.com/r" }),
    );
    imported.put("old", "Old", -2 * DAY, -DAY);
    imported.put("far", "Far", 40 * DAY, 41 * DAY);
    imported.put("declined", "Declined", DAY, DAY + 60);
    imported.change("declined", json!({ "attendees": [{ "self": true, "responseStatus": "declined" }] }));
    imported.put("birthday", "Birthday", DAY, DAY + 60);
    imported.change("birthday", json!({ "eventType": "birthday" }));
    connected.sync().await;
    let [card] = &imported.cards("Later").await[..] else { panic!() };
    assert_eq!((&card["title"], &card["labels"][0]["name"]), (&json!("Repair"), &json!("Own")));
    assert_eq!((&card["start"], &card["due"]), (&json!(local(DAY)), &json!(local(DAY + 120))));
    assert_eq!((&card["event_url"], &card["repeats"]), (&json!("https://calendar.google.com/r"), &json!(false)));
    let id = card["id"].as_i64().unwrap();
    assert_eq!(connected.read(id).await["description"], "Warsaw\n\nTake the box");

    // It is not copied into our calendar, and the planner shows it only once.
    connected.sync().await;
    assert_eq!((connected.events().len(), connected.tasks().len()), (0, 0));
    let range = format!("/api/google/events?from={}&to={}", &local(0)[..10], &local(3 * DAY)[..10]);
    assert!(!connected.service.get(&range).await.to_string().contains("Repair"));

    // Only Google changes the title and the dates.
    for patch in [json!({ "title": "Mine" }), json!({ "due": "" }), json!({ "start": "" })] {
        let request = connected.service.request(Method::PATCH, &format!("/api/cards/{id}")).json(&patch);
        assert_eq!(request.send().await.unwrap().status(), StatusCode::BAD_REQUEST, "{patch}");
    }
    connected.patch(id, json!({ "title": "Repair", "description": "Mine" })).await;
    imported.put("repair", "New repair", 2 * DAY, 2 * DAY + 60);
    connected.sync().await;
    let card = connected.read(id).await;
    assert_eq!((&card["title"], &card["description"]), (&json!("New repair"), &json!("Mine")));
    assert_eq!((&card["due"], &card["history"][0]["actor"]), (&json!(local(2 * DAY + 60)), &json!("google")));

    // Without a change in Google, nothing changes here.
    let revision = connected.service.get("/api/me").await["revision"].clone();
    connected.sync().await;
    assert_eq!(connected.service.get("/api/me").await["revision"], revision);

    // A broken calendar does not stop other cards, and its cards stay.
    connected.google.data().broken_calendar = Some(PRIMARY.into());
    connected.card("Call", "2027-03-01T10:00").await;
    connected.sync().await;
    assert_eq!((connected.events().len(), imported.cards("Later").await.len()), (1, 1));
    assert!(connected.service.get("/api/google").await["error"].is_string());
    connected.google.data().broken_calendar = None;

    // A deleted event takes its card away, and an event that comes back brings it back.
    imported.change("repair", json!({ "status": "cancelled" }));
    connected.sync().await;
    assert_eq!(connected.read(id).await["archived"], true);
    imported.change("repair", json!({ "status": "confirmed" }));
    connected.sync().await;
    assert_eq!(connected.read(id).await["archived"], false);
}

#[tokio::test]
async fn a_series_has_one_card() {
    let imported = Imported::start().await;
    let connected = &imported.connected;
    for (id, day) in [("lesson_1", 1), ("lesson_2", 3), ("lesson_3", 5)] {
        imported.put_lesson(id, day * DAY);
    }
    connected.sync().await;
    let [card] = &imported.cards("Later").await[..] else { panic!() };
    assert_eq!((&card["start"], &card["repeats"]), (&json!(local(DAY)), &json!(true)));
    let id = card["id"].as_i64().unwrap();

    // The card that is done comes back with the next event.
    connected.patch(id, json!({ "done": true })).await;
    connected.sync().await;
    let card = connected.read(id).await;
    assert_eq!(
        (&card["done"], &card["list"], &card["start"]),
        (&json!(false), &json!("Later"), &json!(local(3 * DAY)))
    );
    connected.sync().await;
    assert_eq!(connected.read(id).await["start"], json!(local(3 * DAY)));

    // One event moves, and then it is cancelled.
    imported.change("lesson_2", json!({ "start": moment(4 * DAY), "end": moment(4 * DAY + 90) }));
    connected.sync().await;
    assert_eq!(connected.read(id).await["due"], json!(local(4 * DAY + 90)));
    imported.change("lesson_2", json!({ "status": "cancelled" }));
    connected.sync().await;
    assert_eq!(connected.read(id).await["start"], json!(local(5 * DAY)));

    // After the last event, the card stays done until there is a new one.
    connected.patch(id, json!({ "done": true })).await;
    connected.sync().await;
    let card = connected.read(id).await;
    assert_eq!((&card["done"], &card["event_url"]), (&json!(true), &json!(null)));
    connected.patch(id, json!({ "archived": true })).await;
    imported.put_lesson("lesson_4", 7 * DAY);
    connected.sync().await;
    let card = connected.read(id).await;
    assert_eq!((&card["done"], &card["archived"], &card["list"]), (&json!(false), &json!(false), &json!("Later")));

    // An open card in the archive does not come back, and a deleted one is not created again.
    connected.patch(id, json!({ "archived": true })).await;
    imported.put_lesson("lesson_5", 6 * DAY);
    connected.sync().await;
    assert_eq!(connected.read(id).await["archived"], true);
    let deleted = connected.service.request(Method::DELETE, &format!("/api/cards/{id}")).send().await.unwrap();
    assert!(deleted.status().is_success());
    connected.sync().await;
    assert!(imported.cards("Later").await.is_empty());
}

#[tokio::test]
async fn a_calendar_can_leave_the_board() {
    let imported = Imported::start().await;
    let connected = &imported.connected;
    imported.put("a", "Open", DAY, DAY + 60);
    imported.put("b", "Finished", DAY, DAY + 60);
    connected.sync().await;
    let cards = imported.cards("Later").await;
    // Another label also comes to the cards that are here, and their own labels stay.
    let other = connected.service.post("/api/labels", json!({ "name": "Other", "color": "blue" })).await["id"].clone();
    let own = connected.service.post("/api/labels", json!({ "name": "Mine", "color": "pink" })).await["id"].clone();
    let first = cards[0]["id"].as_i64().unwrap();
    connected.patch(first, json!({ "label_ids": [cards[0]["labels"][0]["id"], own] })).await;
    imported.choose(json!([{ "id": PRIMARY, "board_id": imported.board, "label_id": other }])).await;
    let labels = connected.read(first).await["labels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|label| label["name"].clone())
        .collect::<Vec<_>>();
    assert_eq!(labels, ["Other", "Mine"]);

    let finished = cards.iter().find(|card| card["title"] == "Finished").unwrap()["id"].as_i64().unwrap();
    connected.patch(finished, json!({ "done": true })).await;
    connected.sync().await;
    connected.sync().await;
    assert_eq!(connected.read(finished).await["done"], true, "an event that does not repeat stays done");
    imported.choose(json!([])).await;
    connected.sync().await;
    assert_eq!((imported.cards("Later").await.len(), imported.cards("Done").await.len()), (0, 1));
    assert_eq!(connected.events().len(), 0);
    let status = connected.service.get("/api/google").await;
    assert_eq!(status["calendars"][0]["board_id"], json!(null));

    // Without Google, the owner can change the cards.
    imported.choose(json!([{ "id": PRIMARY, "board_id": imported.board, "label_id": null }])).await;
    connected.sync().await;
    let card = imported.cards("Later").await[0]["id"].as_i64().unwrap();
    connected.service.request(Method::DELETE, "/api/google").send().await.unwrap();
    connected.patch(card, json!({ "title": "Mine" })).await;
}

#[tokio::test]
async fn each_person_has_an_own_account() {
    let (mut service, google) = Service::start_with_google().await;
    let team = service.team("Band").await;
    let (_, list) = service.team_board(team).await;
    let anna = service.join("anna", json!({ "team_id": team })).await;
    let (anna_id, cookie) = (anna.id().await, anna.cookie);
    let owner = std::mem::replace(&mut service.cookie, cookie);
    connect(&service).await;
    let mut connected = Connected { service, google };
    connected.sync().await;
    // Anna changes cards as the owner does, so the helper works for both.
    let as_owner = |connected: &mut Connected| std::mem::replace(&mut connected.service.cookie, owner.clone());

    connected.card("Own", "2027-03-01").await;
    let anna = as_owner(&mut connected);
    assert_eq!(connected.service.get("/api/google").await["connected"], false);
    connected.card("Of the owner", "2027-03-01").await;
    let new = |title: &str, people: Value| json!({ "list_id": list, "title": title, "due": "2027-03-02", "assignee_ids": people });
    connected.service.post("/api/cards", new("For nobody", json!([]))).await;
    let card = connected.service.post("/api/cards", new("For Anna", json!([anna_id]))).await["id"].as_i64().unwrap();
    connected.service.cookie = anna.clone();
    connected.sync().await;
    let titles = |connected: &Connected| {
        let mut titles: Vec<_> =
            connected.tasks().iter().map(|task| task["title"].as_str().unwrap().to_owned()).collect();
        titles.sort();
        titles
    };
    assert_eq!(titles(&connected), ["For Anna", "Own"]);

    // One person cannot archive a card of the team by accident, so the task comes back.
    let task = connected.tasks().into_iter().find(|task| task["title"] == "For Anna").unwrap();
    connected.put_task(&task["id"], json!({ "deleted": true }));
    connected.sync().await;
    assert_eq!(connected.read(card).await["archived"], false);
    assert_eq!(titles(&connected), ["For Anna", "Own"]);
    let task = connected.tasks().into_iter().find(|task| task["title"] == "For Anna").unwrap();
    connected.put_task(&task["id"], json!({ "status": "completed" }));
    connected.sync().await;
    let read = connected.read(card).await;
    assert_eq!((&read["done"], &read["history"][0]["actor"]), (&json!(true), &json!("google")));
    assert_eq!(read["history"][0]["author"]["handle"], "anna");

    // A person who only reads the board cannot change the card in Google either.
    let board = read["board_id"].as_i64().unwrap();
    as_owner(&mut connected);
    connected.patch(card, json!({ "done": false })).await;
    let role = connected.service.request(Method::PUT, &format!("/api/boards/{board}/members/{anna_id}"));
    assert!(role.json(&json!({ "role": "viewer" })).send().await.unwrap().status().is_success());
    connected.service.cookie = anna;
    connected.sync().await;
    let task = connected.tasks().into_iter().find(|task| task["title"] == "For Anna").unwrap();
    assert_eq!(task["status"], "needsAction");
    connected.put_task(&task["id"], json!({ "title": "Changed" }));
    connected.sync().await;
    assert_eq!(connected.read(card).await["title"], "For Anna");
    assert_eq!(titles(&connected), ["For Anna", "Own"]);

    // Without the card, its task goes away.
    as_owner(&mut connected);
    connected.patch(card, json!({ "assignee_ids": [] })).await;
    connected.service.cookie = connected.service.join("zoe", json!({})).await.cookie;
    let synced = connected.service.post("/api/google/sync", json!({})).await;
    assert_eq!(synced["synced"], false, "Zoe has no account");
}
