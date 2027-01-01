use serde::Deserialize;
use serde_json::json;

use super::{dates::Period, mentions::card_number, *};

/// The columns of a card with its place, as the viewer sees them.
pub(super) fn columns(viewer: Viewer) -> String {
    let person = access::person_json("p");
    // The address of an event is only for the person who has the calendar.
    let mine = match viewer {
        Viewer::User(id) => format!("e.user_id = {id}"),
        _ => "false".into(),
    };
    let event = "FROM google_event e JOIN google_user g ON g.user_id = e.user_id AND g.refresh_token <> ''
       WHERE e.card_id = c.id AND e.occurrence IS NOT NULL";
    format!(
        "c.id, CASE WHEN list.owner_id IS NULL THEN c.list_id ELSE -c.list_id END AS list_id, c.title, c.start, c.due,
  c.done_at IS NOT NULL AS done, c.archived_at IS NOT NULL AS archived,
  coalesce(c.archived_at, list.archived_at, board.archived_at) AS archived_at, c.description <> '' AS has_description, c.cover_attachment_id AS cover,
  (SELECT json_group_array(json_object('id', l.id, 'name', l.name, 'color', l.color, 'team_id', l.team_id) ORDER BY l.id)
   FROM card_label cl JOIN label l ON l.id = cl.label_id WHERE cl.card_id = c.id) AS labels,
  (SELECT json_group_array({person} ORDER BY p.name, p.id)
   FROM card_assignee ca JOIN user p ON p.id = ca.user_id WHERE ca.card_id = c.id) AS assignees,
  (SELECT count(*) FROM checklist_item i JOIN checklist k ON k.id = i.checklist_id
   WHERE k.card_id = c.id AND i.done) AS checklist_done,
  (SELECT count(*) FROM checklist_item i JOIN checklist k ON k.id = i.checklist_id
   WHERE k.card_id = c.id) AS checklist_total,
  (SELECT count(*) FROM comment WHERE card_id = c.id) AS comments,
  (SELECT count(*) FROM attachment WHERE card_id = c.id AND comment_id IS NULL) AS attachments,
  (SELECT e.url {event} AND {mine}) AS event_url,
  EXISTS (SELECT 1 {event}) AS from_event,
  EXISTS (SELECT 1 FROM google_event e WHERE e.card_id = c.id AND e.occurrence IS NOT NULL AND e.repeats) AS repeats,
  list.name AS list, list.board_id, board.name AS board"
    )
}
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

/// The own labels, and those of the teams whose boards the viewer sees.
pub(super) fn labels(viewer: Viewer) -> Statement {
    let seen = match viewer {
        Viewer::User(id) => format!(
            "owner_id = {id} OR team_id IN (SELECT team_id FROM team_member WHERE user_id = {id})
             OR team_id IN (SELECT team_id FROM board WHERE id IN {})",
            viewer.boards()
        ),
        Viewer::System => "true".into(),
        Viewer::Public(_) => "false".into(),
    };
    sql!(format!("SELECT id, name, color, team_id FROM label WHERE {seen} ORDER BY id"))
}

impl Store {
    /// Cards that the viewer sees, as the start of a query that continues with `AND`.
    fn select_cards(&self) -> String {
        format!("SELECT {} {TABLES} WHERE {}", columns(self.viewer()), self.viewer().sees())
    }

    pub async fn located_card(&self, id: i64) -> Result<LocatedCard> {
        self.db.one(sql!(format!("{} AND c.id = ?", self.select_cards()), id)).await
    }

    /// A card that the viewer can change.
    pub(super) async fn own_card(&self, id: i64, role: Role) -> Result<LocatedCard> {
        let card = self.located_card(id).await?;
        self.require(card.board_id, role).await?;
        Ok(card)
    }

    /// Before an upload: the person can add a file to the card.
    pub async fn check_card(&self, id: i64) -> Result<()> {
        self.own_card(id, Role::Editor).await.map(drop)
    }

    /// Before an upload: the comment belongs to this person. Returns its card.
    pub async fn check_comment(&self, id: i64) -> Result<i64> {
        let place = self.place_of_comment(id).await?;
        self.require(place.board_id, Role::Commenter).await?;
        self.check_author(&self.comment(id).await?)?;
        Ok(place.card_id)
    }

