//! Google Calendar and Google Tasks. Cards with a time are events in their own calendar, cards with only a date are
//! tasks. Events of the other calendars are in the planner, and those of some calendars become cards.

mod client;
mod import;
mod sync;

use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Query, State},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use futures_util::future::try_join_all;
use http::{HeaderMap, Method, StatusCode, header};
use jiff::{ToSpan, civil};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    app::App,
    auth,
    db::{json_text, sql},
    error::{Result, bad},
    secret,
    store::{Actor, ImportedCalendar, ImportedEvent},
};
use client::{Client, Service, config, post_form, tokens};
pub use sync::{Progress, sync};

const FLOW_SECONDS: i64 = 10 * 60;
const SCOPES: [&str; 4] = [
    "https://www.googleapis.com/auth/calendar.app.created",
    "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
    "https://www.googleapis.com/auth/calendar.events.readonly",
    "https://www.googleapis.com/auth/tasks",
];
/// Where a person comes from and returns to.
const SETTINGS: &str = "/settings?tab=connections";
const REVOKED: &str = "Google ended the access. Connect again.";

/// All routes are only for people who are signed in. Each person connects an own account.
pub fn router() -> Router<App> {
    Router::new()
        .route("/auth/google", get(connect))
        .route("/auth/google/callback", get(callback))
        .route("/api/google", get(status).patch(choose_calendars).delete(disconnect))
        .route("/api/google/sync", post(sync_now))
        .route("/api/google/events", get(events))
}

#[derive(Clone, Deserialize)]
struct Account {
    user_id: i64,
    refresh_token: String,
    origin: String,
    calendar_id: String,
    time_zone: String,
    #[serde(deserialize_with = "json_text")]
    calendars: Vec<String>,
    events_token: Option<String>,
    tasks_since: Option<String>,
    synced_at: i64,
    error: Option<String>,
}

impl Account {
    async fn load(app: &App, actor: &Actor) -> Result<Option<Self>> {
        app.db.optional(sql!("SELECT * FROM google_user WHERE user_id = ?", actor.id())).await
    }

    /// Gets a new access token. Without access, the owner must connect again.
    async fn client<'a>(&self, app: &'a App) -> Result<Client<'a>> {
        match tokens(app, "refresh_token", &[("refresh_token", &self.refresh_token)]).await? {
            Some(tokens) => Ok(Client::new(app, tokens.access_token)),
            None => {
                let end = "UPDATE google_user SET refresh_token = '', error = ? WHERE refresh_token = ?";
                if !app.db.is_read_only() {
                    app.db.run(sql!(end, REVOKED, self.refresh_token)).await?;
                }
                bad(REVOKED)
            }
        }
    }
}

fn callback_url(app: &App) -> String {
    format!("{}/auth/google/callback", app.config.origin())
}

async fn connect(State(app): State<App>) -> Result<Response> {
    let google = config(&app)?;
    let state = secret::random();
    let insert = "INSERT INTO login_flow (hash, nonce, verifier, return_to, expires_at)
        VALUES (?, '', '', '', unixepoch() + ?)";
    app.db.run(sql!(insert, secret::hash(&state), FLOW_SECONDS)).await?;
    let query = [
        ("client_id", google.client_id.as_str()),
        ("redirect_uri", &callback_url(&app)),
        ("response_type", "code"),
        ("scope", &SCOPES.join(" ")),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("state", &state),
    ];
    // Everybody can make a state at the sign-in, so the cookie connects this one to the browser of the owner.
    let cookie = auth::set_cookie(&app, "google", &state, FLOW_SECONDS);
    let url = google.url(Service::SignIn, &[], &query);
    Ok(([(header::SET_COOKIE, cookie)], Redirect::to(url.as_str())).into_response())
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
}

