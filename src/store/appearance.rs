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
        self.db.all(sql!("SELECT * FROM image ORDER BY id DESC")).await
    }

    pub async fn image(&self, id: i64) -> Result<Image> {
        self.db.one(sql!("SELECT * FROM image WHERE id = ?", id)).await
    }

    /// Adds an image for a blob that is already in the storage. Returns its ID.
    pub async fn add_image(&self, name: &str, blob: &NewBlob) -> Result<i64> {
        let id = self.next_id("image").await?;
        self.write(sql!(
            "INSERT INTO image (id, name, mime, size, blob_key) VALUES (?, ?, ?, ?, ?)",
            id,
            name,
            blob.mime,
            blob.size,
            blob.key
        ));
        self.keep_blob(&blob.key);
        Ok(id)
    }

    /// Boards with this image show their style again.
    pub async fn delete_image(&self, id: i64) -> Result<()> {
        for board in self.db.all::<Id>(sql!("SELECT id FROM board WHERE image_id = ?", id)).await? {
            self.touch_board(Some(board.id));
        }
        self.write(sql!("DELETE FROM image WHERE id = ?", id));
        Ok(())
    }

    pub async fn preferences(&self) -> Result<Preferences> {
        let saved: Option<Saved> = self.db.optional(sql!("SELECT data FROM preferences")).await?;
        Ok(saved.map(|saved| saved.data).unwrap_or_default())
    }

    pub fn set_preferences(&self, preferences: &Preferences) -> Result<()> {
        let data = serde_json::to_string(preferences)?;
        self.write(sql!(
            "INSERT INTO preferences (id, data) VALUES (1, ?) ON CONFLICT DO UPDATE SET data = excluded.data",
            data
        ));
        // All windows get the new appearance.
        self.touch_board(None);
        Ok(())
    }
}
