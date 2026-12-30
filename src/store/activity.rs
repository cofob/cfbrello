use super::*;

impl Store {
    /// The newest changes, newest first. Changes of deleted cards and boards are not there anymore.
    pub async fn events(&self, since: Option<&str>, board: Option<i64>, limit: Option<i64>) -> Result<Vec<Event>> {
        let since = match since.map(str::parse::<jiff::Timestamp>) {
            Some(Ok(time)) => Some(time.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()),
            Some(Err(_)) => return bad("The time must have a zone, for example 2027-01-31T09:00:00Z"),
            None => None,
        };
        let query = "SELECT a.actor, a.kind, a.data, a.created_at, a.card_id, c.title AS card,
               coalesce(a.board_id, l.board_id) AS board_id, b.name AS board
             FROM activity a LEFT JOIN card c ON c.id = a.card_id LEFT JOIN list l ON l.id = c.list_id
             LEFT JOIN board b ON b.id = coalesce(a.board_id, l.board_id)
             WHERE (?1 IS NULL OR a.created_at >= ?1) AND (?2 IS NULL OR b.id = ?2) ORDER BY a.id DESC LIMIT ?3";
        self.db.all(sql!(query, since, board, limit.unwrap_or(100).clamp(1, 500))).await
    }
}
