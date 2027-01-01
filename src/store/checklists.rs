use serde::Deserialize;
use serde_json::json;

use super::*;

#[derive(Deserialize)]
struct Found {
    card_id: i64,
    board_id: Option<i64>,
    /// The name of the checklist, or the text of the item.
    text: String,
}

/// The card and the board of a checklist `k`.
const PLACE: &str = "JOIN card c ON c.id = k.card_id JOIN list ON list.id = c.list_id";

pub(super) const COLUMNS: &str = "id, name, (SELECT json_group_array(json_object('id', i.id, 'text', i.text,
  'done', json(CASE WHEN i.done THEN 'true' ELSE 'false' END)) ORDER BY i.position)
  FROM checklist_item i WHERE i.checklist_id = checklist.id) AS items";

impl Store {
    pub(super) async fn checklists(&self, card: i64) -> Result<Vec<Checklist>> {
        self.db.all(sql!(format!("SELECT {COLUMNS} FROM checklist WHERE card_id = ? ORDER BY id"), card)).await
    }

    pub async fn checklist(&self, card: i64, id: i64) -> Result<Checklist> {
        self.checklists(card).await?.into_iter().find(|list| list.id == id).ok_or(crate::error::Error::NotFound)
    }

    /// Creates a checklist, or replaces the name and the items of an existing one. Returns its ID.
    pub async fn save_checklist(&self, card: i64, id: Option<i64>, name: &str, items: &[ChecklistItem]) -> Result<i64> {
        let name = super::name(name)?;
        let board = self.own_card(card, Role::Editor).await?.board_id;
        let known: Vec<i64> = match id {
            Some(id) => {
                self.write(sql!("UPDATE checklist SET name = ? WHERE id = ?", name, id));
                self.touch_card(card, board);
                self.checklist(card, id).await?.items.into_iter().filter_map(|item| item.id).collect()
            }
            None => Vec::new(),
        };
        let id = match id {
            Some(id) => id,
            None => {
                let id = self.next_id("checklist").await?;
                self.write(sql!("INSERT INTO checklist (id, card_id, name) VALUES (?, ?, ?)", id, card, name));
                self.log_card(card, board, "checklist_added", json!({ "name": name }));
                id
            }
        };
        let mut rows = Vec::new();
        for (position, item) in items.iter().enumerate() {
            let item_id = match item.id.filter(|id| known.contains(id)) {
                Some(id) => id,
                None => self.next_id("checklist_item").await?,
            };
            rows.push(json!([item_id, super::name(&item.text)?, i64::from(item.done), position]));
        }
        let rows = json!(rows).to_string();
        self.write(sql!(
            "DELETE FROM checklist_item WHERE checklist_id = ? AND id NOT IN (SELECT value ->> 0 FROM json_each(?))",
            id,
            rows
        ));
        self.write(sql!(
            "INSERT INTO checklist_item (id, checklist_id, text, done, position)
             SELECT value ->> 0, ?, value ->> 1, value ->> 2, value ->> 3 FROM json_each(?) WHERE true
             ON CONFLICT DO UPDATE SET text = excluded.text, done = excluded.done, position = excluded.position",
            id,
            rows
        ));
        Ok(id)
    }

    pub async fn delete_checklist(&self, id: i64) -> Result<()> {
        let query = format!(
            "SELECT k.card_id, list.board_id, k.name AS text FROM checklist k {PLACE} WHERE k.id = ? AND {}",
            self.viewer().sees()
        );
        let found: Found = self.db.one(sql!(query, id)).await?;
        self.require(found.board_id, Role::Editor).await?;
        self.write(sql!("DELETE FROM checklist WHERE id = ?", id));
        self.log_card(found.card_id, found.board_id, "checklist_deleted", json!({ "name": found.text }));
        Ok(())
    }

    /// Returns the ID of the card.
    pub async fn check_item(&self, id: i64, done: bool) -> Result<i64> {
        let query = format!(
            "SELECT k.card_id, list.board_id, i.text FROM checklist_item i JOIN checklist k ON k.id = i.checklist_id {PLACE}
             WHERE i.id = ? AND {}",
            self.viewer().sees()
        );
        let found: Found = self.db.one(sql!(query, id)).await?;
        self.require(found.board_id, Role::Editor).await?;
        self.write(sql!("UPDATE checklist_item SET done = ? WHERE id = ?", done, id));
        let kind = if done { "item_checked" } else { "item_unchecked" };
        self.log_card(found.card_id, found.board_id, kind, json!({ "text": found.text }));
        Ok(found.card_id)
    }
}
