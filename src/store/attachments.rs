use serde_json::json;

use super::{cards::TABLES, *};

/// A blob that no row uses yet.
pub struct NewBlob {
    pub key: String,
    pub mime: String,
    pub size: i64,
}

impl Store {
    pub async fn attachment(&self, id: i64) -> Result<Attachment> {
        let query = format!(
            "SELECT * FROM attachment WHERE id = ? AND card_id IN (SELECT c.id {TABLES} WHERE {})",
            self.viewer().sees()
        );
        self.db.one(sql!(query, id)).await
    }

    pub(super) async fn attachments(&self, card: i64) -> Result<Vec<Attachment>> {
        self.db.all(sql!("SELECT * FROM attachment WHERE card_id = ? ORDER BY id DESC", card)).await
    }

    /// Adds an attachment for a blob that is already in the storage. Returns its ID.
    pub async fn add_attachment(&self, card: i64, name: &str, blob: &NewBlob) -> Result<i64> {
        let board = self.own_card(card, Role::Editor).await?.board_id;
        let id = self.next_id("attachment").await?;
        self.write(sql!(
            "INSERT INTO attachment (id, card_id, name, mime, size, blob_key) VALUES (?, ?, ?, ?, ?, ?)",
            id,
            card,
            name,
            blob.mime,
            blob.size,
            blob.key
        ));
        self.keep_blob(&blob.key);
        self.log_card(card, board, "attachment_added", json!({ "name": name }));
        Ok(id)
    }

    /// Takes a blob off the list of blobs to delete.
    pub(super) fn keep_blob(&self, key: &str) {
        self.write(sql!("DELETE FROM dead_blob WHERE key = ?", key));
    }

    pub async fn delete_attachment(&self, id: i64) -> Result<()> {
        let attachment = self.attachment(id).await?;
        let board = self.own_card(attachment.card_id, Role::Editor).await?.board_id;
        self.write(sql!("DELETE FROM attachment WHERE id = ?", id));
        self.log_card(attachment.card_id, board, "attachment_deleted", json!({ "name": attachment.name }));
        Ok(())
    }
}
