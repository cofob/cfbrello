use serde::Deserialize;
use serde_json::json;

use super::{dates::Period, mentions::card_number, *};

pub(super) const COLUMNS: &str = "c.id, c.list_id, c.title, c.start, c.due, c.done_at IS NOT NULL AS done,
  c.archived_at IS NOT NULL AS archived,
  coalesce(c.archived_at, list.archived_at, board.archived_at) AS archived_at, c.description <> '' AS has_description, c.cover_attachment_id AS cover,
  (SELECT json_group_array(json_object('id', l.id, 'name', l.name, 'color', l.color) ORDER BY l.id)
   FROM card_label cl JOIN label l ON l.id = cl.label_id WHERE cl.card_id = c.id) AS labels,
  (SELECT count(*) FROM checklist_item i JOIN checklist k ON k.id = i.checklist_id
   WHERE k.card_id = c.id AND i.done) AS checklist_done,
  (SELECT count(*) FROM checklist_item i JOIN checklist k ON k.id = i.checklist_id
   WHERE k.card_id = c.id) AS checklist_total,
  (SELECT count(*) FROM comment WHERE card_id = c.id) AS comments,
  (SELECT count(*) FROM attachment WHERE card_id = c.id) AS attachments,
  (SELECT url FROM google_import WHERE card_id = c.id AND occurrence IS NOT NULL
   AND EXISTS (SELECT 1 FROM google_account WHERE refresh_token <> '')) AS event_url,
  EXISTS (SELECT 1 FROM google_import WHERE card_id = c.id AND occurrence IS NOT NULL AND repeats) AS repeats,
  list.name AS list, list.board_id, board.name AS board";
pub(super) const TABLES: &str =
    "FROM card c JOIN list ON list.id = c.list_id LEFT JOIN board ON board.id = list.board_id";
/// Neither the card nor its list nor its board is in the archive.
pub(super) const VISIBLE: &str = "c.archived_at IS NULL AND list.archived_at IS NULL AND board.archived_at IS NULL";

/// The order of the cards in their list.
pub(super) const ORDER: &str = "CASE list.sort_cards WHEN 'oldest' THEN c.created_at END,
  CASE list.sort_cards WHEN 'newest' THEN c.created_at END DESC, CASE list.sort_cards WHEN 'newest' THEN c.id END DESC,
  CASE list.sort_cards WHEN 'due' THEN c.due IS NULL END, CASE list.sort_cards WHEN 'due' THEN c.due END,
  CASE WHEN list.sort_cards IN ('manual', 'due') THEN c.position END, c.id";

/// The fields of a card that only its own page shows.
#[derive(Deserialize)]
struct Texts {
    description: String,
    created_at: String,
    updated_at: String,
}

#[derive(Deserialize)]
struct Place {
    card_id: i64,
    board_id: Option<i64>,
}

