//! What the synchronization with Google knows about cards.

use serde::{Deserialize, Serialize};

use super::{
    cards::{TABLES, VISIBLE},
    dates::Period,
    *,
};
use crate::db::flag;

/// Google Tasks has no time of the day and no periods, so cards with them are events.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Event,
    Task,
}

/// What a card and its event or task have in common.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Item {
    pub title: String,
    pub start: Option<String>,
    pub due: Option<String>,
    #[serde(deserialize_with = "flag")]
    pub done: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Link {
    pub card_id: i64,
    pub kind: Kind,
    pub remote_id: String,
    #[serde(flatten)]
    pub item: Item,
    pub notes: Option<String>,
}

impl Link {
    pub fn save(&self) -> Statement {
        sql!(
            "INSERT OR REPLACE INTO google_link (card_id, kind, remote_id, title, start, due, done, notes)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            self.card_id,
            self.kind,
            self.remote_id,
            self.item.title,
            self.item.start,
            self.item.due,
            self.item.done,
            self.notes
        )
    }

    pub fn forget(&self) -> Statement {
        sql!("DELETE FROM google_link WHERE card_id = ?", self.card_id)
    }
}

/// A card for Google.
#[derive(Deserialize)]
pub struct SharedCard {
    pub id: i64,
    #[serde(flatten)]
    pub item: Item,
    /// Only the start of the description.
    pub description: String,
}

impl Store {
    pub async fn links(&self) -> Result<Vec<Link>> {
        self.db.all(sql!("SELECT * FROM google_link ORDER BY card_id")).await
    }

    /// Cards that Google has or must get. A card that is done does not go to Google for the first time, and a card
    /// that shows an event is already there.
    pub async fn shared_cards(&self) -> Result<Vec<SharedCard>> {
        let query = format!(
            "SELECT c.id, c.title, c.start, c.due, c.done_at IS NOT NULL AS done, substr(c.description, 1, 2000) AS description
             {TABLES} WHERE {VISIBLE} AND c.id NOT IN (SELECT card_id FROM google_import) AND (c.due IS NOT NULL AND c.done_at IS NULL
               OR c.id IN (SELECT card_id FROM google_link)) ORDER BY c.id"
        );
        self.db.all(sql!(query)).await
    }

    /// Adds a card to the Inbox for something new in Google.
    pub async fn import(&self, link: &Link, description: &str) -> Result<()> {
        let Item { title, start, due, .. } = &link.item;
        let fields = NewCardFields {
            description: Some(description.into()),
            start: start.clone(),
            due: due.clone(),
            label_ids: None,
        };
        let new = NewCard { list_id: INBOX, title: title.clone(), top: false, fields };
        let card_id = self.create_card(&new).await?;
        self.write(Link { card_id, ..link.clone() }.save());
        Ok(())
    }

    /// Changes a card after a change in Google. `new` is None if the event or the task is not there anymore.
    /// A field that also changed here keeps its value, and the next step sends it to Google.
    pub async fn pull(&self, link: &Link, new: Option<&Link>) -> Result<()> {
        let card = match self.located_card(link.card_id).await {
            Ok(card) if !card.card.archived => card.card,
            Ok(_) | Err(Error::NotFound) => return Ok(()),
            Err(error) => return Err(error),
        };
        let old = &link.item;
        let mut patch = CardPatch::default();
        match new {
            Some(new) => {
                self.write(new.save());
                let new = &new.item;
                patch.title = (new.title != old.title && card.title == old.title).then(|| new.title.clone());
                // The start and the due date belong together.
                if (&new.start, &new.due) != (&old.start, &old.due)
                    && (&card.start, &card.due) == (&old.start, &old.due)
                {
                    patch.start = Some(new.start.clone().unwrap_or_default());
                    patch.due = Some(new.due.clone().unwrap_or_default());
                }
                patch.done = (new.done != old.done && card.done == old.done).then_some(new.done);
            }
            None => {
                self.write(link.forget());
                if card.done || card.start != old.start || card.due != old.due || card.title != old.title {
                    return Ok(());
                }
                match link.kind {
                    Kind::Event => patch.due = Some(String::new()),
                    Kind::Task => patch.archived = Some(true),
                }
            }
        }
        self.update_card(link.card_id, &patch).await
    }

    /// Calendars whose events become cards. The board can be in the archive.
    pub async fn imported_calendars(&self) -> Result<Vec<ImportedCalendar>> {
        self.db.all(sql!("SELECT id, board_id, label_id FROM google_calendar ORDER BY id")).await
    }

