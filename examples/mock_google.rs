//! The parts of Google Calendar and Google Tasks that cfbrello uses, for development and tests.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard},
};

use axum::{
    Form, Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{any, get, post},
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

type Fields = HashMap<String, String>;
type Answer = Result<Json<Value>, (StatusCode, Json<Value>)>;

pub const ZONE: &str = "Europe/Berlin";
const OFFSET: &str = "+01:00";

/// Things in the order of their last change. The number is the time of the change.
type Things = BTreeMap<String, (u64, Value)>;

#[derive(Default)]
pub struct Data {
    pub calendars: BTreeMap<String, Value>,
    /// Events of each calendar.
    pub events: HashMap<String, Things>,
    pub tasks: Things,
    /// Number of requests that wanted to change something.
    pub writes: usize,
    /// Refresh tokens that work.
    pub grants: Vec<String>,
    /// Permissions that the owner does not give.
    pub refused_scope: Option<String>,
    /// Sync tokens before this time are too old.
    pub oldest_token: u64,
    /// The next new task is stored, but the answer is an error.
    pub lose_next_answer: bool,
    /// The events of this calendar are not available.
    pub broken_calendar: Option<String>,
    /// Messages that Firebase got.
    pub pushes: Vec<Value>,
    /// Firebase refuses the next messages with this status and code.
    pub push_error: Option<(u16, &'static str)>,
    clock: u64,
}

impl Data {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    pub fn put_event(&mut self, calendar: &str, id: &str, changes: Value) {
        let time = self.tick();
        let events = self.events.entry(calendar.into()).or_default();
        let event = events.entry(id.into()).or_insert((0, json!({ "id": id, "status": "confirmed" })));
        event.0 = time;
        merge(&mut event.1, changes);
    }

    pub fn put_task(&mut self, id: &str, changes: Value) {
        let time = self.tick();
        let task = self.tasks.entry(id.into()).or_insert((0, json!({ "id": id, "status": "needsAction" })));
        task.0 = time;
        merge(&mut task.1, changes);
        task.1["updated"] = updated(time).into();
    }

    /// The ID of the calendar that cfbrello made.
    pub fn ours(&self) -> String {
        self.calendars.keys().find(|id| id.starts_with("made")).expect("cfbrello made a calendar").clone()
    }
}

fn updated(time: u64) -> String {
    format!("2027-01-01T00:{:02}:{:02}.{:03}Z", time / 60_000, time / 1000 % 60, time % 1000)
}

/// Null removes a field, as in Google.
fn merge(old: &mut Value, new: Value) {
    match new {
        Value::Object(new) => {
            if !old.is_object() {
                *old = json!({});
            }
            for (name, value) in new {
                if value.is_null() {
                    old.as_object_mut().unwrap().remove(&name);
                } else {
                    merge(&mut old[name], value);
                }
            }
        }
        new => *old = new,
    }
}

#[derive(Clone, Default)]
pub struct Google(Arc<Mutex<Data>>);

impl Google {
    /// An account with one calendar.
    pub fn new() -> Self {
        let google = Self::default();
        google.data().calendars.insert(
            "me@example.com".into(),
            json!({ "summary": "Personal", "primary": true, "timeZone": ZONE, "accessRole": "owner" }),
        );
        google
    }

    pub fn data(&self) -> MutexGuard<'_, Data> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub async fn serve(self, listener: TcpListener) {
        let router = Router::new()
            .route("/auth", get(authorize))
            .route("/token", post(token))
            .route("/revoke", post(revoke))
            .route("/calendar/users/me/calendarList", get(calendar_list))
            .route("/calendar/calendars", post(create_calendar))
            .route("/calendar/calendars/{calendar}/events", get(list_events).post(create_event))
            .route("/calendar/calendars/{calendar}/events/{id}", any(change_event))
            .route("/tasks/lists/@default/tasks", get(list_tasks).post(create_task))
            .route("/tasks/lists/@default/tasks/{id}", any(change_task))
            .route("/fcm/token", post(push_token))
            .route("/fcm/v1/projects/{project}/messages:send", post(push))
            .with_state(self);
        axum::serve(listener, router).await.unwrap();
    }
}

/// Checks the signature of the service account, which has the key of the mock identity provider.
async fn push_token(Form(form): Form<Fields>) -> Json<Value> {
    use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
    use rsa::{PrivateKey, pkcs1::DecodeRsaPrivateKey, pkcs1v15, sha2::Sha256, signature::Verifier};
    assert_eq!(form["grant_type"], "urn:ietf:params:oauth:grant-type:jwt-bearer");
    let (content, signature) = form["assertion"].rsplit_once('.').unwrap();
    let key = PrivateKey::from_pkcs1_pem(include_str!("mock_oidc.pem")).unwrap();
    let signature = BASE64_URL_SAFE_NO_PAD.decode(signature).unwrap();
    let signature = pkcs1v15::Signature::try_from(signature.as_slice()).unwrap();
    pkcs1v15::VerifyingKey::<Sha256>::new(key.to_public_key()).verify(content.as_bytes(), &signature).unwrap();
    let claims = BASE64_URL_SAFE_NO_PAD.decode(content.split_once('.').unwrap().1).unwrap();
    let claims: Value = serde_json::from_slice(&claims).unwrap();
    assert_eq!(claims["iss"], "push@example.com");
    assert_eq!(claims["scope"], "https://www.googleapis.com/auth/firebase.messaging");
    assert!(claims["aud"].as_str().unwrap().ends_with("/fcm/token"));
    assert_eq!(claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap(), 3600);
    Json(json!({ "access_token": "access", "token_type": "Bearer", "expires_in": 3599 }))
}

async fn push(
    State(google): State<Google>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(body): Json<Value>,
) -> Answer {
    check(&headers)?;
    assert_eq!(project, "board-push");
    let mut data = google.data();
    if let Some((status, code)) = data.push_error {
        let error = json!({ "error": { "code": status, "message": "no", "details": [{ "errorCode": code }] } });
        return Err((StatusCode::from_u16(status).unwrap(), Json(error)));
    }
    data.pushes.push(body["message"].clone());
    Ok(Json(json!({ "name": "projects/board-push/messages/1" })))
}

fn refuse<T>(status: u16, message: &str) -> Result<T, (StatusCode, Json<Value>)> {
    let status = StatusCode::from_u16(status).unwrap();
    Err((status, Json(json!({ "error": { "code": status.as_u16(), "message": message } }))))
}

fn check(headers: &HeaderMap) -> Result<(), (StatusCode, Json<Value>)> {
    match headers.get("authorization") {
        Some(value) if value == "Bearer access" => Ok(()),
        _ => refuse(401, "Invalid Credentials"),
    }
}

async fn authorize(State(google): State<Google>, Query(request): Query<Fields>) -> Redirect {
    assert_eq!((request["access_type"].as_str(), request["prompt"].as_str()), ("offline", "consent"));
    let refused = google.data().refused_scope.clone();
    let scopes: Vec<_> = request["scope"].split(' ').filter(|scope| Some(*scope) != refused.as_deref()).collect();
    // The code has the scopes, so nothing must remember them.
    let code = scopes.join("+");
    Redirect::to(&format!("{}?code={code}&state={}", request["redirect_uri"], request["state"]))
}

async fn token(State(google): State<Google>, Form(form): Form<Fields>) -> Response {
    assert_eq!((form["client_id"].as_str(), form["client_secret"].as_str()), ("id", "secret"));
    let mut data = google.data();
    let mut answer = json!({ "access_token": "access", "token_type": "Bearer", "expires_in": 3599 });
    if form["grant_type"] == "authorization_code" {
        let grant = format!("refresh-{}", data.tick());
        data.grants.push(grant.clone());
        merge(&mut answer, json!({ "refresh_token": grant, "scope": form["code"] }));
    } else if !data.grants.contains(&form["refresh_token"]) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_grant" }))).into_response();
    }
    Json(answer).into_response()
}

