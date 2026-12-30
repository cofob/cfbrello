//! Compares cards with Google. First the changes from Google come into the cards, then the cards go to Google.

use std::collections::HashMap;

use http::Method;
use jiff::{Timestamp, ToSpan, civil};
use serde_json::{Value, json};

use super::{
    Account,
    client::{Answer, Client, Service},
    create_calendar, moment,
};
use crate::{
    app::App,
    db::sql,
    error::{Error, Result, bad},
    secret,
    store::{Item, Kind, Link, SharedCard},
};

/// The actor of changes that come from Google.
const ACTOR: &str = "google";
/// A Worker can send only 50 requests at a time on the Free plan, so the rest waits for the next time.
const WRITES: u32 = 40;
/// Length of a new event in minutes.
const MINUTES: i64 = 30;
const DONE: &str = "✓ ";
const LIST: &str = "@default";
const DAY: &str = "T00:00:00.000Z";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// There was nothing to do, or another synchronization runs.
    Nothing,
    Done,
    /// Some cards wait for the next time.
    More,
}

/// Synchronizes after a change, and every five minutes. With `force`, at once.
pub async fn sync(app: &App, mut force: bool) -> Result<Progress> {
    let mut progress = Progress::Nothing;
    if app.config.google.is_none() {
        return Ok(progress);
    }
    let mut writes = WRITES;
    // A change that comes during a synchronization starts it again.
    while progress != Progress::More
        && let Some(account) = claim(app, force).await?
    {
        force = false;
        let result = run(app, account, &mut writes).await;
        let error = match &result {
            Ok(()) => None,
            Err(error) => {
                crate::platform::log_error(format_args!("synchronization with Google: {error:?}"));
                Some(error.to_string())
            }
        };
        let end = "UPDATE google_account SET locked_until = 0, synced_at = unixepoch(), error = ?";
        app.db.run(sql!(end, error)).await?;
        if result.is_err() {
            return Ok(Progress::Done);
        }
        progress = if writes == 0 { Progress::More } else { Progress::Done };
    }
    Ok(progress)
}

/// Only one synchronization can run. After two minutes, it is dead.
async fn claim(app: &App, force: bool) -> Result<Option<Account>> {
    let query = "UPDATE google_account SET locked_until = unixepoch() + 120
        WHERE refresh_token <> '' AND locked_until < unixepoch() AND (? OR synced_at < unixepoch() - 290
          OR revision < (SELECT max(revision) FROM change)) RETURNING *";
    app.db.optional(sql!(query, force)).await
}

async fn run(app: &App, mut account: Account, writes: &mut u32) -> Result<()> {
    let client = account.client(app).await?;
    let mut sync = Sync { app, client: &client, account: &mut account, writes };
    sync.pull().await?;
    let revision = app.revision().await?;
    if sync.push().await? {
        app.db.run(sql!("UPDATE google_account SET revision = ?", revision)).await?;
    }
    Ok(())
}

/// An event or a task as Google sends it.
struct Remote {
    kind: Kind,
    id: String,
    item: Item,
    minutes: i64,
    notes: String,
    deleted: bool,
    /// A part of something larger: a subtask, or an event that repeats.
    is_part: bool,
}

impl Remote {
    fn event(value: &Value) -> Option<Self> {
        let title = text(value, "summary");
        let due = moment(&value["start"]);
        let time = |name: &str| moment(&value[name])?.parse::<civil::DateTime>().ok();
        let minutes = match (time("start"), time("end")) {
            (Some(start), Some(end)) if value["start"]["dateTime"].is_string() => {
                start.duration_until(end).as_mins().clamp(0, 7 * 24 * 60)
            }
            _ => MINUTES,
        };
        Some(Self {
            kind: Kind::Event,
            id: value["id"].as_str()?.to_owned(),
            item: Item { title: short(title.strip_prefix(DONE).unwrap_or(title)), due, done: title.starts_with(DONE) },
            minutes,
            notes: text(value, "description").to_owned(),
            deleted: value["status"] == "cancelled",
            is_part: !value["recurrence"].is_null() || !value["recurringEventId"].is_null(),
        })
    }

    fn task(value: &Value) -> Option<Self> {
        Some(Self {
            kind: Kind::Task,
            id: value["id"].as_str()?.to_owned(),
            item: Item {
                title: short(text(value, "title")),
                due: value["due"].as_str().and_then(|due| due.get(..10)).map(str::to_owned),
                done: value["status"] == "completed",
            },
            minutes: MINUTES,
            notes: text(value, "notes").to_owned(),
            deleted: value["deleted"] == true,
            is_part: !value["parent"].is_null(),
        })
    }

