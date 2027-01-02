//! Compares cards with Google. First the changes from Google come into the cards, then the cards go to Google.

use std::collections::HashMap;

use http::Method;
use jiff::{Timestamp, ToSpan, civil};
use serde_json::{Value, json};

use super::{
    Account,
    client::{Answer, Client, Service},
    create_calendar, import, period,
};
use crate::{
    app::App,
    db::sql,
    error::{Error, Result, bad},
    secret,
    store::{Actor, Item, Kind, Link, SharedCard},
};

/// The name for changes that come from Google.
const GOOGLE: &str = "google";
/// A Worker can send only 50 requests at a time on the Free plan, so the rest waits for the next time.
const WRITES: u32 = 40;
/// Length in minutes of an event whose card has no start.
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

/// Synchronizes the accounts after a change, and every five minutes. With `only`, the account of one person at once.
pub async fn sync(app: &App, only: Option<i64>) -> Result<Progress> {
    let mut progress = Progress::Nothing;
    if app.config.google.is_none() || app.db.is_read_only() {
        return Ok(progress);
    }
    let mut writes = WRITES;
    let mut force = only.is_some();
    // A change that comes during a synchronization starts it again.
    while progress != Progress::More
        && let Some(account) = claim(app, only, force).await?
    {
        let user = account.user_id;
        let result = run(app, account, std::mem::take(&mut force), &mut writes).await;
        let error = match &result {
            Ok(()) => None,
            Err(error) => {
                crate::platform::log_error(format_args!("synchronization with Google: {error:?}"));
                Some(error.to_string())
            }
        };
        let end = "UPDATE google_user SET locked_until = 0, synced_at = unixepoch(), error = ? WHERE user_id = ?";
        app.db.run(sql!(end, error, user)).await?;
        if result.is_err() {
            // The problem of one person must not come again at once, and the others must not wait for it.
            app.db.run(sql!("UPDATE google_user SET revision = (SELECT coalesce(max(revision), 0) FROM change) WHERE user_id = ?", user)).await?;
        }
        progress = if writes == 0 { Progress::More } else { Progress::Done };
    }
    Ok(progress)
}

/// Only one synchronization of an account can run. After two minutes, it is dead. The account that waits for the longest
/// time comes first.
async fn claim(app: &App, only: Option<i64>, force: bool) -> Result<Option<Account>> {
    // Changes that concern the person: in the Inbox, on own boards, and of cards that Google has or must get.
    let changed = "EXISTS (SELECT 1 FROM change c WHERE c.revision > g.revision AND (
        EXISTS (SELECT 1 FROM json_each(c.data, '$.users') WHERE value = g.user_id)
        OR EXISTS (SELECT 1 FROM json_each(c.data, '$.boards') JOIN board ON board.id = value
          WHERE board.owner_id = g.user_id)
        OR EXISTS (SELECT 1 FROM json_each(c.data, '$.cards') WHERE
          value IN (SELECT card_id FROM google_card WHERE user_id = g.user_id)
          OR value IN (SELECT card_id FROM google_event WHERE user_id = g.user_id)
          OR value IN (SELECT card_id FROM card_assignee WHERE user_id = g.user_id))))";
    let query = format!(
        "UPDATE google_user SET locked_until = unixepoch() + 120 WHERE user_id = (
           SELECT g.user_id FROM google_user g JOIN user u ON u.id = g.user_id
           WHERE u.disabled_at IS NULL AND (?1 IS NULL OR g.user_id = ?1)
             AND g.refresh_token <> '' AND g.locked_until < unixepoch()
             AND (?2 OR g.synced_at < unixepoch() - 290 OR {changed})
           ORDER BY g.synced_at LIMIT 1) RETURNING *"
    );
    app.db.optional(sql!(query, only, force)).await
}

async fn run(app: &App, mut account: Account, force: bool, writes: &mut u32) -> Result<()> {
    let client = account.client(app).await?;
    let actor = Actor::part(GOOGLE, account.user_id);
    let mut sync = Sync { app, client: &client, actor: actor.clone(), account: &mut account, writes };
    sync.pull().await?;
    // A problem with another calendar does not stop the cards.
    let imported = import::run(app, &actor, &client, &sync.account.time_zone, force, sync.writes).await;
    let revision = app.revision().await?;
    if sync.push().await? {
        app.db
            .run(sql!("UPDATE google_user SET revision = ? WHERE user_id = ?", revision, sync.account.user_id))
            .await?;
    }
    imported
}