    fn check_author(&self, comment: &Comment) -> Result<()> {
        // An agent changes only what it wrote, and not the words of the person.
        let other_agent = self.actor.grant.is_some() && comment.actor != *self.actor.name;
        if comment.author.as_ref().map(|author| author.id) != self.actor.id() || other_agent {
            return Err(Error::Forbidden("You can change only your own comments"));
        }
        Ok(())
    }

    /// For everybody on the internet, the archive is not there.
    pub async fn check_visible(&self, id: i64) -> Result<()> {
        let query = format!("SELECT c.id {TABLES} WHERE {VISIBLE} AND {} AND c.id = ?", self.viewer().sees());
        self.db.one::<Id>(sql!(query, id)).await.map(drop)
    }

    /// The covers of all cards that the viewer sees.
    pub async fn covers(&self) -> Result<Vec<Attachment>> {
        let query = format!(
            "SELECT * FROM attachment WHERE id IN (SELECT c.cover_attachment_id {TABLES} WHERE {VISIBLE} AND {})",
            self.viewer().sees()
        );
        self.db.all(sql!(query)).await
    }

    pub(super) async fn cards_of(&self, list: i64) -> Result<Vec<Card>> {
        let list = self.viewer().is_list("c.list_id", list);
        let cards = self.select_cards();
        self.db.all(sql!(format!("{cards} AND {list} AND c.archived_at IS NULL ORDER BY {ORDER}"))).await
    }

    pub(super) async fn cards_of_board(&self, board: i64) -> Result<Vec<Card>> {
        let cards = self.select_cards();
        let query = format!("{cards} AND list.board_id = ? AND c.archived_at IS NULL ORDER BY {ORDER}");
        self.db.all(sql!(query, board)).await
    }