async fn revoke(State(google): State<Google>, Form(form): Form<Fields>) {
    google.data().grants.retain(|grant| *grant != form["token"]);
}

async fn calendar_list(State(google): State<Google>, headers: HeaderMap) -> Answer {
    check(&headers)?;
    let data = google.data();
    let items = data.calendars.iter().map(|(id, calendar)| {
        let mut calendar = calendar.clone();
        calendar["id"] = id.as_str().into();
        calendar
    });
    Ok(Json(json!({ "items": items.collect::<Vec<_>>() })))
}

async fn create_calendar(State(google): State<Google>, headers: HeaderMap, Json(mut new): Json<Value>) -> Answer {
    check(&headers)?;
    let mut data = google.data();
    let id = format!("made{}@group.calendar.google.com", data.tick());
    new["accessRole"] = "owner".into();
    data.calendars.insert(id.clone(), new.clone());
    new["id"] = id.into();
    Ok(Json(new))
}

/// Adds the zone to the times, as Google does.
fn with_offset(mut event: Value) -> Value {
    for name in ["start", "end"] {
        if let Some(time) = event[name]["dateTime"].as_str().filter(|time| time.len() == 19) {
            event[name]["dateTime"] = format!("{time}{OFFSET}").into();
        }
    }
    event
}

