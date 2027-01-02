use super::*;

/// Changes with their places, as the viewer sees them.
fn events(viewer: Viewer) -> String {
    format!(
        "SELECT {}, a.kind, a.data, a.created_at, a.card_id, c.title AS card,
           coalesce(a.board_id, list.board_id) AS board_id, b.name AS board, m.body AS comment, a.revision, a.id
         FROM activity a LEFT JOIN card c ON c.id = a.card_id LEFT JOIN list ON list.id = c.list_id
         LEFT JOIN board b ON b.id = coalesce(a.board_id, list.board_id)
         LEFT JOIN comment m ON a.kind IN ('commented', 'comment_edited') AND m.id = a.data ->> 'comment_id'",
        viewer.author("a")
    )
}

/// The condition for these changes. Some have no place anymore, and only the person who made them sees them.
fn seen(viewer: Viewer) -> String {
    let own = match viewer {
        Viewer::User(id) => format!("OR (a.board_id IS NULL AND a.card_id IS NULL AND a.user_id = {id})"),
        _ => String::new(),
    };
    format!("({} OR a.board_id IN {} {own})", viewer.sees(), viewer.boards())
}

/// An event and its place in the order of all events.
#[derive(Deserialize)]
struct Placed {
    revision: i64,
    id: i64,
    #[serde(flatten)]
    event: Event,
}

/// What a connection did not see yet, the oldest first.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Updates {
    pub changes: Vec<Event>,
    /// There are newer changes. The next call returns them.
    pub more: bool,
}

/// The time in the format of the database.
fn utc(time: &str) -> Result<String> {
    match time.parse::<jiff::Timestamp>() {
        Ok(time) => Ok(time.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()),
        Err(_) => bad("The time must have a zone, for example 2027-01-31T09:00:00Z"),
    }
}

impl Store {
    /// The newest changes, newest first. Changes of deleted cards and boards are not there anymore.
    pub async fn events(&self, since: Option<&str>, board: Option<i64>, limit: Option<i64>) -> Result<Vec<Event>> {
        let since = since.map(utc).transpose()?;
        let query = format!(
            "{} WHERE (?1 IS NULL OR a.created_at >= ?1) AND (?2 IS NULL OR b.id = ?2) AND {} ORDER BY a.id DESC LIMIT ?3",
            events(self.viewer()),
            seen(self.viewer())
        );
        self.db.all(sql!(query, since, board, limit.unwrap_or(100).clamp(1, 500))).await
    }

    /// Changes that others made after the last call for this grant, or since a time. The next call continues after them.
    pub async fn read_updates(&self, grant: i64, since: Option<&str>, limit: Option<i64>) -> Result<Updates> {
        #[derive(Deserialize)]
        struct Seen {
            seen_revision: Option<i64>,
            seen_id: Option<i64>,
            last: i64,
        }
        let since = since.map(utc).transpose()?;
        let limit = limit.unwrap_or(100).clamp(1, 500) as usize;
        let events = format!(
            "{} JOIN oauth_grant g ON g.id = ?1 WHERE a.grant_id IS NOT ?1 AND CASE
               WHEN ?2 IS NOT NULL THEN a.created_at >= ?2
               WHEN g.seen_revision IS NULL THEN a.created_at >= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-7 days')
               ELSE a.revision > g.seen_revision OR (a.revision = g.seen_revision AND a.id > g.seen_id) END
             AND {} ORDER BY a.revision, a.id LIMIT ?3",
            events(self.viewer()),
            seen(self.viewer())
        );
        let last = "SELECT seen_revision, seen_id, (SELECT coalesce(max(revision), 0) FROM change) AS last
            FROM oauth_grant WHERE id = ?";
        // Both reads are one transaction, so no change can come between them.
        let mut answers =
            self.db.batch(vec![sql!(last, grant), sql!(events, grant, since, limit + 1)]).await?.into_iter();
        let seen: Seen = rows(answers.next().unwrap_or_default())?.pop().ok_or(Error::NotFound)?;
        let mut found: Vec<Placed> = rows(answers.next().unwrap_or_default())?;
        let more = found.len() > limit;
        found.truncate(limit);
        let next = match found.last() {
            Some(event) if more => (event.revision, event.id),
            _ => (seen.last + 1, 0),
        };
        // A frozen server cannot move the position, so the next call returns the same changes.
        if (seen.seen_revision, seen.seen_id) != (Some(next.0), Some(next.1)) && !self.db.is_read_only() {
            let save = "UPDATE oauth_grant SET seen_revision = ?, seen_id = ? WHERE id = ?";
            self.db.run(sql!(save, next.0, next.1, grant)).await?;
        }
        Ok(Updates { changes: found.into_iter().map(|found| found.event).collect(), more })
    }
}
