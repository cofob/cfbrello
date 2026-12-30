//! What an app without a connection needs: everything, or only the cards that changed.

use super::{cards::*, *};

#[derive(Debug, Serialize)]
pub struct Snapshot {
    /// The next request continues after it.
    pub revision: i64,
    /// `cards` has all cards, and not only the changed ones.
    pub full: bool,
    pub boards: Vec<Board>,
    /// The Inbox and the lists of all boards, in their order.
    pub lists: Vec<ListWithOrder>,
    pub labels: Vec<Label>,
    /// A card that is in no list anymore is archived or deleted.
    pub cards: Vec<SavedCard>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ListWithOrder {
    #[serde(flatten)]
    pub list: List,
    #[serde(deserialize_with = "json_text")]
    pub card_ids: Vec<i64>,
}

/// A card with everything but its history.
#[derive(Debug, Serialize, Deserialize)]
pub struct SavedCard {
    #[serde(flatten)]
    pub card: Card,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub checklists: Vec<Checklist>,
    #[serde(default)]
    pub files: Vec<Attachment>,
    #[serde(default)]
    pub discussion: Vec<Comment>,
}

/// A row of a card.
#[derive(Deserialize)]
struct Part<T> {
    card_id: i64,
    #[serde(flatten)]
    part: T,
}

#[derive(Deserialize)]
struct Known {
    first: i64,
    last: i64,
}

impl Known {
    /// Whether all changes after a revision are still there.
    fn has_all_after(&self, revision: i64) -> bool {
        (self.first - 1..=self.last).contains(&revision)
    }
}

const KNOWN: &str = "SELECT coalesce(min(revision), 1) AS first, coalesce(max(revision), 0) AS last FROM change";

impl Store {
    /// The state after a revision, or the full state if the changes since then are not known anymore.
    pub async fn snapshot(&self, after: Option<i64>) -> Result<Snapshot> {
        if let Some(after) = after {
            let (known, snapshot) = self.read_snapshot(Some(after)).await?;
            if known.has_all_after(after) {
                return Ok(snapshot);
            }
        }
        Ok(self.read_snapshot(None).await?.1)
    }

    /// All reads are one transaction, so they show the same moment.
    async fn read_snapshot(&self, after: Option<i64>) -> Result<(Known, Snapshot)> {
        let wanted = format!(
            "{VISIBLE} AND (?1 IS NULL OR c.id IN
             (SELECT value FROM change, json_each(change.data, '$.cards') WHERE revision > ?1))"
        );
        let part = |columns: &str, table: &str, order: &str| {
            sql!(
                format!("SELECT {columns} FROM {table} WHERE card_id IN (SELECT c.id {TABLES} WHERE {wanted}) {order}"),
                after
            )
        };
        let mut answers = self
            .db
            .batch(vec![
                sql!(KNOWN),
                boards::all(false),
                sql!(format!(
                    "{}, (SELECT json_group_array(c.id ORDER BY c.position, c.id) FROM card c
                      WHERE c.list_id = list.id AND c.archived_at IS NULL) AS card_ids
                     FROM list WHERE archived_at IS NULL
                     AND NOT EXISTS (SELECT 1 FROM board WHERE id = list.board_id AND archived_at IS NOT NULL)
                     ORDER BY position, id",
                    boards::LIST_COLUMNS
                )),
                labels(),
                sql!(
                    format!("SELECT {COLUMNS}, c.description, c.created_at, c.updated_at {TABLES} WHERE {wanted}"),
                    after
                ),
                part(&format!("card_id, {}", checklists::COLUMNS), "checklist", "ORDER BY id"),
                part("*", "attachment", "ORDER BY id DESC"),
                part("*", "comment", "ORDER BY id"),
            ])
            .await?
            .into_iter();
        let mut next = || answers.next().unwrap_or_default();
        let known: Known = rows(next())?.pop().ok_or(Error::NotFound)?;
        let (boards, lists, labels) = (rows(next())?, rows(next())?, rows(next())?);
        let mut cards: Vec<SavedCard> = rows(next())?;
        let places: HashMap<i64, usize> = cards.iter().enumerate().map(|(place, card)| (card.card.id, place)).collect();
        for Part { card_id, part } in rows::<Part<Checklist>>(next())? {
            cards[places[&card_id]].checklists.push(part);
        }
        for file in rows::<Attachment>(next())? {
            cards[places[&file.card_id]].files.push(file);
        }
        for Part { card_id, part } in rows::<Part<Comment>>(next())? {
            cards[places[&card_id]].discussion.push(part);
        }
        let snapshot = Snapshot { revision: known.last, full: after.is_none(), boards, lists, labels, cards };
        Ok((known, snapshot))
    }

    /// The row that an earlier request with the same key created.
    pub async fn request(&self, hash: &str) -> Result<Option<i64>> {
        Ok(self.db.optional::<Id>(sql!("SELECT id FROM request WHERE hash = ?", hash)).await?.map(|row| row.id))
    }

    /// Two requests with one key at the same time cannot both be stored.
    pub fn save_request(&self, hash: &str, id: i64) {
        self.write(sql!("INSERT INTO request (hash, id) VALUES (?, ?)", hash, id));
    }
}