/// Pages have two events, so that also the tests need more than one.
async fn list_events(
    State(google): State<Google>,
    headers: HeaderMap,
    Path(calendar): Path<String>,
    Query(query): Query<Fields>,
) -> Answer {
    check(&headers)?;
    let data = google.data();
    if !data.calendars.contains_key(&calendar) {
        return refuse(404, "Not Found");
    }
    if data.broken_calendar.as_deref() == Some(calendar.as_str()) {
        return refuse(500, "Backend Error");
    }
    assert_eq!(query["timeZone"], ZONE);
    let after: Option<u64> = query.get("syncToken").map(|token| token.parse().unwrap());
    if after.is_some_and(|after| after < data.oldest_token) {
        return refuse(410, "Sync token is no longer valid, a full sync is required.");
    }
    let empty = Things::new();
    let mut events: Vec<_> = data.events.get(&calendar).unwrap_or(&empty).values().collect();
    events.sort_by_key(|(time, _)| *time);
    let found = events.into_iter().filter(|(time, event)| match after {
        Some(after) => *time > after,
        None => event["status"] != "cancelled",
    });
    let mut found: Vec<_> = found.map(|(_, event)| with_offset(event.clone())).collect();
    if let (Some(from), Some(to)) = (query.get("timeMin"), query.get("timeMax")) {
        assert_eq!((query["singleEvents"].as_str(), query["orderBy"].as_str()), ("true", "startTime"));
        found.retain(|event| {
            instant(&event["end"]) > from.parse().unwrap() && instant(&event["start"]) < to.parse().unwrap()
        });
        found.sort_by_key(|event| instant(&event["start"]));
        // The planner reads only one page.
        if query.contains_key("fields") {
            return Ok(Json(json!({ "items": found })));
        }
    }
    let start: usize = query.get("pageToken").map_or(0, |page| page.parse().unwrap());
    let rest = found.split_off(start.min(found.len()));
    let mut answer = json!({ "items": rest.iter().take(2).collect::<Vec<_>>() });
    if rest.len() > 2 {
        answer["nextPageToken"] = (start + 2).to_string().into();
    } else {
        answer["nextSyncToken"] = data.clock.to_string().into();
    }
    Ok(Json(answer))
}

fn instant(moment: &Value) -> jiff::Timestamp {
    let date = moment["date"].as_str().map(|date| format!("{date}T00:00:00{OFFSET}"));
    date.as_deref().or(moment["dateTime"].as_str()).expect("an event has times").parse().unwrap()
}

fn check_event(event: &Value) -> Result<(), (StatusCode, Json<Value>)> {
    for name in ["start", "end"] {
        if event[name]["date"].is_string() == event[name]["dateTime"].is_string() {
            return refuse(400, "Invalid start or end time.");
        }
    }
    Ok(())
}

async fn create_event(
    State(google): State<Google>,
    headers: HeaderMap,
    Path(calendar): Path<String>,
    Json(new): Json<Value>,
) -> Answer {
    check(&headers)?;
    let mut data = google.data();
    data.writes += 1;
    let id = new["id"].as_str().unwrap().to_owned();
    if id.len() < 5 || !id.chars().all(|c| matches!(c, '0'..='9' | 'a'..='v')) {
        return refuse(400, "Invalid resource id value.");
    }
    if new["summary"] == "refuse" {
        return refuse(400, "Bad summary");
    }
    check_event(&new)?;
    if data.events.get(&calendar).is_some_and(|events| events.contains_key(&id)) {
        return refuse(409, "The requested identifier already exists.");
    }
    data.put_event(&calendar, &id, new);
    Ok(Json(data.events[&calendar][&id].1.clone()))
}

