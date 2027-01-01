//! Who works on a card, who hears about it, and the notifications of each person.

use super::{
    cards::{TABLES, VISIBLE},
    mentions::handles,
    *,
};
use crate::db::flag;

/// Notifications of some minutes go out in one mail.
const MAIL_DELAY: i64 = 5 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum Notice {
    /// Somebody gave you a card.
    Assigned,
    /// Somebody wrote `@` and your name.
    Mentioned,
    /// A new comment on a card that you watch.
    Commented,
    /// Your card is due tomorrow.
    Due,
    /// You came to a team or a board.
    Added,
}

/// Which notifications also come as a mail.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailChoice {
    pub assigned: bool,
    pub mentioned: bool,
    pub commented: bool,
    pub due: bool,
    pub added: bool,
}

impl Default for MailChoice {
    fn default() -> Self {
        Self { assigned: true, mentioned: true, commented: true, due: true, added: true }
    }
}

impl MailChoice {
    pub const NONE: Self = Self { assigned: false, mentioned: false, commented: false, due: false, added: false };
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Notification {
    pub id: i64,
    pub kind: Notice,
    /// The person or the program that did it, as in the history.
    pub actor: String,
    #[serde(default, deserialize_with = "maybe_json")]
    pub author: Option<Person>,
    pub card_id: Option<i64>,
    pub card: Option<String>,
    pub board_id: Option<i64>,
    pub board: Option<String>,
    pub team_id: Option<i64>,
    pub team: Option<String>,
    /// The start of the comment or of the text with the mention.
    pub text: Option<String>,
    /// The due date of the card.
    pub due: Option<String>,
    /// UTC.
    pub created_at: String,
    #[serde(deserialize_with = "flag")]
    pub read: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Notifications {
    /// The newest first.
    pub notifications: Vec<Notification>,
    pub unread: i64,
    /// There are older ones.
    pub more: bool,
}

/// The mail for one person.
pub struct Digest {
    pub name: String,
    pub email: String,
    /// The secret of the link that ends the mails.
    pub key: String,
    pub notifications: Vec<Notification>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(deserialize_with = "json_text")]
    mail: MailChoice,
}

/// What a notification is about.
#[derive(Clone, Copy, Default)]
pub(super) struct About {
    pub card: Option<i64>,
    pub board: Option<i64>,
    pub team: Option<i64>,
}

impl Store {
    // ---- Assignees and watchers

    /// Replaces the people who work on a card. All of them must see it.
    pub(super) async fn set_assignees(&self, card: i64, board: Option<i64>, old: &[Person], new: &[i64]) -> Result<()> {
        let people: Vec<Person> = match board {
            Some(board) => self.board_people(board).await?.into_iter().map(|member| member.person).collect(),
            None => vec![self.person(self.me()?).await?],
        };
        if let Some(id) = new.iter().find(|&&id| !people.iter().any(|person| person.id == id)) {
            return bad(format!("Person {id} does not see this card, so they cannot work on it"));
        }
        let before: BTreeSet<i64> = old.iter().map(|person| person.id).collect();
        let after: BTreeSet<i64> = new.iter().copied().collect();
        if before == after {
            return Ok(());
        }
        self.write(sql!("DELETE FROM card_assignee WHERE card_id = ?", card));
        self.write(sql!(
            "INSERT INTO card_assignee (card_id, user_id) SELECT ?, value FROM json_each(?)",
            card,
            json!(after).to_string()
        ));
        // A new task is important, also if the person was not interested before.
        let added: Vec<i64> = after.difference(&before).copied().collect();
        self.write(sql!(
            "DELETE FROM card_watch WHERE muted AND card_id = ? AND user_id IN (SELECT value FROM json_each(?))",
            card,
            json!(added).to_string()
        ));
        let names = |ids: &BTreeSet<i64>| {
            let names = people.iter().filter(|person| ids.contains(&person.id)).map(|person| person.name.as_str());
            names.collect::<Vec<_>>().join(", ")
        };
        let from: Vec<&str> = old.iter().map(|person| person.name.as_str()).collect();
        self.log_card(card, board, "assigned", json!({ "from": from.join(", "), "to": names(&after) }));
        // The accounts of Google of these people change too.
        self.touch_users(before.symmetric_difference(&after).copied());
        self.notify(added, Notice::Assigned, About { card: Some(card), ..About::default() }, json!({}));
        Ok(())
    }

