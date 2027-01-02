use serde_json::json;

use super::{cards::TABLES, *};

/// A blob that no row uses yet.
pub struct NewBlob {
    pub key: String,
    pub mime: String,
    pub size: i64,
}

/// Where a file goes.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    Card(i64),
    /// A comment of the same person.
    Comment(i64),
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

    /// Adds an attachment for a blob that is already in the storage, to a card or to one of its comments. Returns its ID.
    pub async fn add_attachment(&self, place: Place, name: &str, blob: &NewBlob) -> Result<i64> {
        let (card, comment) = self.check_place(place).await?;
        let board = self.located_card(card).await?.board_id;
        let id = self.next_id("attachment").await?;
        self.write(sql!(
            "INSERT INTO attachment (id, card_id, comment_id, name, mime, size, blob_key) VALUES (?, ?, ?, ?, ?, ?, ?)",
            id,
            card,
            comment,
            name,
            blob.mime,
            blob.size,
            blob.key
        ));
        self.keep_blob(&blob.key);
        // The history does not have the comments, and so also not their files.
        match comment {
            Some(_) => self.touch_card(card, board),
            None => self.log_card(card, board, "attachment_added", json!({ "name": name })),
        }
        Ok(id)
    }

    /// Checks that the person can add a file here. Returns the card and the comment.
    pub async fn check_place(&self, place: Place) -> Result<(i64, Option<i64>)> {
        match place {
            Place::Card(card) => self.check_card(card).await.map(|()| (card, None)),
            Place::Comment(comment) => Ok((self.check_comment(comment).await?, Some(comment))),
        }
    }

    /// Takes a blob off the list of blobs to delete.
    pub(super) fn keep_blob(&self, key: &str) {
        self.write(sql!("DELETE FROM dead_blob WHERE key = ?", key));
    }

    /// Files of a comment belong to its author, as the comment does.
    pub async fn delete_attachment(&self, id: i64) -> Result<()> {
        let attachment = self.attachment(id).await?;
        let Some(comment) = attachment.comment_id else {
            let board = self.own_card(attachment.card_id, Role::Editor).await?.board_id;
            self.write(sql!("DELETE FROM attachment WHERE id = ?", id));
            self.log_card(attachment.card_id, board, "attachment_deleted", json!({ "name": attachment.name }));
            return Ok(());
        };
        let board = self.located_card(attachment.card_id).await?.board_id;
        if !self.is_allowed(board, Role::Admin).await? {
            self.check_comment(comment).await?;
        }
        self.write(sql!("DELETE FROM attachment WHERE id = ?", id));
        self.touch_card(attachment.card_id, board);
        Ok(())
    }
}