async fn change_event(
    State(google): State<Google>,
    method: Method,
    headers: HeaderMap,
    Path((calendar, id)): Path<(String, String)>,
    body: String,
) -> Answer {
    check(&headers)?;
    let mut data = google.data();
    data.writes += 1;
    let Some((_, event)) = data.events.get(&calendar).and_then(|events| events.get(&id)) else {
        return refuse(404, "Not Found");
    };
    if method == Method::DELETE {
        if event["status"] == "cancelled" {
            return refuse(410, "Resource has been deleted");
        }
        data.put_event(&calendar, &id, json!({ "status": "cancelled" }));
        return Ok(Json(Value::Null));
    }
    assert_eq!(method, Method::PATCH);
    let changes: Value = serde_json::from_str(&body).unwrap();
    let mut event = event.clone();
    merge(&mut event, changes.clone());
    check_event(&event)?;
    data.put_event(&calendar, &id, changes);
    Ok(Json(event))
}

async fn list_tasks(State(google): State<Google>, headers: HeaderMap, Query(query): Query<Fields>) -> Answer {
    check(&headers)?;
    assert!(["showCompleted", "showHidden", "showDeleted"].iter().all(|name| query[*name] == "true"));
    let after = &query["updatedMin"];
    let data = google.data();
    let tasks =
        data.tasks.values().map(|(_, task)| task).filter(|task| task["updated"].as_str().unwrap() >= after.as_str());
    Ok(Json(json!({ "items": tasks.collect::<Vec<_>>() })))
}

/// Google keeps only the date.
fn without_time(mut task: Value) -> Value {
    if let Some(due) = task["due"].as_str() {
        task["due"] = format!("{}T00:00:00.000Z", &due[..10]).into();
    }
    task
}

async fn create_task(State(google): State<Google>, headers: HeaderMap, Json(new): Json<Value>) -> Answer {
    check(&headers)?;
    let mut data = google.data();
    data.writes += 1;
    let id = format!("task{}", data.tick());
    data.put_task(&id, without_time(new));
    if std::mem::take(&mut data.lose_next_answer) {
        return refuse(503, "Backend Error");
    }
    Ok(Json(data.tasks[&id].1.clone()))
}

async fn change_task(
    State(google): State<Google>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: String,
) -> Answer {
    check(&headers)?;
    let mut data = google.data();
    data.writes += 1;
    if !data.tasks.contains_key(&id) {
        return refuse(404, "Not Found");
    }
    if method == Method::DELETE {
        data.put_task(&id, json!({ "deleted": true }));
        return Ok(Json(Value::Null));
    }
    assert_eq!(method, Method::PATCH);
    data.put_task(&id, without_time(serde_json::from_str(&body).unwrap()));
    Ok(Json(data.tasks[&id].1.clone()))
}

#[allow(dead_code, reason = "the tests use only `Google`")]
#[tokio::main]
async fn main() {
    let google = Google::new();
    add_examples(&mut google.data());
    let listener = TcpListener::bind("127.0.0.1:9001").await.unwrap();
    println!(
        "CFBRELLO_GOOGLE_API=http://127.0.0.1:9001 CFBRELLO_GOOGLE_CLIENT_ID=id CFBRELLO_GOOGLE_CLIENT_SECRET=secret"
    );
    google.serve(listener).await;
}

#[allow(dead_code)]
fn add_examples(data: &mut Data) {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 / 86400;
    let day = |later: i64| jiff::civil::date(1970, 1, 1).saturating_add(jiff::Span::new().days(days + later));
    let time = |later, clock: &str| json!({ "dateTime": format!("{}T{clock}:00", day(later)) });
    let link = "https://calendar.google.com/";
    data.calendars.insert("team".into(), json!({ "summary": "Team", "timeZone": ZONE, "accessRole": "reader" }));
    for (id, title, start, end) in [
        ("standup", "Standup", time(0, "10:00"), time(0, "10:15")),
        ("dentist", "Dentist", time(1, "15:00"), time(1, "16:00")),
        ("trip", "Trip to the mountains", json!({ "date": day(3) }), json!({ "date": day(6) })),
    ] {
        let event = json!({ "summary": title, "start": start, "end": end, "htmlLink": link });
        data.put_event("me@example.com", id, event);
    }
    let review = json!({ "summary": "Review", "start": time(0, "14:00"), "end": time(0, "15:00"), "htmlLink": link });
    data.put_event("team", "review", review);
}