    /// Open cards of calendars that are not here anymore go to the archive. A new label replaces the old one.
    pub async fn import_calendars(&self, calendars: &[ImportedCalendar]) -> Result<()> {
        let kept = json!(calendars.iter().map(|calendar| &calendar.id).collect::<Vec<_>>()).to_string();
        let gone = "calendar_id NOT IN (SELECT value FROM json_each(?))";
        let open = format!(
            "SELECT i.card_id AS id FROM google_import i JOIN card c ON c.id = i.card_id
             WHERE {gone} AND i.occurrence IS NOT NULL AND c.archived_at IS NULL AND c.done_at IS NULL ORDER BY c.id"
        );
        for card in self.db.all::<Id>(sql!(open, kept)).await? {
            self.edit_card(card.id, &CardPatch { archived: Some(true), ..Default::default() }).await?;
        }
        self.write(sql!(format!("DELETE FROM google_import WHERE {gone}"), kept));
        for old in self.imported_calendars().await? {
            if let Some(new) = calendars.iter().find(|new| new.id == old.id && new.label_id != old.label_id) {
                self.replace_label(&old, new.label_id).await?;
            }
        }
        self.write(sql!("DELETE FROM google_calendar"));
        for ImportedCalendar { id, board_id, label_id } in calendars {
            self.board(*board_id).await?;
            let insert = "INSERT INTO google_calendar (id, board_id, label_id) VALUES (?, ?, ?)";
            self.write(sql!(insert, id, board_id, label_id));
        }
        self.write(sql!("UPDATE google_account SET imported_at = 0"));
        Ok(())
    }

    async fn replace_label(&self, calendar: &ImportedCalendar, label: Option<i64>) -> Result<()> {
        let query = "SELECT c.id FROM google_import i JOIN card c ON c.id = i.card_id WHERE i.calendar_id = ?";
        for Id { id } in self.db.all(sql!(query, calendar.id)).await? {
            let card = self.located_card(id).await?.card;
            let mut labels: Vec<i64> = card.labels.iter().map(|label| label.id).collect();
            labels.retain(|&id| Some(id) != calendar.label_id && Some(id) != label);
            labels.extend(label);
            self.edit_card(id, &CardPatch { label_ids: Some(labels), ..Default::default() }).await?;
        }
        Ok(())
    }

    /// The events that cards show or showed. The planner does not show them again.
    pub async fn imported_events(&self) -> Result<Vec<ImportedEvent>> {
        let query = format!(
            "SELECT i.calendar_id, i.event_id, coalesce(i.occurrence, i.done_occurrence) AS occurrence {TABLES}
             JOIN google_import i ON i.card_id = c.id
             WHERE {VISIBLE} AND coalesce(i.occurrence, i.done_occurrence) IS NOT NULL"
        );
        self.db.all(sql!(query)).await
    }

    /// Compares the cards of a calendar with its next events, which are in the order of their time.
    /// Without `apply`, only finds out whether something must change.
    pub async fn import_events(
        &self,
        calendar: &ImportedCalendar,
        events: &[Occurrence],
        clock: &Clock,
        apply: bool,
    ) -> Result<bool> {
        let query = "SELECT i.event_id, i.card_id, i.occurrence, i.done_occurrence, i.url, c.title, c.start, c.due,
              c.done_at IS NOT NULL AS done, c.archived_at IS NOT NULL AS archived
            FROM google_import i LEFT JOIN card c ON c.id = i.card_id WHERE i.calendar_id = ?";
        let known: Vec<Import> = self.db.all(sql!(query, calendar.id)).await?;
        let mut changed = false;
        for old in &known {
            let Some(step) = old.next(events, clock) else { continue };
            changed = true;
            if apply {
                self.take_step(old, step).await?;
            }
        }
        let mut seen: BTreeSet<&str> = known.iter().map(|import| import.event_id.as_str()).collect();
        for event in events {
            if seen.insert(&event.event_id) {
                changed = true;
                if apply {
                    self.add_event(calendar, event).await?;
                }
            }
        }
        Ok(changed)
    }

    async fn add_event(&self, calendar: &ImportedCalendar, event: &Occurrence) -> Result<()> {
        let period = Period { start: event.start.clone(), due: Some(event.due.clone()) };
        let Some(list_id) = self.event_list(calendar.board_id, &period).await? else { return Ok(()) };
        let fields = NewCardFields {
            description: Some(event.description.clone()),
            due: period.due,
            start: period.start,
            label_ids: calendar.label_id.map(|label| vec![label]),
        };
        let card_id = self.create_card(&NewCard { list_id, title: event.title.clone(), top: false, fields }).await?;
        self.write(sql!(
            "INSERT INTO google_import (card_id, calendar_id, event_id, occurrence, repeats, url)
             VALUES (?, ?, ?, ?, ?, ?)",
            card_id,
            calendar.id,
            event.event_id,
            event.occurrence,
            event.repeats,
            event.url
        ));
        Ok(())
    }