    pub async fn archived_cards(&self) -> Result<Vec<LocatedCard>> {
        let order = "AND c.archived_at IS NOT NULL ORDER BY c.archived_at DESC, c.id DESC LIMIT 500";
        self.db.all(sql!(format!("{} {order}", self.select_cards()))).await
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
            if words.is_some() { "AND c.id IN (SELECT rowid FROM card_fts WHERE card_fts MATCH ?4)" } else { "" };
        let list = filter.list.map_or("true".into(), |list| self.viewer().is_list("c.list_id", list));
        let query = format!(
            "SELECT * FROM ({} AND (?1 IS NULL OR list.board_id = ?1) AND {list} {text})
             WHERE {state} ORDER BY archived_at DESC, id DESC LIMIT ?2 OFFSET ?3",
            self.select_cards()
        );
        let mut statement = sql!(query, filter.board, PAGE + 1, filter.offset.max(0));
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
            "{} AND {VISIBLE} AND list.archive_after_days IS NOT NULL AND c.listed_at <=
             strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-' || list.archive_after_days || ' days') ORDER BY c.id LIMIT 100",
            self.select_cards()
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
        only_own: bool,
    ) -> Result<Vec<LocatedCard>> {
        // Cards of the Inbox and of own boards, and those of teams that this person works on.
        let own = match self.viewer() {
            Viewer::User(id) if only_own => format!(
                "AND (board.team_id IS NULL OR c.id IN (SELECT card_id FROM card_assignee WHERE user_id = {id}))"
            ),
            _ => String::new(),
        };
        let query = format!(
            "{} AND {VISIBLE} AND c.due IS NOT NULL AND (?1 IS NULL OR date(c.due) >= date(?1))
             AND (?2 IS NULL OR date(coalesce(c.start, c.due)) <= date(?2)) AND (?3 OR c.done_at IS NULL) {own}
             ORDER BY c.due, c.id LIMIT 1000",
            self.select_cards()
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
        let list = filter.list_id.map_or("true".into(), |list| self.viewer().is_list("c.list_id", list));
        let query = format!(
            "SELECT {}, {snippet} AS snippet {TABLES} {join} WHERE {} AND {state} AND {list}
             AND (?1 IS NULL OR list.board_id = ?1)
             AND (?2 IS NULL OR EXISTS (SELECT 1 FROM card_assignee WHERE card_id = c.id AND user_id = ?2))
             AND (?3 IS NULL OR EXISTS (SELECT 1 FROM card_label WHERE card_id = c.id AND label_id = ?3))
             AND (?4 IS NULL OR (c.done_at IS NOT NULL) = ?4)
             AND (?5 IS NULL OR date(c.due) >= date(?5)) AND (?6 IS NULL OR date(c.due) <= date(?6))
             {text} ORDER BY {order} LIMIT ?7",
            columns(self.viewer()),
            self.viewer().sees()
        );
        let mut statement = sql!(
            query,
            filter.board_id,
            filter.assignee_id,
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
        let query = format!(
            "SELECT {} {TABLES} JOIN json_each(?) AS o ON o.value = c.id WHERE {} ORDER BY o.key",
            columns(self.viewer()),
            self.viewer().sees()
        );
        self.db.all(sql!(query, json!(ids).to_string())).await
    }

    /// Copies a card to a list, with its description, due date, labels, and checklists. The copy is open.
    pub async fn copy_card(&self, id: i64, list: Option<i64>, title: Option<&str>) -> Result<i64> {
        let old = self.located_card(id).await?;
        let list = self.list(list.unwrap_or(old.card.list_id.get())).await?;
        self.require(list.board_id, Role::Editor).await?;
        let copy = self.copy_rows(id, list.id.get(), title.map(name).transpose()?).await?;
        let scope = self.scope(list.board_id).await?;
        if scope != self.scope(old.board_id).await? {
            self.adapt_cards(&[copy], list.board_id, scope).await?;
        }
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
        let board = card.board_id;
        let texts: Texts =
            self.db.one(sql!("SELECT description, created_at, updated_at FROM card WHERE id = ?", id)).await?;
        // The comments are in the discussion.
        let history = format!(
            "SELECT id, {}, kind, data, created_at FROM activity WHERE card_id = ?
             AND kind NOT IN ('commented', 'comment_edited') ORDER BY id DESC LIMIT 100",
            self.viewer().author("activity")
        );
        Ok(CardDetails {
            card,
            description: texts.description,
            created_at: texts.created_at,
            updated_at: texts.updated_at,
            checklists: self.checklists(id).await?,
            files: self.attachments(id).await?,
            discussion: self
                .db
                .all(sql!(format!("{} WHERE card_id = ? ORDER BY id", comments(self.viewer())), id))
                .await?,
            mentioned_in: self.mentioned_in(id).await?,
            watching: self.is_watching(id).await?,
            role: self.role(board).await?,
            history: self.db.all(sql!(history, id)).await?,
        })
    }

    /// Returns the ID of the new card.
    pub async fn create_card(&self, new: &NewCard) -> Result<i64> {
        let mut list = self.list(new.list_id).await?;
        self.require(list.board_id, Role::Editor).await?;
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
            list.id.get(),
            title
        ));
        if new.top {
            // The manual order also has a first card while the list is sorted.
            let first = "SELECT id FROM card WHERE list_id = ? AND archived_at IS NULL ORDER BY position, id LIMIT 1";
            let first = self.db.optional::<Id>(sql!(first, list.id.get())).await?.map(|card| card.id);
            self.reorder("card", "list_id", Some(list.id.get()), &[id], first).await?;
        }
        if let Some(description) = &new.fields.description {
            self.write(sql!("UPDATE card SET description = ? WHERE id = ?", description, id));
        }
        if period.due.is_some() {
            self.write(sql!("UPDATE card SET start = ?, due = ? WHERE id = ?", period.start, period.due, id));
        }
        if let Some(labels) = &new.fields.label_ids {
            self.check_labels(labels, list.board_id).await?;
            self.set_labels(id, labels);
        }
        self.log_card(id, list.board_id, "created", json!({ "list": list.name }));
        if let Some(people) = &new.fields.assignee_ids {
            self.set_assignees(id, list.board_id, &[], people).await?;
        }
        if let Some(description) = &new.fields.description {
            self.notify_description(id, list.board_id, description, "").await?;
        }
        self.apply_rules(id, false, &list);
        Ok(id)
    }