    fn link(&self, card_id: i64, notes: Option<String>) -> Link {
        let Self { kind, id, item, minutes, .. } = self;
        Link { card_id, kind: *kind, remote_id: id.clone(), item: item.clone(), minutes: *minutes, notes }
    }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// The title as a card can have it.
fn short(title: &str) -> String {
    title.trim().chars().take(500).collect::<String>().trim_end().to_owned()
}

struct Sync<'a> {
    app: &'a App,
    client: &'a Client<'a>,
    account: &'a mut Account,
    writes: &'a mut u32,
}

impl Sync<'_> {
    async fn pull(&mut self) -> Result<()> {
        // What was in Google before the first synchronization stays only there.
        let first = self.account.tasks_since.is_none();
        let (events, token) = self.changed_events().await?;
        let (tasks, since) = self.changed_tasks().await?;
        let links = self.app.store().links().await?;
        let by_card: HashMap<_, _> = links.iter().map(|link| (link.card_id, link)).collect();
        let by_remote: HashMap<_, _> = links.iter().map(|link| (link.remote_id.as_str(), link)).collect();
        for remote in events.iter().chain(&tasks) {
            if let Some(link) = by_remote.get(remote.id.as_str()) {
                self.apply(link, remote).await?;
            } else if remote.deleted || remote.is_part {
            } else if let Some(card) = self.card_of(remote) {
                // The last synchronization created the task and then stopped.
                if remote.kind == Kind::Task
                    && !by_card.contains_key(&card)
                    && self.app.store().located_card(card).await.is_ok_and(|card| !card.card.archived)
                {
                    self.app.db.run(remote.link(card, Some(String::new())).save()).await?;
                }
            } else if !first && !is_our_event(remote) && !remote.item.done && !remote.item.title.is_empty() {
                let link = remote.link(0, None);
                self.app.mutate(ACTOR, async |store| store.import(&link, &remote.notes).await).await?;
            }
        }
        let save = "UPDATE google_account SET events_token = ?, tasks_since = ?";
        self.app.db.run(sql!(save, token, since)).await
    }

    async fn apply(&self, link: &Link, remote: &Remote) -> Result<()> {
        if remote.is_part || (!remote.deleted && remote.item.title.is_empty()) {
            return Ok(());
        }
        let new = remote.link(link.card_id, link.notes.clone());
        if !remote.deleted && new.item == link.item {
            return if new.minutes == link.minutes { Ok(()) } else { self.app.db.run(new.save()).await };
        }
        let new = (!remote.deleted).then_some(&new);
        self.app.mutate(ACTOR, async |store| store.pull(link, new).await).await
    }

    /// The card of a task that we created. Its text ends with the address of the card.
    fn card_of(&self, remote: &Remote) -> Option<i64> {
        remote.notes.rsplit_once(&self.card_url(""))?.1.trim().parse().ok()
    }

    fn card_url(&self, card: impl std::fmt::Display) -> String {
        format!("{}/?card={card}", self.account.origin)
    }

    /// Returns events and the token for the next time.
    async fn changed_events(&mut self) -> Result<(Vec<Remote>, Option<String>)> {
        let mut events = Vec::new();
        let mut page = None::<String>;
        loop {
            let mut query = vec![("maxResults", "250"), ("timeZone", &self.account.time_zone)];
            query.extend(self.account.events_token.as_deref().map(|token| ("syncToken", token)));
            query.extend(page.as_deref().map(|token| ("pageToken", token)));
            let path = ["calendars", &self.account.calendar_id, "events"];
            let answer = self.client.get(Service::Calendar, &path, &query).await?;
            match answer.status {
                // The token is too old, so all events come again.
                410 if self.account.events_token.is_some() => {
                    self.account.events_token = None;
                    (events, page) = (Vec::new(), None);
                    continue;
                }
                404 => {
                    self.replace_calendar().await?;
                    return Ok((Vec::new(), None));
                }
                _ => {}
            }
            let body = answer.good()?;
            events.extend(body["items"].as_array().into_iter().flatten().filter_map(Remote::event));
            page = body["nextPageToken"].as_str().map(str::to_owned);
            if page.is_none() {
                return Ok((events, body["nextSyncToken"].as_str().map(str::to_owned)));
            }
        }
    }

    /// The owner deleted the calendar, so the cards get a new one.
    async fn replace_calendar(&mut self) -> Result<()> {
        self.account.calendar_id = create_calendar(self.client, &self.account.origin, &self.account.time_zone).await?;
        let save = sql!("UPDATE google_account SET calendar_id = ?", self.account.calendar_id);
        self.app.db.batch(vec![save, sql!("DELETE FROM google_link WHERE kind = 'event'")]).await.map(drop)
    }

    /// Returns tasks and the time for the next look.
    async fn changed_tasks(&self) -> Result<(Vec<Remote>, String)> {
        let mut since = match &self.account.tasks_since {
            Some(since) => since.parse()?,
            None => Timestamp::UNIX_EPOCH,
        };
        let start = since.to_string();
        let mut tasks = Vec::new();
        let mut page = None::<String>;
        loop {
            let mut query = vec![("maxResults", "100"), ("updatedMin", &start)];
            query.extend(["showCompleted", "showHidden", "showDeleted"].map(|name| (name, "true")));
            query.extend(page.as_deref().map(|token| ("pageToken", token)));
            let body = self.client.get(Service::Tasks, &["lists", LIST, "tasks"], &query).await?.good()?;
            for value in body["items"].as_array().into_iter().flatten() {
                tasks.extend(Remote::task(value));
                if let Ok(updated) = text(value, "updated").parse::<Timestamp>() {
                    // The limit belongs to the range, and the same task must not come again.
                    since = since.max(updated.checked_add(1.millisecond())?);
                }
            }
            page = body["nextPageToken"].as_str().map(str::to_owned);
            if page.is_none() {
                return Ok((tasks, since.to_string()));
            }
        }
    }

    /// Returns false if some cards must wait for the next time.
    async fn push(&mut self) -> Result<bool> {
        let store = self.app.store();
        let mut links: HashMap<_, _> = store.links().await?.into_iter().map(|link| (link.card_id, link)).collect();
        // One card that Google refuses does not stop the others.
        let mut problem = None;
        for card in store.shared_cards().await? {
            let link = links.remove(&card.id);
            match self.push_card(&card, link).await {
                Ok(true) => {}
                Ok(false) => return Ok(false),
                Err(Refused(Error::BadRequest(message), true)) => problem = Some(message),
                Err(Refused(error, _)) => return Err(error),
            }
        }
        // These cards are in the archive or deleted. What is done stays in Google as history.
        for link in links.into_values() {
            if !link.item.done && !self.remove(&link).await? {
                return Ok(false);
            }
            self.app.db.run(link.forget()).await?;
        }
        problem.map_or(Ok(true), bad)
    }

    async fn push_card(&mut self, card: &SharedCard, link: Option<Link>) -> Result<bool, Refused> {
        let kind = match (&card.item.due, &link) {
            (Some(due), _) if due.contains('T') => Some(Kind::Event),
            (Some(_), _) | (None, Some(Link { kind: Kind::Task, .. })) => Some(Kind::Task),
            (None, _) => None,
        };
        let text = format!("{}\n\n{}", card.description, self.card_url(card.id)).trim_start().to_owned();
        let hash = secret::hash(&text);
        let mut minutes = MINUTES;
        if let Some(link) = link {
            minutes = link.minutes;
            if Some(link.kind) == kind {
                let notes = link.notes.as_ref().map(|_| hash.clone());
                if link.item == card.item && link.notes == notes {
                    return Ok(true);
                }
                let text = notes.is_some().then_some(text.as_str());
                let body = self.body(link.kind, &card.item, minutes, text)?;
                let Some(answer) = self.write(Method::PATCH, link.kind, Some(&link.remote_id), Some(&body)).await?
                else {
                    return Ok(false);
                };
                if !answer.is_gone() {
                    answer.good().map_err(refused)?;
                    self.app.db.run(Link { item: card.item.clone(), notes, ..link }.save()).await?;
                    return Ok(true);
                }
            } else if !self.remove(&link).await? {
                return Ok(false);
            }
            self.app.db.run(link.forget()).await?;
        }
        let Some(kind) = kind else { return Ok(true) };
        let mut body = self.body(kind, &card.item, minutes, Some(&text))?;
        if kind == Kind::Event {
            body["id"] = event_id(&self.account.origin, card.id).into();
            body["status"] = "confirmed".into();
        }
        let Some(mut answer) = self.write(Method::POST, kind, None, Some(&body)).await? else { return Ok(false) };
        if answer.status == 409 {
            // The event was there before, and perhaps somebody deleted it.
            let id = event_id(&self.account.origin, card.id);
            let Some(again) = self.write(Method::PATCH, kind, Some(&id), Some(&body)).await? else { return Ok(false) };
            answer = again;
        }
        let created = answer.good().map_err(refused)?;
        let remote_id = text_of_id(&created)?;
        let link = Link { card_id: card.id, kind, remote_id, item: card.item.clone(), minutes, notes: Some(hash) };
        self.app.db.run(link.save()).await?;
        Ok(true)
    }

    fn body(&self, kind: Kind, item: &Item, minutes: i64, notes: Option<&str>) -> Result<Value> {
        let Item { title, due, done } = item;
        let (mut body, name) = match kind {
            Kind::Event => {
                let start: civil::DateTime = due.as_deref().unwrap_or_default().parse()?;
                let time = |time: civil::DateTime| {
                    let time = time.strftime("%Y-%m-%dT%H:%M:%S").to_string();
                    // An event that had only a date must lose it.
                    json!({ "date": null, "dateTime": time, "timeZone": self.account.time_zone })
                };
                let title = if *done { format!("{DONE}{title}") } else { title.clone() };
                let end = start.checked_add(minutes.minutes())?;
                (json!({ "summary": title, "start": time(start), "end": time(end) }), "description")
            }
            Kind::Task => {
                let status = if *done { "completed" } else { "needsAction" };
                let due = due.as_ref().map(|due| format!("{due}{DAY}"));
                (json!({ "title": title, "due": due, "status": status }), "notes")
            }
        };
        if let Some(notes) = notes {
            body[name] = notes.into();
        }
        Ok(body)
    }

    /// Deletes an event or a task. Returns false if it must wait for the next time.
    async fn remove(&mut self, link: &Link) -> Result<bool> {
        match self.write(Method::DELETE, link.kind, Some(&link.remote_id), None).await? {
            Some(answer) if answer.is_gone() => Ok(true),
            Some(answer) => answer.good().map(|_| true),
            None => Ok(false),
        }
    }

    /// Returns None if this synchronization sent enough requests.
    async fn write(
        &mut self,
        method: Method,
        kind: Kind,
        id: Option<&str>,
        body: Option<&Value>,
    ) -> Result<Option<Answer>> {
        if *self.writes == 0 {
            return Ok(None);
        }
        *self.writes -= 1;
        let (service, mut path) = match kind {
            Kind::Event => (Service::Calendar, vec!["calendars", &self.account.calendar_id, "events"]),
            Kind::Task => (Service::Tasks, vec!["lists", LIST, "tasks"]),
        };
        path.extend(id);
        self.client.send(method, service, &path, &[], body).await.map(Some)
    }
}

