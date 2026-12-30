//! What the synchronization with Google knows about cards.

use serde::{Deserialize, Serialize};

use super::{
    cards::{TABLES, VISIBLE},
    *,
};
use crate::db::flag;

/// Google Tasks has no time of the day, so cards with a time are events.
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
    pub minutes: i64,
    pub notes: Option<String>,
}

impl Link {
    pub fn save(&self) -> Statement {
        sql!(
            "INSERT OR REPLACE INTO google_link (card_id, kind, remote_id, title, due, done, minutes, notes)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            self.card_id,
            self.kind,
            self.remote_id,
            self.item.title,
            self.item.due,
            self.item.done,
            self.minutes,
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

    /// Cards that Google has or must get. A card that is done does not go to Google for the first time.
    pub async fn shared_cards(&self) -> Result<Vec<SharedCard>> {
        let query = format!(
            "SELECT c.id, c.title, c.due, c.done_at IS NOT NULL AS done, substr(c.description, 1, 2000) AS description
             {TABLES} WHERE {VISIBLE} AND (c.due IS NOT NULL AND c.done_at IS NULL
               OR c.id IN (SELECT card_id FROM google_link)) ORDER BY c.id"
        );
        self.db.all(sql!(query)).await
    }

    /// Adds a card to the Inbox for something new in Google.
    pub async fn import(&self, link: &Link, description: &str) -> Result<()> {
        let Item { title, due, .. } = &link.item;
        let fields = NewCardFields { description: Some(description.into()), due: due.clone(), label_ids: None };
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
                patch.due = (new.due != old.due && card.due == old.due).then(|| new.due.clone().unwrap_or_default());
                patch.done = (new.done != old.done && card.done == old.done).then_some(new.done);
            }
            None => {
                self.write(link.forget());
                if card.done || card.due != old.due || card.title != old.title {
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
}