    /// A board uses only the labels of its team or of its owner.
    pub(super) async fn check_labels(&self, labels: &[i64], board: Option<i64>) -> Result<()> {
        if labels.is_empty() {
            return Ok(());
        }
        let scope = self.scope(board).await?;
        let wrong = format!(
            "SELECT value AS id FROM json_each(?) WHERE value NOT IN (SELECT l.id FROM label l WHERE {})",
            scope.is("l")
        );
        if self.db.optional::<Id>(sql!(wrong, json!(labels).to_string())).await?.is_some() {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    fn set_labels(&self, card: i64, labels: &[i64]) {
        let labels = json!(labels).to_string();
        self.write(sql!("DELETE FROM card_label WHERE card_id = ?", card));
        self.write(sql!(
            "INSERT INTO card_label (card_id, label_id) SELECT DISTINCT ?, value FROM json_each(?)",
            card,
            labels
        ));
    }

    pub async fn update_card(&self, id: i64, patch: &CardPatch) -> Result<()> {
        let old = self.own_card(id, Role::Editor).await?.card;
        let period = Period::of(&old);
        if old.from_event
            && (patch.title.as_ref().is_some_and(|title| title.trim() != old.title)
                || period.change(patch.start.as_deref(), patch.due.as_deref())? != period)
        {
            return bad("This card shows an event. Change its title and dates in Google Calendar.");
        }
        self.edit_card(id, patch).await
    }

    /// Also changes what only Google can change.
    pub(super) async fn edit_card(&self, id: i64, patch: &CardPatch) -> Result<()> {
        let LocatedCard { card: old, board_id: board, list: from, .. } = self.own_card(id, Role::Editor).await?;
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
                self.notify_description(id, board, description, &texts.description).await?;
            }
        }
        let period = Period::of(&old).change(patch.start.as_deref(), patch.due.as_deref())?;
        if period != Period::of(&old) {
            self.write(sql!("UPDATE card SET start = ?, due = ? WHERE id = ?", period.start, period.due, id));
            let data = json!({ "from": old.due, "to": period.due, "start": period.start });
            self.log_card(id, board, "due_changed", data);
            if !patch.done.unwrap_or(old.done)
                && !patch.archived.unwrap_or(old.archived)
                && let Some(list) = self.list_for(&self.list(old.list_id.get()).await?, &period).await?
            {
                self.move_by_rule(id, &from, false, &list).await?;
            }
        }
        if let Some(labels) = &patch.label_ids {
            self.check_labels(labels, board).await?;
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
        if let Some(people) = &patch.assignee_ids {
            self.set_assignees(id, board, &old.assignees, people).await?;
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
                self.reorder("card", "list_id", Some(old.list_id.get()), &[id], None).await?;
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
        let list_id = list.id.get();
        self.require(list.board_id, Role::Editor).await?;
        let cards = self.located_cards(ids).await?;
        if let Some(id) = ids.iter().find(|&&id| !cards.iter().any(|card| card.card.id == id)) {
            return if ids.len() == 1 { Err(Error::NotFound) } else { bad(format!("There is no card {id}")) };
        }
        let scope = self.scope(list.board_id).await?;
        let mut strangers = Vec::new();
        for card in &cards {
            self.require(card.board_id, Role::Editor).await?;
            if self.scope(card.board_id).await? != scope {
                strangers.push(card.card.id);
            } else if card.board_id != list.board_id {
                self.drop_strangers(&json!([card.card.id]).to_string(), list.board_id)?;
            }
        }
        if !strangers.is_empty() {
            self.adapt_cards(&strangers, list.board_id, scope).await?;
        }
        for id in ids {
            self.write(sql!("UPDATE card SET list_id = ? WHERE id = ?", list_id, id));
        }
        self.reorder("card", "list_id", Some(list_id), ids, before).await?;
        for old in cards {
            let id = old.card.id;
            self.touch_board(old.board_id);
            if old.card.list_id == list.id {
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
        self.write(sql!("UPDATE card SET list_id = ? WHERE id = ?", list.id.get(), id));
        self.reorder("card", "list_id", Some(list.id.get()), &[id], None).await?;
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
        let card = self.own_card(id, Role::Admin).await?;
        self.touch_card(id, card.board_id);
        self.delete_archived("card", id, card.card.archived)?;
        // The history of the card goes away with it.
        self.log_board(card.board_id, "card_deleted", json!({ "card": card.card.title, "list": card.list }));
        Ok(())
    }

    pub async fn labels(&self) -> Result<Vec<Label>> {
        self.db.all(labels(self.viewer())).await
    }

    pub async fn label(&self, id: i64) -> Result<Label> {
        self.labels().await?.into_iter().find(|label| label.id == id).ok_or(Error::NotFound)
    }

    /// A label that the person can change. Guests cannot change the labels of a team.
    async fn own_label(&self, id: i64) -> Result<Label> {
        let label = self.label(id).await?;
        if let Some(team) = label.team_id {
            match self.require_team(team, false).await {
                Err(Error::NotFound) => return Err(Error::Forbidden("Only members of the team can change its labels")),
                result => result?,
            }
        }
        Ok(label)
    }

    /// Creates a label, or changes an existing one. A new label without a team is only for this person.
    pub async fn save_label(&self, id: Option<i64>, label: &str, color: Color, team: Option<i64>) -> Result<Label> {
        let name = name(label)?;
        let (id, team_id) = match id {
            Some(id) => {
                let old = self.own_label(id).await?;
                self.write(sql!("UPDATE label SET name = ?, color = ? WHERE id = ?", name, color, id));
                (id, old.team_id)
            }
            None => {
                if let Some(team) = team {
                    self.require_team(team, false).await?;
                }
                let id = self.next_id("label").await?;
                let owner = if team.is_none() { Some(self.me()?) } else { None };
                let insert = "INSERT INTO label (id, name, color, owner_id, team_id) VALUES (?, ?, ?, ?, ?)";
                self.write(sql!(insert, id, name, color, owner, team));
                (id, team)
            }
        };
        self.touch_label_boards(id, team_id).await?;
        Ok(Label { id, name: name.to_owned(), color, team_id })
    }

    pub async fn delete_label(&self, id: i64) -> Result<()> {
        let label = self.own_label(id).await?;
        self.touch_label_boards(id, label.team_id).await?;
        self.write(sql!("DELETE FROM label WHERE id = ?", id));
        Ok(())
    }

    async fn touch_label_boards(&self, label: i64, team: Option<i64>) -> Result<()> {
        // The list of labels is also a thing of each person who has it.
        self.touch_board(None);
        if let Some(team) = team {
            self.touch_team(team).await?;
        }
        let query = "SELECT DISTINCT card_id, board_id FROM card_label JOIN card ON card.id = card_id
            JOIN list ON list.id = list_id WHERE label_id = ?";
        for place in self.db.all::<Place>(sql!(query, label)).await? {
            self.touch_board(place.board_id);
        }
        Ok(())
    }

    /// Returns the ID of the new comment. Its files come after it, and then it needs no text.
    pub async fn add_comment(&self, card: i64, body: &str, with_files: bool) -> Result<i64> {
        let body = comment_text(body, with_files)?;
        let board = self.own_card(card, Role::Commenter).await?.board_id;
        let id = self.next_id("comment").await?;
        self.write(sql!(
            "INSERT INTO comment (id, card_id, body, actor, user_id) VALUES (?, ?, ?, ?, ?)",
            id,
            card,
            body,
            &*self.actor.name,
            self.actor.id()
        ));
        self.log_card(card, board, "commented", json!({ "comment_id": id }));
        self.notify_comment(card, board, body, None).await?;
        Ok(id)
    }

    pub async fn update_comment(&self, id: i64, body: &str) -> Result<()> {
        let files = "SELECT id FROM attachment WHERE comment_id = ? LIMIT 1";
        let has_files = self.db.optional::<Id>(sql!(files, id)).await?.is_some();
        let body = comment_text(body, has_files)?;
        let place = self.place_of_comment(id).await?;
        self.require(place.board_id, Role::Commenter).await?;
        let comment = self.comment(id).await?;
        self.check_author(&comment)?;
        self.write(sql!(format!("UPDATE comment SET body = ?, edited_at = {NOW} WHERE id = ?"), body, id));
        self.log_card(place.card_id, place.board_id, "comment_edited", json!({ "comment_id": id }));
        self.notify_comment(place.card_id, place.board_id, body, Some(&comment.body)).await?;
        Ok(())
    }

    pub async fn delete_comment(&self, id: i64) -> Result<()> {
        let place = self.place_of_comment(id).await?;
        let own = self.comment(id).await?.author.map(|author| author.id) == self.actor.id();
        self.require(place.board_id, if own { Role::Commenter } else { Role::Admin }).await?;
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
        let (comments, sees) = (comments(self.viewer()), self.viewer().sees());
        let query = format!("{comments} WHERE id = ? AND card_id IN (SELECT c.id {TABLES} WHERE {sees})");
        self.db.one(sql!(query, id)).await
    }

    async fn place_of_comment(&self, id: i64) -> Result<Place> {
        let query = format!(
            "SELECT card_id, board_id FROM comment JOIN card ON card.id = card_id
             JOIN list ON list.id = list_id WHERE comment.id = ? AND {}",
            self.viewer().sees()
        );
        self.db.one(sql!(query, id)).await
    }
}

pub(super) fn comments(viewer: Viewer) -> String {
    format!("SELECT id, card_id, body, {}, created_at, edited_at FROM comment", viewer.author("comment"))
}

fn comment_text(body: &str, can_be_empty: bool) -> Result<&str> {
    match body.trim() {
        "" if !can_be_empty => bad("The comment is empty"),
        body => Ok(body),
    }
}