/// An error, and whether only this card has it.
struct Refused(Error, bool);

impl From<Error> for Refused {
    fn from(error: Error) -> Self {
        Self(error, false)
    }
}

fn refused(error: Error) -> Refused {
    Refused(error, true)
}

fn text_of_id(value: &Value) -> Result<String> {
    match value["id"].as_str() {
        Some(id) => Ok(id.to_owned()),
        None => bad("Google sent no ID"),
    }
}

/// The same card always gets the same ID, so a second attempt cannot make a second event.
/// Google accepts digits and the letters from a to v.
fn event_id(origin: &str, card: i64) -> String {
    format!("cfb{}", &secret::hash(&format!("{origin}/{card}"))[..29])
}

fn is_our_event(remote: &Remote) -> bool {
    remote.kind == Kind::Event && remote.id.len() == 32 && remote.id.starts_with("cfb")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_and_tasks_become_items() {
        let event = |start: Value, end: Value| {
            Remote::event(&json!({ "id": "a", "summary": "✓ Call", "start": start, "end": end })).unwrap()
        };
        let time = |time: &str| json!({ "dateTime": format!("2027-03-01T{time}:00+03:00") });
        let timed = event(time("10:00"), time("11:15"));
        assert_eq!(timed.item, Item { title: "Call".into(), due: Some("2027-03-01T10:00".into()), done: true });
        assert_eq!(timed.minutes, 75);
        let day = event(json!({ "date": "2027-03-01" }), json!({ "date": "2027-03-02" }));
        assert_eq!((day.item.due.as_deref(), day.minutes), (Some("2027-03-01"), MINUTES));
        let task = json!({ "id": "a", "title": " Buy ", "due": "2027-03-01T00:00:00.000Z", "status": "needsAction" });
        let expected = Item { title: "Buy".into(), due: Some("2027-03-01".into()), done: false };
        assert_eq!(Remote::task(&task).unwrap().item, expected);
    }
}