/// Turns user text into an FTS5 query in which every word is a prefix.
fn fts_query(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{word}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn labels() -> Statement {
    sql!("SELECT id, name, color FROM label ORDER BY id")
}

impl Store {
    pub async fn located_card(&self, id: i64) -> Result<LocatedCard> {
        self.db.one(sql!(format!("SELECT {COLUMNS} {TABLES} WHERE c.id = ?"), id)).await
    }

    pub(super) async fn cards_of(&self, list: i64) -> Result<Vec<Card>> {
        let order = format!("WHERE c.list_id = ? AND c.archived_at IS NULL ORDER BY {ORDER}");
        self.db.all(sql!(format!("SELECT {COLUMNS} {TABLES} {order}"), list)).await
    }

    pub(super) async fn cards_of_board(&self, board: i64) -> Result<Vec<Card>> {
        let order = format!("ORDER BY {ORDER}");
        self.db
            .all(sql!(
                format!("SELECT {COLUMNS} {TABLES} WHERE list.board_id = ? AND c.archived_at IS NULL {order}"),
                board
            ))
            .await
    }

    pub async fn archived_cards(&self) -> Result<Vec<LocatedCard>> {
        let order = "WHERE c.archived_at IS NOT NULL ORDER BY c.archived_at DESC, c.id DESC LIMIT 500";
        self.db.all(sql!(format!("SELECT {COLUMNS} {TABLES} {order}"))).await
    }

    /// One page of the archive. With a board or a list, also the cards that are there because their list or board is.
    pub async fn archive_page(&self, filter: &ArchiveFilter) -> Result<ArchivePage> {
        const PAGE: usize = 50;
        let words = filter.q.as_deref().filter(|text| !text.trim().is_empty()).map(fts_query);
        if words.as_ref().is_some_and(String::is_empty) {
            return Ok(ArchivePage { cards: Vec::new(), more: false });
        }
        let state =
            if filter.board.is_some() || filter.list.is_some() { "archived_at IS NOT NULL" } else { "archived" };
        let text =
            if words.is_some() { "AND c.id IN (SELECT rowid FROM card_fts WHERE card_fts MATCH ?5)" } else { "" };
        let query = format!(
            "SELECT * FROM (SELECT {COLUMNS} {TABLES}
               WHERE (?1 IS NULL OR list.board_id = ?1) AND (?2 IS NULL OR c.list_id = ?2) {text})
             WHERE {state} ORDER BY archived_at DESC, id DESC LIMIT ?3 OFFSET ?4"
        );
        let mut statement = sql!(query, filter.board, filter.list, PAGE + 1, filter.offset.max(0));
        statement.params.extend(words.map(Into::into));
        let mut cards: Vec<LocatedCard> = self.db.all(statement).await?;
        let more = cards.len() > PAGE;
        cards.truncate(PAGE);
        Ok(ArchivePage { cards, more })
    }

    /// Cards that are in their list for longer than the list wants.
    pub async fn expired_cards(&self) -> Result<Vec<LocatedCard>> {
        // A long transaction could fail on Cloudflare. The next run takes the others.
        let query = format!(
            "SELECT {COLUMNS} {TABLES} WHERE {VISIBLE} AND list.archive_after_days IS NOT NULL AND c.listed_at <=
             strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-' || list.archive_after_days || ' days') ORDER BY c.id LIMIT 100"
        );
        self.db.all(sql!(query)).await
    }

    pub async fn archive_expired(&self) -> Result<()> {
        for LocatedCard { card, list, board_id, .. } in self.expired_cards().await? {
            self.set_archived("card", card.id, true);
            self.log_card(card.id, board_id, "archived", json!({ "rule": list }));
        }
        Ok(())
    }

    /// Cards that are due from `from` to `to`, or that have a part of their period there. Both days are included.
    pub async fn due_cards(
        &self,
        from: Option<&str>,
        to: Option<&str>,
        include_done: bool,
    ) -> Result<Vec<LocatedCard>> {
        let query = format!(
            "SELECT {COLUMNS} {TABLES} WHERE {VISIBLE} AND c.due IS NOT NULL AND (?1 IS NULL OR date(c.due) >= date(?1))
             AND (?2 IS NULL OR date(coalesce(c.start, c.due)) <= date(?2)) AND (?3 OR c.done_at IS NULL) ORDER BY c.due, c.id LIMIT 1000"
        );
        self.db.all(sql!(query, from, to, include_done)).await
    }

    /// Cards with these words. A number also finds the card with this ID, and an empty text the last changed cards.
    pub async fn search(&self, text: &str) -> Result<Vec<SearchHit>> {
        let query = Some(text.to_owned()).filter(|text| !text.trim().is_empty());
        let mut hits = self.find_cards(&CardFilter { query, ..Default::default() }).await?;
        if let Some(id) = card_number(text)
            && let Some(card) = self.located_cards(&[id]).await?.pop()
        {
            hits.retain(|hit| hit.card.card.id != id);
            hits.insert(0, SearchHit { snippet: card.card.title.clone(), card });
        }
        Ok(hits)
    }

    /// Cards that match all parts of the filter.
    pub async fn find_cards(&self, filter: &CardFilter) -> Result<Vec<SearchHit>> {
        let words = filter.query.as_deref().map(fts_query);
        if words.as_ref().is_some_and(String::is_empty) {
            return Ok(Vec::new());
        }
        let state = if filter.archived { "c.archived_at IS NOT NULL" } else { VISIBLE };
        let (snippet, join, text, order) = match words {
            Some(_) => (
                "snippet(card_fts, -1, '', '', '…', 16)",
                "JOIN card_fts ON card_fts.rowid = c.id",
                "AND card_fts MATCH ?8",
                "bm25(card_fts, 10, 2, 1)",
            ),
            None => ("''", "", "", "c.updated_at DESC, c.id DESC"),
        };
        let query = format!(
            "SELECT {COLUMNS}, {snippet} AS snippet {TABLES} {join} WHERE {state}
             AND (?1 IS NULL OR list.board_id = ?1) AND (?2 IS NULL OR c.list_id = ?2)
             AND (?3 IS NULL OR EXISTS (SELECT 1 FROM card_label WHERE card_id = c.id AND label_id = ?3))
             AND (?4 IS NULL OR (c.done_at IS NOT NULL) = ?4)
             AND (?5 IS NULL OR date(c.due) >= date(?5)) AND (?6 IS NULL OR date(c.due) <= date(?6))
             {text} ORDER BY {order} LIMIT ?7"
        );
        let mut statement = sql!(
            query,
            filter.board_id,
            filter.list_id,
            filter.label_id,
            filter.done,
            filter.due_from,
            filter.due_to,
            filter.limit.unwrap_or(50).clamp(1, 200)
        );
        statement.params.extend(words.map(Into::into));
        self.db.all(statement).await
    }

    /// Cards in the order of the IDs.
    pub async fn located_cards(&self, ids: &[i64]) -> Result<Vec<LocatedCard>> {
        let query = format!("SELECT {COLUMNS} {TABLES} JOIN json_each(?) AS o ON o.value = c.id ORDER BY o.key");
        self.db.all(sql!(query, json!(ids).to_string())).await
    }

    /// Copies a card to a list, with its description, due date, labels, and checklists. The copy is open.
    pub async fn copy_card(&self, id: i64, list: Option<i64>, title: Option<&str>) -> Result<i64> {
        let old = self.located_card(id).await?;
        let list = self.list(list.unwrap_or(old.card.list_id)).await?;
        let copy = self.copy_rows(id, list.id, title.map(name).transpose()?).await?;
        self.log_card(copy, list.board_id, "created", json!({ "list": list.name, "copy_of": old.card.title }));
        self.apply_rules(copy, false, &list);
        Ok(copy)
    }

    pub(super) async fn copy_rows(&self, card: i64, list: i64, title: Option<&str>) -> Result<i64> {
        let copy = self.next_id("card").await?;
        self.write(sql!(
            format!(
                "INSERT INTO card (id, list_id, title, description, start, due, position)
                 SELECT ?1, ?2, coalesce(?3, title), description, start, due, {} FROM card WHERE id = ?4",
                end_of("card", "list_id = ?2")
            ),
            copy,
            list,
            title,
            card
        ));
        self.write(sql!(
            "INSERT INTO card_label (card_id, label_id) SELECT ?, label_id FROM card_label WHERE card_id = ?",
            copy,
            card
        ));
        self.write(sql!(
            "INSERT INTO checklist (card_id, name) SELECT ?, name FROM checklist WHERE card_id = ? ORDER BY id",
            copy,
            card
        ));
        // The checklists of both cards have the same order.
        self.write(sql!(
            "INSERT INTO checklist_item (checklist_id, text, position)
             SELECT new.id, i.text, i.position FROM checklist_item i
             JOIN (SELECT id, row_number() OVER (ORDER BY id) AS place FROM checklist WHERE card_id = ?) old
               ON old.id = i.checklist_id
             JOIN (SELECT id, row_number() OVER (ORDER BY id) AS place FROM checklist WHERE card_id = ?) new
               ON new.place = old.place
             ORDER BY i.id",
            card,
            copy
        ));
        Ok(copy)
    }

    pub async fn card(&self, id: i64) -> Result<CardDetails> {
        let card = self.located_card(id).await?;
        let texts: Texts =
            self.db.one(sql!("SELECT description, created_at, updated_at FROM card WHERE id = ?", id)).await?;
        // The comments are in the discussion.
        let history = "SELECT id, actor, kind, data, created_at FROM activity WHERE card_id = ?
             AND kind NOT IN ('commented', 'comment_edited') ORDER BY id DESC LIMIT 100";
        Ok(CardDetails {
            card,
            description: texts.description,
            created_at: texts.created_at,
            updated_at: texts.updated_at,
            checklists: self.checklists(id).await?,
            files: self.attachments(id).await?,
            discussion: self.db.all(sql!("SELECT * FROM comment WHERE card_id = ? ORDER BY id", id)).await?,
            mentioned_in: self.mentioned_in(id).await?,
            history: self.db.all(sql!(history, id)).await?,
        })
    }

    /// Returns the ID of the new card.
    pub async fn create_card(&self, new: &NewCard) -> Result<i64> {
        let mut list = self.list(new.list_id).await?;
        let title = name(&new.title)?;
        let period = Period::default().change(new.fields.start.as_deref(), new.fields.due.as_deref())?;
        if let Some(better) = self.list_for(&list, &period).await? {
            list = better;
        }
        let id = self.next_id("card").await?;
        self.write(sql!(
            format!(
                "INSERT INTO card (id, list_id, title, position) VALUES (?1, ?2, ?3, {})",
                end_of("card", "list_id = ?2")
            ),
            id,
            list.id,
            title
        ));
        if new.top {
            // The manual order also has a first card while the list is sorted.
            let first = "SELECT id FROM card WHERE list_id = ? AND archived_at IS NULL ORDER BY position, id LIMIT 1";
            let first = self.db.optional::<Id>(sql!(first, list.id)).await?.map(|card| card.id);
            self.reorder("card", "list_id", Some(list.id), &[id], first).await?;
        }
        if let Some(description) = &new.fields.description {
            self.write(sql!("UPDATE card SET description = ? WHERE id = ?", description, id));
        }
        if period.due.is_some() {
            self.write(sql!("UPDATE card SET start = ?, due = ? WHERE id = ?", period.start, period.due, id));
        }
        if let Some(labels) = &new.fields.label_ids {
            self.set_labels(id, labels);
        }
        self.log_card(id, list.board_id, "created", json!({ "list": list.name }));
        self.apply_rules(id, false, &list);
        Ok(id)
    }

    pub(super) fn set_labels(&self, card: i64, labels: &[i64]) {
        let labels = json!(labels).to_string();
        self.write(sql!("DELETE FROM card_label WHERE card_id = ?", card));
        self.write(sql!(
            "INSERT INTO card_label (card_id, label_id) SELECT DISTINCT ?, value FROM json_each(?)",
            card,
            labels
        ));
    }

    pub async fn update_card(&self, id: i64, patch: &CardPatch) -> Result<()> {
        let old = self.located_card(id).await?.card;
        let period = Period::of(&old);
        if old.event_url.is_some()
            && (patch.title.as_ref().is_some_and(|title| title.trim() != old.title)
                || period.change(patch.start.as_deref(), patch.due.as_deref())? != period)
        {
            return bad("This card shows an event. Change its title and dates in Google Calendar.");
        }
        self.edit_card(id, patch).await
    }

    /// Also changes what only Google can change.
    pub(super) async fn edit_card(&self, id: i64, patch: &CardPatch) -> Result<()> {
        let LocatedCard { card: old, board_id: board, list: from, .. } = self.located_card(id).await?;
        self.touch_card(id, board);
        if let Some(title) = &patch.title {
            let title = name(title)?;
            if title != old.title {
                self.write(sql!("UPDATE card SET title = ? WHERE id = ?", title, id));
                self.log_card(id, board, "renamed", json!({ "from": old.title, "to": title }));
            }
        }
        if let Some(description) = &patch.description {
            let texts: Texts =
                self.db.one(sql!("SELECT description, created_at, updated_at FROM card WHERE id = ?", id)).await?;
            if texts.description != *description {
                self.write(sql!("UPDATE card SET description = ? WHERE id = ?", description, id));
                self.log_card(id, board, "described", json!({}));
            }
        }
        let period = Period::of(&old).change(patch.start.as_deref(), patch.due.as_deref())?;
        if period != Period::of(&old) {
            self.write(sql!("UPDATE card SET start = ?, due = ? WHERE id = ?", period.start, period.due, id));
            let data = json!({ "from": old.due, "to": period.due, "start": period.start });
            self.log_card(id, board, "due_changed", data);
            if !patch.done.unwrap_or(old.done)
                && !patch.archived.unwrap_or(old.archived)
                && let Some(list) = self.list_for(&self.list(old.list_id).await?, &period).await?
            {
                self.move_by_rule(id, &from, false, &list).await?;
            }
        }
        if let Some(labels) = &patch.label_ids {
            self.set_labels(id, labels);
            let known = self.labels().await?;
            let names = |ids: &[i64]| {
                let labels = known.iter().filter(|label| ids.contains(&label.id));
                labels.map(|label| label.name.as_str()).collect::<Vec<_>>().join(", ")
            };
            let from: Vec<i64> = old.labels.iter().map(|label| label.id).collect();
            if from.iter().any(|id| !labels.contains(id)) || labels.iter().any(|id| !from.contains(id)) {
                self.log_card(id, board, "labels_changed", json!({ "from": names(&from), "to": names(labels) }));
            }
        }
        if let Some(done) = patch.done.filter(|&done| done != old.done) {
            self.set_done(id, board, done, None);
            let archived = patch.archived.unwrap_or(old.archived);
            if done
                && !archived
                && let Some(list) = self.collector(board).await?
                && list.id != old.list_id
            {
                self.move_by_rule(id, &from, true, &list).await?;
            }
        }
        if let Some(cover) = patch.cover {
            if cover != 0 && self.attachment(cover).await?.card_id != id {
                return bad("The cover must be an attachment of this card");
            }
            self.write(sql!("UPDATE card SET cover_attachment_id = nullif(?, 0) WHERE id = ?", cover, id));
        }
        if let Some(archived) = patch.archived.filter(|&archived| archived != old.archived) {
            self.set_archived("card", id, archived);
            if !archived {
                self.reorder("card", "list_id", Some(old.list_id), &[id], None).await?;
            }
            self.log_card(id, board, if archived { "archived" } else { "restored" }, json!({}));
        }
        Ok(())
    }

    /// Moves a card before another card, or to the end of the list.
    pub async fn move_card(&self, id: i64, list_id: i64, before: Option<i64>) -> Result<()> {
        self.move_cards(&[id], list_id, before).await
    }

    /// Moves cards before another card, or to the end of the list. They stay in the given order.
    pub async fn move_cards(&self, ids: &[i64], list_id: i64, before: Option<i64>) -> Result<()> {
        let list = self.list(list_id).await?;
        let cards = self.located_cards(ids).await?;
        if let Some(id) = ids.iter().find(|&&id| !cards.iter().any(|card| card.card.id == id)) {
            return if ids.len() == 1 { Err(Error::NotFound) } else { bad(format!("There is no card {id}")) };
        }
        for id in ids {
            self.write(sql!("UPDATE card SET list_id = ? WHERE id = ?", list_id, id));
        }
        self.reorder("card", "list_id", Some(list_id), ids, before).await?;
        for old in cards {
            let id = old.card.id;
            self.touch_board(old.board_id);
            if old.card.list_id == list_id {
                self.touch_card(id, list.board_id);
            } else {
                self.log_card(id, list.board_id, "moved", json!({ "from": old.list, "to": list.name }));
                self.apply_rules(id, old.card.done, &list);
            }
        }
        Ok(())
    }

    /// Moves a card to the end of a list that wants it. `from` is the name of its list.
    pub(super) async fn move_by_rule(&self, id: i64, from: &str, done: bool, list: &List) -> Result<()> {
        self.write(sql!("UPDATE card SET list_id = ? WHERE id = ?", list.id, id));
        self.reorder("card", "list_id", Some(list.id), &[id], None).await?;
        self.log_card(id, list.board_id, "moved", json!({ "from": from, "to": list.name, "rule": list.name }));
        self.apply_rules(id, done, list);
        Ok(())
    }

    /// Does what a list wants for a card that comes into it. One rule never starts another one.
    fn apply_rules(&self, card: i64, done: bool, list: &List) {
        if let Some(label) = list.add_label_id {
            self.write(sql!("INSERT OR IGNORE INTO card_label (card_id, label_id) VALUES (?, ?)", card, label));
        }
        let wanted = match list.mark_cards {
            Mark::Keep => done,
            Mark::Done => true,
            Mark::Open => false,
        };
        if wanted != done {
            self.set_done(card, list.board_id, wanted, Some(&list.name));
        }
    }

    /// `rule` is the list whose rule made the change.
    fn set_done(&self, card: i64, board: Option<i64>, done: bool, rule: Option<&str>) {
        let time = if done { NOW } else { "NULL" };
        self.write(sql!(format!("UPDATE card SET done_at = {time} WHERE id = ?"), card));
        self.log_card(card, board, if done { "done" } else { "reopened" }, json!({ "rule": rule }));
    }

    /// Deletes a card from the archive.
    pub async fn delete_card(&self, id: i64) -> Result<()> {
        let card = self.located_card(id).await?;
        self.touch_card(id, card.board_id);
        self.delete_archived("card", id, card.card.archived)?;
        // The history of the card goes away with it.
        self.log_board(card.board_id, "card_deleted", json!({ "card": card.card.title, "list": card.list }));
        Ok(())
    }

    pub async fn labels(&self) -> Result<Vec<Label>> {
        self.db.all(labels()).await
    }

    pub async fn label(&self, id: i64) -> Result<Label> {
        self.db.one(sql!("SELECT id, name, color FROM label WHERE id = ?", id)).await
    }

    /// Creates a label, or changes an existing one.
    pub async fn save_label(&self, id: Option<i64>, label: &str, color: Color) -> Result<Label> {
        let name = name(label)?;
        let id = match id {
            Some(id) => {
                self.db.one::<Id>(sql!("SELECT id FROM label WHERE id = ?", id)).await?;
                self.write(sql!("UPDATE label SET name = ?, color = ? WHERE id = ?", name, color, id));
                id
            }
            None => {
                let id = self.next_id("label").await?;
                self.write(sql!("INSERT INTO label (id, name, color) VALUES (?, ?, ?)", id, name, color));
                id
            }
        };
        self.touch_label_boards(id).await?;
        Ok(Label { id, name: name.to_owned(), color })
    }

    pub async fn delete_label(&self, id: i64) -> Result<()> {
        self.touch_label_boards(id).await?;
        self.write(sql!("DELETE FROM label WHERE id = ?", id));
        Ok(())
    }

    async fn touch_label_boards(&self, label: i64) -> Result<()> {
        // The Inbox is always on the screen, so its event also reloads the labels.
        self.touch_board(None);
        let query = "SELECT DISTINCT card_id, board_id FROM card_label JOIN card ON card.id = card_id
            JOIN list ON list.id = list_id WHERE label_id = ?";
        for place in self.db.all::<Place>(sql!(query, label)).await? {
            self.touch_board(place.board_id);
        }
        Ok(())
    }

    /// Returns the ID of the new comment.
    pub async fn add_comment(&self, card: i64, body: &str) -> Result<i64> {
        let body = comment_text(body)?;
        let board = self.located_card(card).await?.board_id;
        let id = self.next_id("comment").await?;
        self.write(sql!(
            "INSERT INTO comment (id, card_id, body, actor) VALUES (?, ?, ?, ?)",
            id,
            card,
            body,
            &*self.actor.name
        ));
        self.log_card(card, board, "commented", json!({ "comment_id": id }));
        Ok(id)
    }

    pub async fn update_comment(&self, id: i64, body: &str) -> Result<()> {
        let body = comment_text(body)?;
        let place = self.place_of_comment(id).await?;
        self.write(sql!(format!("UPDATE comment SET body = ?, edited_at = {NOW} WHERE id = ?"), body, id));
        self.log_card(place.card_id, place.board_id, "comment_edited", json!({ "comment_id": id }));
        Ok(())
    }

    pub async fn delete_comment(&self, id: i64) -> Result<()> {
        let place = self.place_of_comment(id).await?;
        self.write(sql!("DELETE FROM comment WHERE id = ?", id));
        // The next comment can get the same ID.
        self.write(sql!(
            "DELETE FROM activity WHERE card_id = ? AND kind IN ('commented', 'comment_edited')
             AND data ->> 'comment_id' = ?",
            place.card_id,
            id
        ));
        self.touch_card(place.card_id, place.board_id);
        Ok(())
    }

    pub async fn comment(&self, id: i64) -> Result<Comment> {
        self.db.one(sql!("SELECT * FROM comment WHERE id = ?", id)).await
    }

    async fn place_of_comment(&self, id: i64) -> Result<Place> {
        let query = "SELECT card_id, board_id FROM comment JOIN card ON card.id = card_id
            JOIN list ON list.id = list_id WHERE comment.id = ?";
        self.db.one(sql!(query, id)).await
    }
}

fn comment_text(body: &str) -> Result<&str> {
    match body.trim() {
        "" => bad("The comment is empty"),
        body => Ok(body),
    }
}
