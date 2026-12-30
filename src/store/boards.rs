use serde_json::json;

use super::*;

const BOARD: &str = "SELECT b.id, b.name, b.color, b.starred, b.archived_at IS NOT NULL AS archived, b.archived_at,
  b.style, b.image_id, b.dim,
  (SELECT count(*) FROM card c JOIN list l ON l.id = c.list_id
   WHERE l.board_id = b.id AND l.archived_at IS NULL AND c.archived_at IS NULL) AS cards
  FROM board b";
pub(super) const LIST_COLUMNS: &str = "SELECT id, board_id, name, color, archived_at IS NOT NULL AS archived,
  archived_at, mark_cards, add_label_id, collects_done, archive_after_days, sort_cards, takes_due";

pub(super) fn all(archived: bool) -> Statement {
    let order = "ORDER BY b.starred DESC, b.position, b.id";
    sql!(format!("{BOARD} WHERE (b.archived_at IS NOT NULL) = ? {order}"), archived)
}

impl Store {
    pub async fn boards(&self, archived: bool) -> Result<Vec<Board>> {
        self.db.all(all(archived)).await
    }

    pub async fn board(&self, id: i64) -> Result<Board> {
        self.db.one(sql!(format!("{BOARD} WHERE b.id = ?"), id)).await
    }

    pub async fn board_with_lists(&self, id: i64) -> Result<BoardWithLists> {
        let board = self.board(id).await?;
        let order = "WHERE board_id = ? AND archived_at IS NULL ORDER BY position, id";
        let lists: Vec<List> = self.db.all(sql!(format!("{LIST_COLUMNS} FROM list {order}"), id)).await?;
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

    pub async fn create_board(&self, name: &str, color: Color, lists: &[String]) -> Result<i64> {
        let name = super::name(name)?;
        let id = self.next_id("board").await?;
        self.write(sql!(
            format!("INSERT INTO board (id, name, color, position) VALUES (?, ?, ?, {})", end_of("board", "1")),
            id,
            name,
            color
        ));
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
        let new = self.create_board(name, old.board.color, &[]).await?;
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
                list.id
            ));
            for card in cards.iter().filter(|_| with_cards) {
                self.copy_rows(card.id, copy, None).await?;
            }
        }
        Ok(new)
    }

    pub async fn update_board(&self, id: i64, patch: &BoardPatch) -> Result<()> {
        let old = self.board(id).await?;
        self.touch_board(Some(id));
        if let Some(name) = &patch.name {
            let name = super::name(name)?;
            self.write(sql!("UPDATE board SET name = ? WHERE id = ?", name, id));
            self.log_board(Some(id), "board_renamed", json!({ "from": old.name, "to": name }));
        }
        if let Some(color) = patch.color {
            self.write(sql!("UPDATE board SET color = ? WHERE id = ?", color, id));
        }
        if let Some(starred) = patch.starred {
            self.write(sql!("UPDATE board SET starred = ? WHERE id = ?", starred, id));
        }
        if let Some(style) = patch.style {
            self.write(sql!("UPDATE board SET style = ?, image_id = NULL WHERE id = ?", style, id));
        }
        if let Some(image) = patch.image_id {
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

    pub async fn move_board(&self, id: i64, before: Option<i64>) -> Result<()> {
        self.board(id).await?;
        self.touch_board(Some(id));
        self.reorder("board", "1", Some(1), &[id], before).await
    }

    /// Deletes a board from the archive with all its lists and cards.
    pub async fn delete_board(&self, id: i64) -> Result<()> {
        let board = self.board(id).await?;
        self.delete_archived("board", id, board.archived)?;
        self.touch_board(Some(id));
        // The history of the board goes away with it.
        self.log_board(None, "board_deleted", json!({ "name": board.name }));
        Ok(())
    }

    pub async fn list(&self, id: i64) -> Result<List> {
        self.db.one(sql!(format!("{LIST_COLUMNS} FROM list WHERE id = ?"), id)).await
    }

    /// The list that takes the done cards of a board.
    pub(super) async fn collector(&self, board: Option<i64>) -> Result<Option<List>> {
        let query = format!("{LIST_COLUMNS} FROM list WHERE board_id = ? AND collects_done AND archived_at IS NULL");
        self.db.optional(sql!(query, board)).await
    }

    pub async fn archived_lists(&self) -> Result<Vec<List>> {
        self.db
            .all(sql!(format!(
                "{LIST_COLUMNS} FROM list WHERE archived_at IS NOT NULL ORDER BY archived_at DESC, id DESC"
            )))
            .await
    }

    pub async fn create_list(&self, board_id: i64, name: &str, color: Color) -> Result<i64> {
        let name = super::name(name)?;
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
        if id == INBOX { bad("The Inbox cannot be changed") } else { Ok(list) }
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
        let old = if only_sort { self.list(id).await? } else { self.own_list(id).await? };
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
        self.delete_archived("list", id, list.archived)?;
        self.log_board(list.board_id, "list_deleted", json!({ "list": list.name }));
        Ok(())
    }
}