async fn callback(
    State(app): State<App>,
    actor: Actor,
    headers: HeaderMap,
    Query(query): Query<CallbackQuery>,
) -> Result<Response> {
    let state = query.state.unwrap_or_default();
    if state.is_empty() || auth::cookie(&app, &headers, "google") != Some(&state) {
        return bad("This connection is not valid in this browser. Open the settings and connect again.");
    }
    let delete = "DELETE FROM login_flow WHERE hash = ? AND expires_at > unixepoch() RETURNING hash";
    if app.db.optional::<Value>(sql!(delete, secret::hash(&state))).await?.is_none() {
        return bad("This connection is too old. Open the settings and connect again.");
    }
    // Without a code, the owner changed their mind.
    if let Some(code) = query.code {
        save_account(&app, &actor, &code).await?;
    }
    let cookie = auth::set_cookie(&app, "google", "", 0);
    Ok(([(header::SET_COOKIE, cookie)], Redirect::to(SETTINGS)).into_response())
}

async fn save_account(app: &App, actor: &Actor, code: &str) -> Result<()> {
    let fields = [("code", code), ("redirect_uri", &callback_url(app))];
    let Some(tokens) = tokens(app, "authorization_code", &fields).await? else {
        return bad("Google does not accept the code. Open the settings and connect again.");
    };
    let granted: Vec<_> = tokens.scope.split(' ').collect();
    if !SCOPES.iter().all(|scope| granted.contains(scope)) {
        return bad("cfbrello needs all permissions on the page of Google. Open the settings and connect again.");
    }
    let Some(refresh_token) = tokens.refresh_token else {
        return bad("Google sent no refresh token. Open the settings and connect again.");
    };
    let client = Client::new(app, tokens.access_token);
    let origin = app.config.origin();
    let calendars = calendars(&client).await?;
    let Some(primary) = calendars.iter().find(|calendar| calendar.primary) else {
        return bad("This Google account has no calendar");
    };
    let calendar_id = match calendars.iter().find(|calendar| calendar.is_ours(&origin)) {
        Some(calendar) => calendar.id.clone(),
        None => create_calendar(&client, &origin, &primary.time_zone).await?,
    };
    // With the same calendar, the synchronization continues. Another account starts from nothing.
    let user = actor.id();
    let clean = |table: &str| {
        sql!(
            format!(
                "DELETE FROM {table} WHERE user_id = ?1
                 AND NOT EXISTS (SELECT 1 FROM google_user WHERE user_id = ?1 AND calendar_id = ?2)"
            ),
            user,
            calendar_id
        )
    };
    app.db
        .batch(vec![
            clean("google_card"),
            clean("google_event"),
            clean("google_source"),
            sql!("DELETE FROM google_user WHERE user_id = ? AND calendar_id <> ?", user, calendar_id),
            sql!(
                "INSERT INTO google_user (user_id, refresh_token, origin, calendar_id, time_zone, calendars)
                 VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT DO UPDATE SET refresh_token = excluded.refresh_token,
                 origin = excluded.origin, time_zone = excluded.time_zone, synced_at = 0, error = NULL",
                user,
                refresh_token,
                origin,
                calendar_id,
                primary.time_zone,
                json!([primary.id]).to_string()
            ),
        ])
        .await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Calendar {
    id: String,
    summary: String,
    summary_override: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    time_zone: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    access_role: String,
}

impl Calendar {
    fn is_ours(&self, origin: &str) -> bool {
        self.access_role == "owner" && self.description == about(origin)
    }
}

/// Also shows which calendar belongs to this site.
fn about(origin: &str) -> String {
    format!("Cards with a time from {origin}")
}

async fn calendars(client: &Client<'_>) -> Result<Vec<Calendar>> {
    let query = [("maxResults", "250")];
    let mut answer = client.get(Service::Calendar, &["users", "me", "calendarList"], &query).await?.good()?;
    Ok(serde_json::from_value(answer["items"].take())?)
}

/// Returns the ID of the new calendar.
async fn create_calendar(client: &Client<'_>, origin: &str, time_zone: &str) -> Result<String> {
    let body = json!({ "summary": "cfbrello", "description": about(origin), "timeZone": time_zone });
    let answer = client.send(Method::POST, Service::Calendar, &["calendars"], &[], Some(&body)).await?.good()?;
    match answer["id"].as_str() {
        Some(id) => Ok(id.to_owned()),
        None => bad("Google did not create the calendar"),
    }
}

#[derive(Default, Serialize)]
struct Status {
    /// False if the configuration has no client for Google.
    available: bool,
    connected: bool,
    calendars: Vec<ShownCalendar>,
    /// Unix seconds. 0 before the first synchronization.
    synced_at: i64,
    error: Option<String>,
}

#[derive(Serialize)]
struct ShownCalendar {
    id: String,
    name: String,
    shown: bool,
    /// The board on which the events become cards.
    board_id: Option<i64>,
    /// The label of these cards.
    label_id: Option<i64>,
}

async fn status(State(app): State<App>, actor: Actor) -> Result<Json<Status>> {
    let available = app.config.google.is_some();
    let Some(account) = Account::load(&app, &actor).await?.filter(|_| available) else {
        return Ok(Json(Status { available, ..Status::default() }));
    };
    let mut status =
        Status { available, synced_at: account.synced_at, error: account.error.clone(), ..Status::default() };
    if account.refresh_token.is_empty() {
        return Ok(Json(status));
    }
    let found = async { calendars(&account.client(&app).await?).await }.await;
    let imported = app.store(&actor).imported_calendars().await?;
    match found {
        Ok(found) => {
            let others = found.into_iter().filter(|calendar| calendar.id != account.calendar_id);
            status.calendars = others
                .map(|calendar| {
                    let import = imported.iter().find(|import| import.id == calendar.id);
                    ShownCalendar {
                        shown: account.calendars.contains(&calendar.id),
                        name: calendar.summary_override.unwrap_or(calendar.summary),
                        board_id: import.map(|import| import.board_id),
                        label_id: import.and_then(|import| import.label_id),
                        id: calendar.id,
                    }
                })
                .collect();
        }
        Err(error) => status.error = Some(error.to_string()),
    }
    status.connected = status.error.as_deref() != Some(REVOKED);
    Ok(Json(status))
}

#[derive(Deserialize)]
struct Choice {
    /// All calendars of the planner.
    calendars: Option<Vec<String>>,
    /// All calendars whose events become cards.
    imports: Option<Vec<ImportedCalendar>>,
}

async fn choose_calendars(State(app): State<App>, actor: Actor, Json(choice): Json<Choice>) -> Result<StatusCode> {
    if let Some(calendars) = choice.calendars {
        let save = "UPDATE google_user SET calendars = ? WHERE user_id = ?";
        app.db.run(sql!(save, json!(calendars).to_string(), actor.id())).await?;
    }
    if let Some(imports) = choice.imports {
        if Account::load(&app, &actor)
            .await?
            .is_some_and(|account| imports.iter().any(|own| own.id == account.calendar_id))
        {
            return bad("The cards of this calendar are already here");
        }
        app.mutate(&actor, async |store| store.import_calendars(&imports).await).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The calendar and the tasks stay in Google.
async fn disconnect(State(app): State<App>, actor: Actor) -> Result<StatusCode> {
    if let Some(account) = Account::load(&app, &actor).await?.filter(|account| !account.refresh_token.is_empty()) {
        let end = "UPDATE google_user SET refresh_token = '', error = NULL WHERE user_id = ?";
        app.db.run(sql!(end, actor.id())).await?;
        // The access ends here in any case, also if Google does not answer.
        let _ = post_form(&app, Service::Revoke, &[("token", &account.refresh_token)]).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `synced` is false if another synchronization runs.
async fn sync_now(State(app): State<App>, actor: Actor) -> Result<Json<Value>> {
    let progress = sync(&app, actor.id()).await?;
    Ok(Json(json!({ "synced": progress != Progress::Nothing })))
}

#[derive(Deserialize)]
struct Range {
    from: civil::Date,
    to: civil::Date,
}

#[derive(Serialize)]
struct Event {
    id: String,
    title: String,
    /// Local date, or local date and time.
    start: String,
    last_day: civil::Date,
    url: String,
}

/// The events of the calendars that the owner chose, without those that are cards.
async fn events(State(app): State<App>, actor: Actor, Query(range): Query<Range>) -> Result<Json<Vec<Event>>> {
    let Some(account) = Account::load(&app, &actor).await?.filter(|account| !account.refresh_token.is_empty()) else {
        return Ok(Json(Vec::new()));
    };
    if account.calendars.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let client = account.client(&app).await?;
    // One more day on each side covers all time zones.
    let from = format!("{}T00:00:00Z", range.from.saturating_sub(1.day()));
    let to = format!("{}T00:00:00Z", range.to.saturating_add(2.days()));
    let query = [
        ("singleEvents", "true"),
        ("orderBy", "startTime"),
        ("maxResults", "1000"),
        ("timeMin", &from),
        ("timeMax", &to),
        ("timeZone", &account.time_zone),
        (
            "fields",
            "items(id,summary,start,end,htmlLink,eventType,recurringEventId,originalStartTime,attendees(self,responseStatus))",
        ),
    ];
    let requests = account.calendars.iter().map(async |calendar| {
        let answer = client.get(Service::Calendar, &["calendars", calendar, "events"], &query).await?;
        // The owner can delete a calendar that the planner showed.
        if answer.is_gone() { Ok(Value::Null) } else { answer.good() }
    });
    let answers = try_join_all(requests).await?;
    let cards: HashSet<_> = app.store(&actor).imported_events().await?.into_iter().collect();
    let mut events = Vec::new();
    for (calendar, answer) in account.calendars.iter().zip(&answers) {
        let items = answer["items"].as_array().into_iter().flatten();
        let others = items.filter(|item| {
            let (event_id, occurrence) = import::key(item);
            !cards.contains(&ImportedEvent { calendar_id: calendar.clone(), event_id, occurrence })
        });
        events.extend(others.filter_map(event));
    }
    events.sort_by(|a, b| a.start.cmp(&b.start));
    Ok(Json(events))
}

/// Invitations that the owner declined, and places of work.
fn is_hidden(item: &Value) -> bool {
    let declined = |person: &Value| person["self"] == true && person["responseStatus"] == "declined";
    item["eventType"] == "workingLocation" || item["attendees"].as_array().is_some_and(|all| all.iter().any(declined))
}

fn event(item: &Value) -> Option<Event> {
    if is_hidden(item) {
        return None;
    }
    let start = moment(&item["start"])?;
    let first_day: civil::Date = start.get(..10)?.parse().ok()?;
    let (_, end) = period(item)?;
    let last_day = match end.len() {
        10 => end.parse().ok()?,
        // The end is the first moment after the event.
        _ => end.parse::<civil::DateTime>().ok()?.checked_sub(1.second()).ok()?.date(),
    };
    Some(Event {
        id: item["id"].as_str()?.to_owned(),
        title: item["summary"].as_str().unwrap_or("Busy").to_owned(),
        start,
        last_day: last_day.max(first_day),
        url: link(item),
    })
}

/// The address of an event.
fn link(item: &Value) -> String {
    item["htmlLink"].as_str().filter(|url| url.starts_with("https://")).unwrap_or_default().to_owned()
}

/// The start and the due date for the card of an event. A whole day has no start, and whole days end with the last one.
fn period(item: &Value) -> Option<(Option<String>, String)> {
    let start = moment(&item["start"])?;
    let end = moment(&item["end"])?;
    if start.len() != 10 {
        // An event cannot end before its start, but the clock can go back during it.
        return Some((Some(start.clone()), end.max(start)));
    }
    let last = end.parse::<civil::Date>().ok()?.yesterday().ok()?.to_string().max(start.clone());
    Some((Some(start).filter(|start| *start != last), last))
}

/// A local date, or a local date with minutes. Google calculates the local time, because the requests have the zone.
fn moment(value: &Value) -> Option<String> {
    let text = |name: &str, length| value[name].as_str()?.get(..length).map(str::to_owned);
    text("date", 10).or_else(|| text("dateTime", 16))
}