    /// People who hear about new comments.
    async fn watchers(&self, card: i64) -> Result<Vec<i64>> {
        let query = "SELECT user_id AS id FROM card_watch WHERE card_id = ?1 AND NOT muted
            UNION SELECT user_id FROM card_assignee WHERE card_id = ?1
              AND user_id NOT IN (SELECT user_id FROM card_watch WHERE card_id = ?1 AND muted)";
        Ok(self.db.all::<Id>(sql!(query, card)).await?.into_iter().map(|row| row.id).collect())
    }

    pub(super) async fn is_watching(&self, card: i64) -> Result<bool> {
        Ok(match self.actor.id() {
            Some(me) => self.watchers(card).await?.contains(&me),
            None => false,
        })
    }

    pub async fn watch(&self, card: i64, on: bool) -> Result<()> {
        self.located_card(card).await?;
        self.write(sql!(
            "INSERT INTO card_watch (card_id, user_id, muted) VALUES (?, ?, ?)
             ON CONFLICT DO UPDATE SET muted = excluded.muted",
            card,
            self.me()?,
            !on
        ));
        // Only this person sees the difference, but other windows and the app must load the card again.
        self.touch_users(self.actor.id());
        self.pending().change.cards.insert(card);
        Ok(())
    }

    /// Who writes on a card wants to hear the answers.
    fn start_watching(&self, card: i64) {
        if let Some(me) = self.actor.id() {
            self.write(sql!("INSERT OR IGNORE INTO card_watch (card_id, user_id) VALUES (?, ?)", card, me));
        }
    }

    // ---- New notifications

    /// Nobody hears about own changes, and not about those of own agents.
    pub(super) fn notify(&self, people: Vec<i64>, kind: Notice, about: About, data: Value) {
        let people: Vec<i64> = people.into_iter().filter(|&id| Some(id) != self.actor.id()).collect();
        if people.is_empty() {
            return;
        }
        let field =
            serde_json::to_value(kind).ok().and_then(|kind| kind.as_str().map(str::to_owned)).unwrap_or_default();
        self.write(sql!(
            "INSERT INTO notification (user_id, kind, actor, actor_id, card_id, board_id, team_id, data, mail_after)
             SELECT u.id, ?1, ?2, ?3, ?4, ?5, ?6, ?7,
               CASE WHEN u.email IS NOT NULL AND coalesce(u.mail ->> ?1, 1) THEN unixepoch() + ?8 END
             FROM user u WHERE u.id IN (SELECT value FROM json_each(?9)) AND u.disabled_at IS NULL",
            field,
            &*self.actor.name,
            self.actor.id(),
            about.card,
            about.board,
            about.team,
            data.to_string(),
            MAIL_DELAY,
            json!(people).to_string()
        ));
        self.wake_phones(&people);
        self.touch_users(people);
    }

    /// People on a board whom a text mentions, but not those whom the old text mentioned.
    async fn mentioned(&self, board: Option<i64>, text: &str, old: &str) -> Result<Vec<i64>> {
        let known: BTreeSet<String> = handles(old).collect();
        let new: BTreeSet<String> = handles(text).filter(|handle| !known.contains(handle)).collect();
        let Some(board) = board.filter(|_| !new.is_empty()) else { return Ok(Vec::new()) };
        let query = "SELECT u.id FROM user u JOIN board_access a ON a.user_id = u.id
            WHERE a.board_id = ? AND u.handle IN (SELECT value FROM json_each(?))";
        let found: Vec<Id> = self.db.all(sql!(query, board, json!(new).to_string())).await?;
        Ok(found.into_iter().map(|row| row.id).collect())
    }