/// An event or a task as Google sends it.
struct Remote {
    kind: Kind,
    id: String,
    item: Item,
    notes: String,
    deleted: bool,
    /// A part of something larger: a subtask, or an event that repeats.
    is_part: bool,
}

impl Remote {
    fn event(value: &Value) -> Option<Self> {
        let title = text(value, "summary");
        let (start, due) = period(value).unzip();
        Some(Self {
            kind: Kind::Event,
            id: value["id"].as_str()?.to_owned(),
            item: Item {
                title: short(title.strip_prefix(DONE).unwrap_or(title)),
                start: start.flatten(),
                due,
                done: title.starts_with(DONE),
            },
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
                start: None,
                due: value["due"].as_str().and_then(|due| due.get(..10)).map(str::to_owned),
                done: value["status"] == "completed",
            },
            notes: text(value, "notes").to_owned(),
            deleted: value["deleted"] == true,
            is_part: !value["parent"].is_null(),
        })
    }

    fn link(&self, card_id: i64, notes: Option<String>) -> Link {
        let Self { kind, id, item, .. } = self;
        Link { card_id, kind: *kind, remote_id: id.clone(), item: item.clone(), notes }
    }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// The start of the event of a card that has only a deadline.
fn usual_start(due: &str) -> Result<String> {
    let start = due.parse::<civil::DateTime>()?.checked_sub(MINUTES.minutes())?;
    Ok(start.strftime("%Y-%m-%dT%H:%M").to_string())
}

/// The title as a card can have it.
pub(super) fn short(title: &str) -> String {
    title.trim().chars().take(500).collect::<String>().trim_end().to_owned()
}

struct Sync<'a> {
    app: &'a App,
    client: &'a Client<'a>,
    /// Google, for the person with the account.
    actor: Actor,
    account: &'a mut Account,
    writes: &'a mut u32,
}