    /// The list by the date, or the first list that is not for done cards.
    async fn event_list(&self, board: i64, period: &Period) -> Result<Option<i64>> {
        if let Some(list) = self.dated_list(Some(board), period).await? {
            return Ok(Some(list.id));
        }
        let first = "SELECT id FROM list WHERE board_id = ? AND archived_at IS NULL AND NOT collects_done
            AND mark_cards <> 'done' ORDER BY position, id LIMIT 1";
        Ok(self.db.optional::<Id>(sql!(first, board)).await?.map(|list| list.id))
    }

    async fn take_step(&self, old: &Import, step: Step<'_>) -> Result<()> {
        let id = old.card_id;
        let (patch, event) = match step {
            Step::Show(event) => {
                let patch = CardPatch {
                    title: Some(event.title.clone()),
                    start: Some(event.start.clone().unwrap_or_default()),
                    due: Some(event.due.clone()),
                    done: Some(false),
                    archived: Some(false),
                    ..Default::default()
                };
                (patch, Some(event))
            }
            Step::Finish => (CardPatch { done: Some(true), ..Default::default() }, None),
            Step::Hide => (CardPatch { archived: Some(true), ..Default::default() }, None),
            Step::Forget => (CardPatch::default(), None),
        };
        if !matches!(step, Step::Forget) {
            self.edit_card(id, &patch).await?;
        }
        self.write(sql!(
            "UPDATE google_import SET occurrence = ?, done_occurrence = ?, url = coalesce(?, url) WHERE card_id = ?",
            event.map(|event| &event.occurrence),
            old.done_until(),
            event.map(|event| &event.url),
            id
        ));
        // A card that was done is in the list for done cards.
        if let Some(event) = event
            && old.done == Some(true)
        {
            let place = self.located_card(id).await?;
            let list = self.list(place.card.list_id).await?;
            let period = Period { start: event.start.clone(), due: Some(event.due.clone()) };
            if (list.collects_done || list.mark_cards == Mark::Done)
                && let Some(board) = list.board_id
                && let Some(next) = self.event_list(board, &period).await?
            {
                self.move_by_rule(id, &place.list, false, &self.list(next).await?).await?;
            }
        }
        Ok(())
    }
}

/// A calendar whose events become cards on a board.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportedCalendar {
    pub id: String,
    pub board_id: i64,
    pub label_id: Option<i64>,
}

#[derive(Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct ImportedEvent {
    pub calendar_id: String,
    pub event_id: String,
    pub occurrence: String,
}

/// An event that is not over, for a card.
#[derive(Clone, Debug, Default)]
pub struct Occurrence {
    /// For an event of a series, the ID of the series.
    pub event_id: String,
    /// The first start of an event of a series. Empty for other events.
    pub occurrence: String,
    pub repeats: bool,
    pub title: String,
    pub start: Option<String>,
    pub due: String,
    pub description: String,
    pub url: String,
}

/// What a card knows about its event. Without `done`, somebody deleted the card.
#[derive(Debug, Deserialize)]
struct Import {
    event_id: String,
    card_id: i64,
    occurrence: Option<String>,
    done_occurrence: Option<String>,
    url: String,
    title: Option<String>,
    start: Option<String>,
    due: Option<String>,
    #[serde(deserialize_with = "maybe_flag")]
    done: Option<bool>,
    #[serde(deserialize_with = "flag")]
    archived: bool,
}

fn maybe_flag<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<bool>, D::Error> {
    Ok(Option::<i64>::deserialize(deserializer)?.map(|value| value != 0))
}

enum Step<'a> {
    Show(&'a Occurrence),
    /// The event is over.
    Finish,
    /// The event is not there anymore.
    Hide,
    /// The card is done, and no other event follows now.
    Forget,
}

impl Import {
    /// The last event that is done.
    fn done_until(&self) -> Option<&String> {
        let current = self.occurrence.as_ref().filter(|_| self.done == Some(true));
        current.max(self.done_occurrence.as_ref())
    }

    fn next<'a>(&self, events: &'a [Occurrence], clock: &Clock) -> Option<Step<'a>> {
        let done = self.done?;
        // The owner does not want to see this card.
        if self.archived && !done && self.occurrence.is_some() {
            return None;
        }
        let last = self.done_until();
        let mut own = events.iter().filter(|event| event.event_id == self.event_id);
        if let Some(event) = own.find(|event| last.is_none_or(|last| event.occurrence > *last)) {
            let same = !done
                && self.occurrence.as_ref() == Some(&event.occurrence)
                && self.title.as_ref() == Some(&event.title)
                && self.start == event.start
                && self.due.as_ref() == Some(&event.due)
                && self.url == event.url;
            return (!same).then_some(Step::Show(event));
        }
        self.occurrence.as_ref()?;
        Some(match &self.due {
            _ if done => Step::Forget,
            Some(due) if clock.is_over(due) => Step::Finish,
            _ => Step::Hide,
        })
    }
}