    /// Tells people that a description mentions them.
    pub(super) async fn notify_description(&self, card: i64, board: Option<i64>, text: &str, old: &str) -> Result<()> {
        let people = self.mentioned(board, text, old).await?;
        let about = About { card: Some(card), ..About::default() };
        self.notify(people, Notice::Mentioned, about, json!({ "text": start_of(text) }));
        Ok(())
    }

    /// Tells people about a comment. `old` is its text before a change.
    pub(super) async fn notify_comment(
        &self,
        card: i64,
        board: Option<i64>,
        text: &str,
        old: Option<&str>,
    ) -> Result<()> {
        let about = About { card: Some(card), ..About::default() };
        // A comment can have only files.
        let data = json!({ "text": Some(start_of(text)).filter(|text| !text.is_empty()) });
        let mentioned = self.mentioned(board, text, old.unwrap_or_default()).await?;
        if old.is_none() {
            let others = self.watchers(card).await?.into_iter().filter(|id| !mentioned.contains(id)).collect();
            self.notify(others, Notice::Commented, about, data.clone());
            self.start_watching(card);
        }
        for &id in mentioned.iter().filter(|&&id| Some(id) != self.actor.id()) {
            self.write(sql!("INSERT OR IGNORE INTO card_watch (card_id, user_id) VALUES (?, ?)", card, id));
        }
        self.notify(mentioned, Notice::Mentioned, about, data);
        Ok(())
    }

    /// Cards of teams that are due tomorrow, for people who do not know it yet. In the morning of each person.
    pub async fn due_tomorrow(&self) -> Result<Vec<(i64, i64, String)>> {
        #[derive(Deserialize)]
        struct Row {
            user_id: i64,
            card_id: i64,
            due: String,
            zone: Option<String>,
            /// A Worker has no clock for Rust, but the database has one.
            now: i64,
        }
        let query = format!(
            "SELECT ca.user_id, c.id AS card_id, c.due, unixepoch() AS now,
               coalesce((SELECT time_zone FROM google_user WHERE user_id = u.id), u.time_zone) AS zone
             {TABLES} JOIN card_assignee ca ON ca.card_id = c.id JOIN user u ON u.id = ca.user_id
             WHERE {VISIBLE} AND list.board_id IS NOT NULL AND c.done_at IS NULL AND u.disabled_at IS NULL
               AND date(c.due) BETWEEN date('now') AND date('now', '+2 days')
               AND NOT EXISTS (SELECT 1 FROM notification n WHERE n.user_id = ca.user_id AND n.card_id = c.id
                 AND n.kind = 'due' AND n.data ->> 'due' = c.due) ORDER BY c.id LIMIT 200"
        );
        let mut found = Vec::new();
        for Row { user_id, card_id, due, zone, now } in self.db.all(sql!(query)).await? {
            if is_morning_before(jiff::Timestamp::from_second(now)?, zone.as_deref(), &due) {
                found.push((user_id, card_id, due));
            }
        }
        Ok(found)
    }

    pub async fn notify_due(&self) -> Result<()> {
        for (user, card, due) in self.due_tomorrow().await? {
            let about = About { card: Some(card), ..About::default() };
            self.notify(vec![user], Notice::Due, about, json!({ "due": due }));
        }
        Ok(())
    }

    // ---- Reading