impl Sync<'_> {
    async fn pull(&mut self) -> Result<()> {
        // What was in Google before the first synchronization stays only there.
        let first = self.account.tasks_since.is_none();
        let (events, token) = self.changed_events().await?;
        let (tasks, since) = self.changed_tasks().await?;
        let links = self.app.store(&self.actor).links().await?;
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
                    && self.app.store(&self.actor).located_card(card).await.is_ok_and(|card| !card.card.archived)
                {
                    self.app.db.run(remote.link(card, Some(String::new())).save(self.account.user_id)).await?;
                }
            } else if !first && !is_our_event(remote) && !remote.item.done && !remote.item.title.is_empty() {
                let link = remote.link(0, None);
                self.app.mutate(&self.actor, async |store| store.import(&link, &remote.notes).await).await?;
            }
        }
        let save = "UPDATE google_user SET events_token = ?, tasks_since = ? WHERE user_id = ?";
        self.app.db.run(sql!(save, token, since, self.account.user_id)).await
    }

    async fn apply(&self, link: &Link, remote: &Remote) -> Result<()> {
        if remote.is_part || (!remote.deleted && remote.item.title.is_empty()) {
            return Ok(());
        }
        let mut new = remote.link(link.card_id, link.notes.clone());
        // With its usual length, the event still shows only the deadline.
        if link.item.start.is_none()
            && let Item { start: Some(start), due: Some(due), .. } = &new.item
            && due.contains('T')
            && *start == usual_start(due)?
        {
            new.item.start = None;
        }
        if !remote.deleted && new.item == link.item {
            return Ok(());
        }
        let new = (!remote.deleted).then_some(&new);
        self.app.mutate(&self.actor, async |store| store.pull(link, new).await).await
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
        let user = self.account.user_id;
        let save = sql!("UPDATE google_user SET calendar_id = ? WHERE user_id = ?", self.account.calendar_id, user);
        let forget = sql!("DELETE FROM google_card WHERE kind = 'event' AND user_id = ?", user);
        self.app.db.batch(vec![save, forget]).await.map(drop)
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
        let store = self.app.store(&self.actor);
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
            self.app.db.run(link.forget(self.account.user_id)).await?;
        }
        problem.map_or(Ok(true), bad)
    }

    async fn push_card(&mut self, card: &SharedCard, link: Option<Link>) -> Result<bool, Refused> {
        let kind = match (&card.item.due, &link) {
            (Some(due), _) if due.contains('T') || card.item.start.is_some() => Some(Kind::Event),
            (Some(_), _) | (None, Some(Link { kind: Kind::Task, .. })) => Some(Kind::Task),
            (None, _) => None,
        };
        let text = format!("{}\n\n{}", card.description, self.card_url(card.id)).trim_start().to_owned();
        let hash = secret::hash(&text);
        if let Some(link) = link {
            if Some(link.kind) == kind {
                let notes = link.notes.as_ref().map(|_| hash.clone());
                if link.item == card.item && link.notes == notes {
                    return Ok(true);
                }
                let text = notes.is_some().then_some(text.as_str());
                let body = self.body(link.kind, &card.item, text)?;
                let Some(answer) = self.write(Method::PATCH, link.kind, Some(&link.remote_id), Some(&body)).await?
                else {
                    return Ok(false);
                };
                if !answer.is_gone() {
                    answer.good().map_err(refused)?;
                    self.app.db.run(Link { item: card.item.clone(), notes, ..link }.save(self.account.user_id)).await?;
                    return Ok(true);
                }
            } else if !self.remove(&link).await? {
                return Ok(false);
            }
            self.app.db.run(link.forget(self.account.user_id)).await?;
        }
        let Some(kind) = kind else { return Ok(true) };
        let mut body = self.body(kind, &card.item, Some(&text))?;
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
        let link = Link { card_id: card.id, kind, remote_id, item: card.item.clone(), notes: Some(hash) };
        self.app.db.run(link.save(self.account.user_id)).await?;
        Ok(true)
    }

    fn body(&self, kind: Kind, item: &Item, notes: Option<&str>) -> Result<Value> {
        let Item { title, start, due, done } = item;
        let (mut body, name) = match kind {
            Kind::Event => {
                let due = due.as_deref().unwrap_or_default();
                // An event that changes between a time and whole days must lose the other one.
                let (start, end) = if due.contains('T') {
                    let time = |time: &str| json!({ "date": null, "dateTime": format!("{time}:00"), "timeZone": self.account.time_zone });
                    (time(&start.clone().map_or_else(|| usual_start(due), Ok)?), time(due))
                } else {
                    let day = |day: &str| json!({ "date": day, "dateTime": null, "timeZone": null });
                    // The end is the first day after the event.
                    let end = due.parse::<civil::Date>()?.tomorrow()?.to_string();
                    (day(start.as_deref().unwrap_or(due)), day(&end))
                };
                let title = if *done { format!("{DONE}{title}") } else { title.clone() };
                (json!({ "summary": title, "start": start, "end": end }), "description")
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
        let item = |title: &str, start: Option<&str>, due: &str, done| Item {
            title: title.into(),
            start: start.map(str::to_owned),
            due: Some(due.into()),
            done,
        };
        assert_eq!(timed.item, item("Call", Some("2027-03-01T10:00"), "2027-03-01T11:15", true));
        let day = event(json!({ "date": "2027-03-01" }), json!({ "date": "2027-03-02" }));
        assert_eq!(day.item, item("Call", None, "2027-03-01", true));
        let days = event(json!({ "date": "2027-03-01" }), json!({ "date": "2027-03-04" }));
        assert_eq!(days.item, item("Call", Some("2027-03-01"), "2027-03-03", true));
        assert_eq!(usual_start("2027-03-01T00:10").unwrap(), "2027-02-28T23:40");
        let task = json!({ "id": "a", "title": " Buy ", "due": "2027-03-01T00:00:00.000Z", "status": "needsAction" });
        assert_eq!(Remote::task(&task).unwrap().item, item("Buy", None, "2027-03-01", false));
    }
}
