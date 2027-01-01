//! All reads and changes of the boards. The REST API and MCP both use only this module.
//!
//! Reads run at once. Writes wait until `App::mutate` sends them as one transaction, so a function never sees
//! its own writes, and it takes new IDs from `next_id`.

mod access;
mod activity;
mod appearance;
mod attachments;
mod boards;
mod cards;
mod checklists;
mod dates;
mod google;
mod mentions;
mod model;
mod notifications;
mod people;
mod push;
mod sync;

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use access::{Actor, Scope, Viewer, role};
pub use activity::Updates;
pub use attachments::{NewBlob, Place as FilePlace};
pub use dates::Clock;
pub use google::*;
pub use model::*;
pub use notifications::*;
pub use people::*;
pub use push::{Waiting, take_waiting, try_later};
pub use sync::Snapshot;

use crate::{
    db::{Db, Statement, json_text, rows, sql},
    error::{Error, Result, bad},
};

/// For each person, the own Inbox: the only list without a board.
pub const INBOX: i64 = 1;

/// What one transaction changed.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Change {
    pub boards: BTreeSet<i64>,
    pub cards: BTreeSet<i64>,
    /// People whose Inbox, settings, or list of boards changed.
    #[serde(default)]
    pub users: BTreeSet<i64>,
}

#[derive(Default)]
struct Pending {
    statements: Vec<Statement>,
    change: Change,
    ids: HashMap<&'static str, i64>,
    /// The boards that the viewer can see.
    places: Option<Arc<HashMap<i64, access::Place>>>,
}

#[derive(Clone)]
pub struct Store {
    db: Db,
    actor: Actor,
    pending: Arc<Mutex<Pending>>,
}

#[derive(Deserialize)]
struct Id {
    id: i64,
}

impl Store {
    pub fn new(db: Db, actor: impl Into<Actor>) -> Self {
        Self { db, actor: actor.into(), pending: Arc::default() }
    }

    /// The writes that wait, and what they change.
    pub fn finish(&self) -> (Vec<Statement>, Change) {
        let pending = std::mem::take(&mut *self.pending());
        (pending.statements, pending.change)
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.pending.lock().expect("no write panics")
    }

    fn write(&self, statement: Statement) {
        self.pending().statements.push(statement);
    }

    /// The ID of a new row. If another change takes it first, the transaction fails and runs again.
    async fn next_id(&self, table: &'static str) -> Result<i64> {
        let known = self.pending().ids.get(table).copied();
        let last = match known {
            Some(id) => id,
            None => {
                let last = match table {
                    // Texts mention cards by their IDs, so the ID of a deleted card stays free.
                    "card" => "max((SELECT coalesce(max(id), 0) FROM card), (SELECT last FROM deleted_card))",
                    _ => "(SELECT coalesce(max(id), 0) FROM {table})",
                };
                let query = format!("SELECT {} AS id", last.replace("{table}", table));
                self.db.one::<Id>(sql!(query)).await?.id
            }
        };
        self.pending().ids.insert(table, last + 1);
        Ok(last + 1)
    }

    /// None is the own Inbox, or something else that only this person has.
    fn touch_board(&self, board: Option<i64>) {
        match board {
            Some(board) => _ = self.pending().change.boards.insert(board),
            None => self.touch_users(self.actor.id()),
        }
    }

    fn touch_users(&self, users: impl IntoIterator<Item = i64>) {
        self.pending().change.users.extend(users);
    }

    /// Records a change of a board in the history.
    fn log_board(&self, board: Option<i64>, kind: &str, data: Value) {
        self.touch_board(board);
        self.log("board_id", board, kind, &data);
    }

    fn log(&self, column: &str, id: Option<i64>, kind: &str, data: &Value) {
        // The first statement of the transaction added the revision.
        let query = format!(
            "INSERT INTO activity ({column}, actor, user_id, grant_id, kind, data, revision)
             VALUES (?, ?, ?, ?, ?, ?, (SELECT max(revision) FROM change))"
        );
        self.write(sql!(query, id, &*self.actor.name, self.actor.id(), self.actor.grant, kind, data.to_string()));
    }

    /// Marks a card of a board as changed.
    fn touch_card(&self, card: i64, board: Option<i64>) {
        self.touch_board(board);
        let first = self.pending().change.cards.insert(card);
        if first {
            self.write(sql!(format!("UPDATE card SET updated_at = {NOW} WHERE id = ?"), card));
        }
    }

    /// Records a change of a card in the history.
    fn log_card(&self, card: i64, board: Option<i64>, kind: &str, data: Value) {
        self.touch_card(card, board);
        self.log("card_id", Some(card), kind, &data);
    }

    /// Puts rows before another one, or at the end, in the given order.
    async fn reorder(
        &self,
        table: &str,
        scope: &str,
        scope_id: Option<i64>,
        moved: &[i64],
        before: Option<i64>,
    ) -> Result<()> {
        let others: Vec<Id> = match before {
            Some(_) => {
                let query = format!(
                    "SELECT id FROM {table} WHERE {scope} IS ? AND archived_at IS NULL
                     AND id NOT IN (SELECT value FROM json_each(?)) ORDER BY position, id"
                );
                self.db.all(sql!(query, scope_id, json!(moved).to_string())).await?
            }
            None => Vec::new(),
        };
        let mut ids: Vec<i64> = others.into_iter().map(|row| row.id).collect();
        let Some(index) = ids.iter().position(|&id| Some(id) == before) else {
            // This needs no read, so several moves in one transaction stay in their order.
            for id in moved {
                let end = end_of(table, &format!("{scope} IS ?"));
                self.write(sql!(format!("UPDATE {table} SET position = {end} WHERE id = ?"), scope_id, id));
            }
            return Ok(());
        };
        ids.splice(index..index, moved.iter().copied());
        self.write(sql!(
            format!("UPDATE {table} SET position = o.key FROM json_each(?) AS o WHERE {table}.id = o.value"),
            json!(ids).to_string()
        ));
        Ok(())
    }

    fn set_archived(&self, table: &str, id: i64, archived: bool) {
        let time = if archived { NOW } else { "NULL" };
        self.write(sql!(format!("UPDATE {table} SET archived_at = {time} WHERE id = ?"), id));
    }

    /// Only things in the archive can be deleted, so a wrong click never loses data.
    fn delete_archived(&self, table: &str, id: i64, archived: bool) -> Result<()> {
        if !archived {
            return bad("Archive it first");
        }
        self.write(sql!(format!("DELETE FROM {table} WHERE id = ?"), id));
        Ok(())
    }
}

/// Trims a name and checks its length.
fn name(value: &str) -> Result<&str> {
    let value = value.trim();
    match value.chars().count() {
        0 => bad("The name is empty"),
        1..=500 => Ok(value),
        _ => bad("The name is longer than 500 characters"),
    }
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ')";
/// Puts a new row at the end.
fn end_of(table: &str, scope: &str) -> String {
    format!("(SELECT coalesce(max(position), -1) + 1 FROM {table} WHERE {scope})")
}

#[cfg(test)]
mod tests;