    fn select_notifications(&self) -> String {
        let viewer = self.viewer();
        let person = access::person_json("p");
        format!(
            "SELECT n.id, n.kind, n.card_id, c.title AS card, coalesce(n.board_id, list.board_id) AS board_id,
               b.name AS board, n.team_id, t.name AS team, n.data ->> 'text' AS text, n.data ->> 'due' AS due,
               n.created_at, n.read_at IS NOT NULL AS read,
               CASE WHEN n.actor = 'ui' THEN coalesce((SELECT '@' || p.name FROM user p WHERE p.id = n.actor_id),
                 '@Former member') ELSE n.actor END AS actor,
               (SELECT {person} FROM user p WHERE p.id = n.actor_id) AS author
             FROM notification n LEFT JOIN card c ON c.id = n.card_id LEFT JOIN list ON list.id = c.list_id
             LEFT JOIN board b ON b.id = coalesce(n.board_id, list.board_id) LEFT JOIN team t ON t.id = n.team_id
             WHERE (n.card_id IS NULL OR {}) AND (n.board_id IS NULL OR n.board_id IN {})",
            viewer.sees(),
            viewer.boards()
        )
    }

    pub async fn notifications(&self, before: Option<i64>, only_unread: bool, limit: i64) -> Result<Notifications> {
        let limit = limit.clamp(1, 100);
        let query = format!(
            "{} AND n.user_id = ?1 AND (?2 IS NULL OR n.id < ?2) AND (NOT ?3 OR n.read_at IS NULL)
             ORDER BY n.id DESC LIMIT ?4",
            self.select_notifications()
        );
        let mut notifications: Vec<Notification> =
            self.db.all(sql!(query, self.me()?, before, only_unread, limit + 1)).await?;
        let more = notifications.len() as i64 > limit;
        notifications.truncate(limit as usize);
        Ok(Notifications { notifications, unread: self.unread().await?, more })
    }

    pub async fn unread(&self) -> Result<i64> {
        let query = format!(
            "SELECT count(*) AS id FROM ({} AND n.user_id = ? AND n.read_at IS NULL)",
            self.select_notifications()
        );
        Ok(self.db.one::<Id>(sql!(query, self.me()?)).await?.id)
    }

    /// Whether there is something to mark. Each change has a revision, also an empty one.
    pub async fn has_unread(&self, which: &Which) -> Result<bool> {
        let query = format!("SELECT id FROM notification WHERE read_at IS NULL AND user_id = ?1 AND {WHICH} LIMIT 1");
        let (card, ids) = which.params();
        Ok(self.db.optional::<Id>(sql!(query, self.me()?, card, ids)).await?.is_some())
    }

    pub async fn mark_read(&self, which: &Which) -> Result<()> {
        let query = format!(
            "UPDATE notification SET read_at = {NOW}, mail_after = NULL WHERE read_at IS NULL AND user_id = ?1 AND {WHICH}"
        );
        let (card, ids) = which.params();
        self.write(sql!(query, self.me()?, card, ids));
        self.touch_users(self.actor.id());
        Ok(())
    }

    // ---- Mails

    pub async fn mail_choice(&self) -> Result<MailChoice> {
        Ok(self.db.one::<Choice>(sql!("SELECT mail FROM user WHERE id = ?", self.me()?)).await?.mail)
    }

    pub async fn set_mail_choice(&self, choice: &MailChoice) -> Result<()> {
        self.write(sql!("UPDATE user SET mail = ? WHERE id = ?", serde_json::to_string(choice)?, self.me()?));
        if *choice == MailChoice::NONE {
            self.write(sql!("UPDATE notification SET mail_after = NULL WHERE user_id = ?", self.me()?));
        }
        self.touch_users(self.actor.id());
        Ok(())
    }

    /// Ends the mails of the person with the secret of a link in a mail.
    pub async fn stop_mail(&self, key: &str) -> Result<()> {
        let none = serde_json::to_string(&MailChoice::NONE)?;
        let person: Id = self.db.one(sql!("SELECT id FROM user WHERE mail_key = ?", key)).await?;
        self.write(sql!("UPDATE user SET mail = ? WHERE id = ?", none, person.id));
        self.write(sql!("UPDATE notification SET mail_after = NULL WHERE user_id = ?", person.id));
        self.touch_users([person.id]);
        Ok(())
    }
}

/// Which notifications to mark as read.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Which {
    /// All about one card.
    pub card_id: Option<i64>,
    /// Leave out both fields for all notifications.
    pub ids: Option<Vec<i64>>,
}

