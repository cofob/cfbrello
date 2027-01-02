use serde_json::json;

use super::*;

const LISTS: &str = "CASE WHEN owner_id IS NULL THEN id ELSE -id END AS id, board_id, name, color,
  archived_at IS NOT NULL AS archived, archived_at, mark_cards, add_label_id, collects_done, archive_after_days,
  sort_cards, takes_due";

pub(super) fn list_columns() -> String {
    format!("SELECT {LISTS}")
}

/// The boards that somebody sees, with the own star and the own role.
fn select(viewer: Viewer) -> String {
    let access = match viewer {
        Viewer::User(id) => format!("JOIN board_access a ON a.board_id = b.id AND a.user_id = {id}"),
        Viewer::System => "JOIN (SELECT 4 AS role) a".into(),
        Viewer::Public(board) => format!("JOIN (SELECT 1 AS role) a ON b.id = {board}"),
    };
    let me = match viewer {
        Viewer::User(id) => id,
        _ => 0,
    };
    format!(
        "SELECT b.id, b.name, b.color, coalesce(u.starred, 0) AS starred, b.archived_at IS NOT NULL AS archived,
           b.archived_at, b.style, b.image_id, b.dim, b.team_id, t.name AS team, a.role,
           b.public_key IS NOT NULL AS public,
           (SELECT count(*) FROM card c JOIN list l ON l.id = c.list_id
            WHERE l.board_id = b.id AND l.archived_at IS NULL AND c.archived_at IS NULL) AS cards
         FROM board b {access} LEFT JOIN team t ON t.id = b.team_id
         LEFT JOIN board_user u ON u.board_id = b.id AND u.user_id = {me}"
    )
}

/// Boards without an own place come last.
const PLACES: &str = "ORDER BY u.starred IS 1 DESC, u.position IS NULL, u.position, b.id";

pub(super) fn all(viewer: Viewer, archived: bool) -> Statement {
    sql!(format!("{} WHERE (b.archived_at IS NOT NULL) = ? {PLACES}", select(viewer)), archived)
}

impl Store {
    pub async fn boards(&self, archived: bool) -> Result<Vec<Board>> {
        self.db.all(all(self.viewer(), archived)).await
    }

    pub async fn board(&self, id: i64) -> Result<Board> {
        self.db.one(sql!(format!("{} WHERE b.id = ?", select(self.viewer())), id)).await
    }

    pub async fn board_with_lists(&self, id: i64) -> Result<BoardWithLists> {
        let board = self.board(id).await?;
        let order = "WHERE board_id = ? AND archived_at IS NULL ORDER BY position, id";
        let lists: Vec<List> = self.db.all(sql!(format!("SELECT {LISTS} FROM list {order}"), id)).await?;
        let mut lists: Vec<_> = lists.into_iter().map(|list| ListWithCards { list, cards: Vec::new() }).collect();
        for card in self.cards_of_board(id).await? {
            if let Some(list) = lists.iter_mut().find(|list| list.list.id == card.list_id) {
                list.cards.push(card);
            }
        }
        Ok(BoardWithLists { board, lists })
    }

    pub async fn inbox(&self) -> Result<ListWithCards> {
        Ok(ListWithCards { list: self.list(INBOX).await?, cards: self.cards_of(INBOX).await? })
    }

    /// Without a team, it is a board of only this person.
    pub async fn create_board(&self, name: &str, color: Color, lists: &[String], team: Option<i64>) -> Result<i64> {
        let name = super::name(name)?;
        let me = self.me()?;
        let scope = match team {
            Some(team) => {
                self.require_team(team, false).await?;
                Scope::Team(team)
            }
            None => Scope::User(me),
        };
        let id = self.next_id("board").await?;
        let (owner, team) = scope.columns();
        self.write(sql!(
            format!(
                "INSERT INTO board (id, name, color, position, owner_id, team_id) VALUES (?, ?, ?, {}, ?, ?)",
                end_of("board", "1")
            ),
            id,
            name,
            color,
            owner,
            team
        ));
        self.write(sql!(
            format!(
                "INSERT INTO board_user (board_id, user_id, position) VALUES (?1, ?2, {})",
                end_of("board_user", "user_id = ?2")
            ),
            id,
            me
        ));
        // Who makes a board for a team can also change it later.
        if let Some(team) = team {
            self.write(sql!(
                "INSERT INTO board_member (board_id, user_id, role) SELECT ?, user_id, ? FROM team_member
                 WHERE team_id = ? AND user_id = ? AND NOT admin",
                id,
                Role::Admin as i64,
                team,
                me
            ));
        }
        self.add_place(id, scope).await?;
        self.touch_board(None);
        self.log_board(Some(id), "board_created", json!({ "name": name }));
        for list in lists {
            self.create_list(id, list, Color::Gray).await?;
        }
        Ok(id)
    }

