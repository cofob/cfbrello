//! Events of other calendars become cards. Only Google changes their titles and dates.

use http::Method;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use super::{
    client::{Client, Service},
    is_hidden, link, moment, period,
    sync::short,
};
use crate::{
    app::App,
    db::sql,
    error::{Error, Result},
    store::{Actor, ImportedCalendar, Occurrence, Role, Scope},
};

/// Events that start later than this number of days wait.
const DAYS: i64 = 30;

/// Compares the calendars with their cards every five minutes, or at once if a card of a series is done.
pub async fn run(
    app: &App,
    actor: &Actor,
    client: &Client<'_>,
    zone: &str,
    force: bool,
    requests: &mut u32,
) -> Result<()> {
    let Some(user) = actor.id() else { return Ok(()) };
    let claim = "UPDATE google_user SET imported_at = unixepoch() WHERE user_id = ?1 AND (?2 OR imported_at < unixepoch() - 290
        OR EXISTS (SELECT 1 FROM google_event i JOIN card c ON c.id = i.card_id
          WHERE i.user_id = ?1 AND i.repeats AND i.occurrence IS NOT NULL AND c.done_at IS NOT NULL)) RETURNING user_id";
    if app.db.optional::<Value>(sql!(claim, user, force)).await?.is_none() {
        return Ok(());
    }
    // The boards of these calendars are deleted.
    let gone = "DELETE FROM google_event WHERE user_id = ?1
        AND calendar_id NOT IN (SELECT id FROM google_source WHERE user_id = ?1)";
    app.db.run(sql!(gone, user)).await?;
    let store = app.store(actor);
    let clock = store.clock(Scope::User(user)).await?;
    let mut found = Vec::new();
    for calendar in store.imported_calendars().await? {
        // The person can lose the access to a board of a team.
        match store.board(calendar.board_id).await {
            Ok(board) if !board.archived && board.role >= Role::Editor => {}
            Ok(_) | Err(Error::NotFound) => continue,
            Err(error) => return Err(error),
        }
        let Some(events) = next_events(client, &calendar, zone, clock.now, requests).await? else { continue };
        if store.import_events(&calendar, &events, &clock, false).await? {
            found.push((calendar, events));
        }
    }
    // Each change has a revision, also an empty one.
    if found.is_empty() {
        return Ok(());
    }
    app.mutate(actor, async |store| {
        for (calendar, events) in &found {
            store.import_events(calendar, events, &clock, true).await?;
        }
        Ok(())
    })
    .await
}

/// Events that are not over, in the order of their time. None if the calendar is not there, or if there are no requests
/// left: then nothing is known about its events.
async fn next_events(
    client: &Client<'_>,
    calendar: &ImportedCalendar,
    zone: &str,
    now: Timestamp,
    requests: &mut u32,
) -> Result<Option<Vec<Occurrence>>> {
    let from = now.to_string();
    let to = now.checked_add(SignedDuration::from_hours(24 * DAYS))?.to_string();
    let mut events = Vec::new();
    let mut page = None::<String>;
    loop {
        if *requests == 0 {
            return Ok(None);
        }
        *requests -= 1;
        let mut query = vec![
            ("singleEvents", "true"),
            ("orderBy", "startTime"),
            ("maxResults", "1000"),
            ("timeMin", &from),
            ("timeMax", &to),
            ("timeZone", zone),
        ];
        query.extend(page.as_deref().map(|token| ("pageToken", token)));
        let path = ["calendars", &calendar.id, "events"];
        let answer = client.send(Method::GET, Service::Calendar, &path, &query, None).await?;
        if answer.is_gone() {
            return Ok(None);
        }
        let body = answer.good()?;
        events.extend(body["items"].as_array().into_iter().flatten().filter_map(occurrence));
        page = body["nextPageToken"].as_str().map(str::to_owned);
        if page.is_none() {
            return Ok(Some(events));
        }
    }
}

/// The ID of an event or of its series, and its place in the series, which stays when the event moves.
pub fn key(item: &Value) -> (String, String) {
    let id = |name: &str| item[name].as_str().map(str::to_owned);
    match id("recurringEventId") {
        Some(series) => (series, moment(&item["originalStartTime"]).unwrap_or_default()),
        None => (id("id").unwrap_or_default(), String::new()),
    }
}

fn occurrence(item: &Value) -> Option<Occurrence> {
    if is_hidden(item) || item["eventType"] == "birthday" || item["status"] == "cancelled" {
        return None;
    }
    let (event_id, occurrence) = key(item);
    let (start, due) = period(item)?;
    let texts = ["location", "description"].map(|name| item[name].as_str().unwrap_or_default().trim());
    let title = short(item["summary"].as_str().unwrap_or_default());
    Some(Occurrence {
        event_id,
        occurrence,
        repeats: item["recurringEventId"].is_string(),
        title: if title.is_empty() { "Busy".into() } else { title },
        start,
        due,
        description: texts.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n\n"),
        url: link(item),
    })
}