const WHICH: &str = "(?2 IS NULL OR card_id = ?2) AND (?3 IS NULL OR id IN (SELECT value FROM json_each(?3)))";

impl Which {
    fn params(&self) -> (Option<i64>, Option<String>) {
        (self.card_id, self.ids.as_ref().map(|ids| json!(ids).to_string()))
    }
}

/// Takes the mail that waits for the longest time. Two servers cannot take the same one.
pub async fn take_digest(db: &Db) -> Result<Option<Digest>> {
    #[derive(Deserialize)]
    struct Taken {
        id: i64,
        user_id: i64,
    }
    #[derive(Deserialize)]
    struct Reader {
        name: String,
        email: Option<String>,
        mail_key: String,
    }
    let take = "UPDATE notification SET mail_after = NULL WHERE mail_after IS NOT NULL AND user_id = (
        SELECT user_id FROM notification WHERE mail_after <= unixepoch() ORDER BY mail_after LIMIT 1) RETURNING id, user_id";
    let taken: Vec<Taken> = db.all(sql!(take)).await?;
    let Some(user) = taken.first().map(|row| row.user_id) else { return Ok(None) };
    let key = "UPDATE user SET mail_key = coalesce(mail_key, ?) WHERE id = ? RETURNING name, email, mail_key";
    let reader: Reader = db.one(sql!(key, crate::secret::random(), user)).await?;
    let store = Store::new(db.clone(), Actor::user(user));
    let ids: Vec<i64> = taken.iter().map(|row| row.id).collect();
    let query = format!(
        "{} AND n.user_id = ? AND n.read_at IS NULL AND n.id IN (SELECT value FROM json_each(?)) ORDER BY n.id LIMIT 50",
        store.select_notifications()
    );
    let notifications = db.all(sql!(query, user, json!(ids).to_string())).await?;
    let email = reader.email.unwrap_or_default();
    Ok(Some(Digest { name: reader.name, email, key: reader.mail_key, notifications }))
}

/// Puts a mail back that could not go out. After a day, it is not news anymore.
pub async fn retry_digest(db: &Db, digest: &Digest) -> Result<()> {
    let ids: Vec<i64> = digest.notifications.iter().map(|one| one.id).collect();
    db.run(sql!(
        "UPDATE notification SET mail_after = unixepoch() + 1800 WHERE id IN (SELECT value FROM json_each(?))
         AND unixepoch(created_at) > unixepoch() - 86400",
        json!(ids).to_string()
    ))
    .await
}

/// From nine o'clock on the day before the due date.
fn is_morning_before(now: jiff::Timestamp, zone: Option<&str>, due: &str) -> bool {
    use jiff::{civil::Date, tz::TimeZone};
    let zone = zone.and_then(|zone| TimeZone::get(zone).ok()).unwrap_or(TimeZone::UTC);
    let local = zone.to_datetime(now);
    let due = due.get(..10).and_then(|day| day.parse::<Date>().ok());
    local.hour() >= 9 && local.date().tomorrow().ok() == due
}

/// The first words of a text, on one line.
fn start_of(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = words.chars().take(300).collect();
    if short.len() < words.len() {
        short.push('…');
    }
    short
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_before_starts_in_the_morning() {
        let now = |time: &str| time.parse::<jiff::Timestamp>().unwrap();
        assert!(is_morning_before(now("2027-01-04T09:00:00Z"), None, "2027-01-05"));
        assert!(!is_morning_before(now("2027-01-04T08:59:00Z"), None, "2027-01-05"));
        assert!(is_morning_before(now("2027-01-04T08:00:00Z"), Some("Europe/Warsaw"), "2027-01-05T10:00"));
        assert!(!is_morning_before(now("2027-01-04T12:00:00Z"), None, "2027-01-06"));
        assert!(!is_morning_before(now("2027-01-04T12:00:00Z"), None, "2027-01-04"));
    }
}