    /// Copies a board with its lists and their rules. The copies of the cards are open.
    pub async fn copy_board(&self, id: i64, name: &str, with_cards: bool) -> Result<i64> {
        const MAX_CARDS: usize = 200;
        let old = self.board_with_lists(id).await?;
        if with_cards && old.lists.iter().map(|list| list.cards.len()).sum::<usize>() > MAX_CARDS {
            return bad("The board has more than 200 cards. Copy it without them.");
        }
        // A guest of a team cannot make boards there.
        let team = match old.board.team_id {
            Some(team) if self.require_team(team, false).await.is_ok() => Some(team),
            _ => None,
        };
        let new = self.create_board(name, old.board.color, &[], team).await?;
        let scope = self.scope(Some(new)).await?;
        self.write(sql!(
            "UPDATE board SET (style, image_id, dim) = (SELECT style, image_id, dim FROM board WHERE id = ?) WHERE id = ?",
            id,
            new
        ));
        for ListWithCards { list, cards } in old.lists {
            let copy = self.next_id("list").await?;
            self.write(sql!(
                "INSERT INTO list (id, board_id, name, color, position, mark_cards, add_label_id, collects_done,
                   archive_after_days, sort_cards, takes_due)
                 SELECT ?, ?, name, color, position, mark_cards, add_label_id, collects_done, archive_after_days,
                   sort_cards, takes_due
                 FROM list WHERE id = ?",
                copy,
                new,
                list.id.get()
            ));
            let mut copies = Vec::new();
            for card in cards.iter().filter(|_| with_cards) {
                copies.push(self.copy_rows(card.id, copy, None).await?);
            }
            if scope != self.scope(Some(id)).await? {
                self.adapt_cards(&copies, Some(new), scope).await?;
            }
        }
        self.adapt_rules(new, scope);
        Ok(new)
    }

    /// The labels of rules from another person or team become labels with the same name and color here.
    pub(super) fn adapt_rules(&self, board: i64, scope: Scope) {
        let (owner, team) = scope.columns();
        let (own, known) = (scope.is("l"), scope.is("k"));
        self.write(sql!(
            format!(
                "INSERT INTO label (name, color, owner_id, team_id)
                 SELECT DISTINCT l.name, l.color, ?, ? FROM list JOIN label l ON l.id = list.add_label_id
                 WHERE list.board_id = ? AND NOT {own}
                 AND NOT EXISTS (SELECT 1 FROM label k WHERE {known} AND k.name = l.name AND k.color = l.color)"
            ),
            owner,
            team,
            board
        ));
        // Calendars whose events become cards here also give them a label.
        for (table, column) in [("list", "add_label_id"), ("google_source", "label_id")] {
            self.write(sql!(
                format!(
                    "UPDATE {table} SET {column} = (SELECT min(k.id) FROM label k JOIN label l ON l.id = {table}.{column}
                       WHERE {known} AND k.name = l.name AND k.color = l.color)
                     WHERE board_id = ? AND {column} NOT IN (SELECT l.id FROM label l WHERE {own})"
                ),
                board
            ));
        }
    }

    pub async fn update_board(&self, id: i64, patch: &BoardPatch) -> Result<()> {
        let old = self.board(id).await?;
        // The star is only for this person.
        if let Some(starred) = patch.starred {
            self.write(sql!(
                "INSERT INTO board_user (board_id, user_id, starred) VALUES (?, ?, ?)
                 ON CONFLICT DO UPDATE SET starred = excluded.starred",
                id,
                self.me()?,
                starred
            ));
            self.touch_board(None);
        }
        if matches!(
            patch,
            BoardPatch { name: None, color: None, starred: _, archived: None, style: None, image_id: None, dim: None }
        ) {
            return Ok(());
        }
        self.require(Some(id), Role::Admin).await?;
        self.touch_board(Some(id));
        if let Some(name) = &patch.name {
            let name = super::name(name)?;
            self.write(sql!("UPDATE board SET name = ? WHERE id = ?", name, id));
            self.log_board(Some(id), "board_renamed", json!({ "from": old.name, "to": name }));
        }
        if let Some(color) = patch.color {
            self.write(sql!("UPDATE board SET color = ? WHERE id = ?", color, id));
        }
        if let Some(style) = patch.style {
            self.write(sql!("UPDATE board SET style = ?, image_id = NULL WHERE id = ?", style, id));
        }
        if let Some(image) = patch.image_id {
            self.image(image).await?;
            self.write(sql!("UPDATE board SET image_id = ? WHERE id = ?", image, id));
        }
        if let Some(dim) = patch.dim {
            self.write(sql!("UPDATE board SET dim = ? WHERE id = ?", dim.clamp(0, 90), id));
        }
        if let Some(archived) = patch.archived.filter(|&archived| archived != old.archived) {
            self.set_archived("board", id, archived);
            self.log_board(Some(id), if archived { "board_archived" } else { "board_restored" }, json!({}));
        }
        Ok(())
    }

    /// Changes the order of the boards for this person.
    pub async fn move_board(&self, id: i64, before: Option<i64>) -> Result<()> {
        self.board(id).await?;
        let mut ids: Vec<i64> =
            self.boards(false).await?.iter().map(|board| board.id).filter(|&other| other != id).collect();
        let index = ids.iter().position(|&other| Some(other) == before).unwrap_or(ids.len());
        ids.insert(index, id);
        self.write(sql!(
            "INSERT INTO board_user (board_id, user_id, position) SELECT value, ?, key FROM json_each(?) WHERE true
             ON CONFLICT DO UPDATE SET position = excluded.position",
            self.me()?,
            json!(ids).to_string()
        ));
        self.touch_board(None);
        Ok(())
    }

    /// Deletes a board from the archive with all its lists and cards.
    pub async fn delete_board(&self, id: i64) -> Result<()> {
        let board = self.board(id).await?;
        self.require(Some(id), Role::Admin).await?;
        self.delete_archived("board", id, board.archived)?;
        // Nobody has access to it anymore, so the others would not hear about it.
        self.touch_users(self.people_of(id).await?);
        // The history of the board goes away with it.
        self.log_board(None, "board_deleted", json!({ "name": board.name }));
        Ok(())
    }

    /// Everybody who sees a board.
    pub(super) async fn people_of(&self, board: i64) -> Result<Vec<i64>> {
        let query = "SELECT user_id AS id FROM board_access WHERE board_id = ?";
        Ok(self.db.all::<Id>(sql!(query, board)).await?.into_iter().map(|row| row.id).collect())
    }

    pub async fn list(&self, id: i64) -> Result<List> {
        let viewer = self.viewer();
        let wanted = viewer.is_list("list.id", id);
        self.db.one(sql!(format!("SELECT {LISTS} FROM list WHERE {wanted} AND {}", viewer.sees()))).await
    }

    /// The list that takes the done cards of a board.
    pub(super) async fn collector(&self, board: Option<i64>) -> Result<Option<List>> {
        let query = format!("SELECT {LISTS} FROM list WHERE board_id = ? AND collects_done AND archived_at IS NULL");
        self.db.optional(sql!(query, board)).await
    }

    pub async fn archived_lists(&self) -> Result<Vec<List>> {
        self.db
            .all(sql!(format!(
                "SELECT {LISTS} FROM list WHERE archived_at IS NOT NULL AND {} ORDER BY archived_at DESC, id DESC",
                self.viewer().sees()
            )))
            .await
    }

    pub async fn create_list(&self, board_id: i64, name: &str, color: Color) -> Result<i64> {
        let name = super::name(name)?;
        self.require(Some(board_id), Role::Editor).await?;
        let id = self.next_id("list").await?;
        self.write(sql!(
            format!(
                "INSERT INTO list (id, board_id, name, color, position) VALUES (?1, ?2, ?3, ?4, {})",
                end_of("list", "board_id = ?2")
            ),
            id,
            board_id,
            name,
            color
        ));
        self.log_board(Some(board_id), "list_created", json!({ "list": name }));
        Ok(id)
    }

    /// A list that can change. The Inbox cannot.
    async fn own_list(&self, id: i64) -> Result<List> {
        let list = self.list(id).await?;
        if list.board_id.is_none() {
            return bad("The Inbox cannot be changed");
        }
        self.require(list.board_id, Role::Editor).await?;
        Ok(list)
    }

    pub async fn update_list(&self, id: i64, patch: &ListPatch) -> Result<()> {
        // The Inbox can only sort its cards.
        let only_sort = matches!(
            patch,
            ListPatch {
                name: None,
                color: None,
                archived: None,
                mark_cards: None,
                add_label_id: None,
                collects_done: None,
                archive_after_days: None,
                sort_cards: Some(_),
                takes_due: None,
            }
        );
        let old = match self.list(id).await? {
            inbox if only_sort && inbox.board_id.is_none() => inbox,
            _ => self.own_list(id).await?,
        };
        let id = old.id.get();
        self.touch_board(old.board_id);
        if let Some(sort) = patch.sort_cards {
            self.write(sql!("UPDATE list SET sort_cards = ? WHERE id = ?", sort, id));
        }
        if let Some(name) = &patch.name {
            let name = super::name(name)?;
            self.write(sql!("UPDATE list SET name = ? WHERE id = ?", name, id));
            self.log_board(old.board_id, "list_renamed", json!({ "from": old.name, "to": name }));
        }
        if let Some(color) = patch.color {
            self.write(sql!("UPDATE list SET color = ? WHERE id = ?", color, id));
        }
        if patch.collects_done.unwrap_or(old.collects_done) && patch.mark_cards.unwrap_or(old.mark_cards) == Mark::Open
        {
            return bad("A list that collects done cards cannot open them again");
        }
        let takes = patch.takes_due.unwrap_or(old.takes_due);
        if takes != Takes::None
            && (patch.collects_done.unwrap_or(old.collects_done)
                || patch.mark_cards.unwrap_or(old.mark_cards) == Mark::Done)
        {
            return bad("A list for done cards cannot take cards by their date");
        }
        if let Some(mark) = patch.mark_cards {
            self.write(sql!("UPDATE list SET mark_cards = ? WHERE id = ?", mark, id));
        }
        if let Some(label) = patch.add_label_id {
            if label != 0 {
                self.check_labels(&[label], old.board_id).await?;
            }
            self.write(sql!("UPDATE list SET add_label_id = nullif(?, 0) WHERE id = ?", label, id));
        }
        if let Some(collects) = patch.collects_done {
            let query = "UPDATE list SET collects_done = (id = ?1 AND ?2) WHERE id = ?1 OR (?2 AND board_id = ?3)";
            self.write(sql!(query, id, collects, old.board_id));
        }
        if patch.takes_due.is_some() {
            if takes != Takes::None {
                let query = "UPDATE list SET takes_due = 'none' WHERE board_id = ? AND takes_due = ?";
                self.write(sql!(query, old.board_id, takes));
            }
            self.write(sql!("UPDATE list SET takes_due = ? WHERE id = ?", takes, id));
        }
        if let Some(days) = patch.archive_after_days {
            if !(0..=3650).contains(&days) {
                return bad("Cards can go to the archive after 1 to 3650 days");
            }
            self.write(sql!("UPDATE list SET archive_after_days = nullif(?, 0) WHERE id = ?", days, id));
        }
        if let Some(archived) = patch.archived.filter(|&archived| archived != old.archived) {
            self.set_archived("list", id, archived);
            if !archived {
                self.reorder("list", "board_id", old.board_id, &[id], None).await?;
            }
            let kind = if archived { "list_archived" } else { "list_restored" };
            self.log_board(old.board_id, kind, json!({ "list": old.name }));
        }
        Ok(())
    }

    pub async fn move_list(&self, id: i64, before: Option<i64>) -> Result<()> {
        let list = self.own_list(id).await?;
        self.touch_board(list.board_id);
        self.reorder("list", "board_id", list.board_id, &[id], before).await
    }

    /// Deletes a list from the archive with all its cards.
    pub async fn delete_list(&self, id: i64) -> Result<()> {
        let list = self.own_list(id).await?;
        self.require(list.board_id, Role::Admin).await?;
        self.delete_archived("list", id, list.archived)?;
        self.log_board(list.board_id, "list_deleted", json!({ "list": list.name }));
        Ok(())
    }
}
