use serde::Deserialize;

use super::*;
use crate::db::json_text;

#[derive(Deserialize)]
struct Saved {
    #[serde(deserialize_with = "json_text")]
    data: Preferences,
}

impl Store {
    pub async fn images(&self) -> Result<Vec<Image>> {
        self.db.all(sql!("SELECT * FROM image WHERE owner_id = ? ORDER BY id DESC", self.me()?)).await
    }

    /// Also an image of another person, if it is on a board that the viewer sees.
    pub async fn image(&self, id: i64) -> Result<Image> {
        let (owner, boards) = (self.actor.id(), self.viewer().boards());
        let query = format!(
            "SELECT * FROM image WHERE id = ?1 AND (owner_id = ?2
             OR EXISTS (SELECT 1 FROM board WHERE image_id = ?1 AND id IN {boards}))"
        );
        self.db.one(sql!(query, id, owner)).await
    }

    /// Adds an image for a blob that is already in the storage. Returns its ID.
    pub async fn add_image(&self, name: &str, blob: &NewBlob) -> Result<i64> {
        let id = self.next_id("image").await?;
        self.write(sql!(
            "INSERT INTO image (id, name, mime, size, blob_key, owner_id) VALUES (?, ?, ?, ?, ?, ?)",
            id,
            name,
            blob.mime,
            blob.size,
            blob.key,
            self.me()?
        ));
        self.keep_blob(&blob.key);
        Ok(id)
    }

    /// Boards with this image show their style again.
    pub async fn delete_image(&self, id: i64) -> Result<()> {
        self.db.one::<Id>(sql!("SELECT id FROM image WHERE id = ? AND owner_id = ?", id, self.me()?)).await?;
        for board in self.db.all::<Id>(sql!("SELECT id FROM board WHERE image_id = ?", id)).await? {
            self.touch_board(Some(board.id));
        }
        self.write(sql!("DELETE FROM image WHERE id = ?", id));
        Ok(())
    }

    pub async fn preferences(&self) -> Result<Preferences> {
        let saved: Option<Saved> =
            self.db.optional(sql!("SELECT data FROM user_preferences WHERE user_id = ?", self.me()?)).await?;
        Ok(saved.map(|saved| saved.data).unwrap_or_default())
    }

    pub fn set_preferences(&self, preferences: &Preferences) -> Result<()> {
        let data = serde_json::to_string(preferences)?;
        self.write(sql!(
            "INSERT INTO user_preferences (user_id, data) VALUES (?, ?)
             ON CONFLICT DO UPDATE SET data = excluded.data",
            self.me()?,
            data
        ));
        // All windows get the new appearance.
        self.touch_board(None);
        Ok(())
    }
}
