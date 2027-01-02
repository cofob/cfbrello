//! Phones that must wake up because their people have new notifications.

use super::*;

/// After this number of attempts, the app must find the notification itself.
const ATTEMPTS: i64 = 6;

/// A phone that did not hear about a notification yet.
#[derive(Clone, Debug, Deserialize)]
pub struct Waiting {
    pub grant_id: i64,
    pub fid: String,
    attempts: i64,
}

impl Store {
    /// In the same transaction as the notification, so that it cannot be lost.
    pub(super) fn wake_phones(&self, people: &[i64]) {
        self.write(sql!(
            "UPDATE push_device SET attempts = 0, wake_at = unixepoch() WHERE grant_id IN
               (SELECT g.id FROM oauth_grant g JOIN user u ON u.id = g.user_id
                WHERE u.id IN (SELECT value FROM json_each(?)) AND u.disabled_at IS NULL)",
            json!(people).to_string()
        ));
    }
}

/// Takes the phones that wait. Two servers cannot take the same one.
pub async fn take_waiting(db: &Db) -> Result<Vec<Waiting>> {
    let waits = "SELECT grant_id FROM push_device WHERE wake_at <= unixepoch() ORDER BY wake_at LIMIT 20";
    // Nearly always there is nothing, and then there is no write.
    if db.optional::<Any>(sql!(format!("{waits} OFFSET 0"))).await?.is_none() {
        return Ok(Vec::new());
    }
    let take =
        format!("UPDATE push_device SET wake_at = NULL WHERE grant_id IN ({waits}) RETURNING grant_id, fid, attempts");
    db.all(sql!(take)).await
}

#[derive(Deserialize)]
struct Any {}

/// Firebase did not take the messages. The time between two attempts grows.
pub async fn try_later(db: &Db, phones: &[Waiting]) -> Result<()> {
    let again = phones.iter().filter(|phone| phone.attempts + 1 < ATTEMPTS);
    let again: Vec<i64> = again.map(|phone| phone.grant_id).collect();
    db.run(sql!(
        "UPDATE push_device SET attempts = attempts + 1, wake_at = unixepoch() + (60 << attempts)
         WHERE wake_at IS NULL AND grant_id IN (SELECT value FROM json_each(?))",
        json!(again).to_string()
    ))
    .await
}
