use clap::Parser;
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::{app::App, error::Error, server::Options};

fn app() -> (App, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_str().unwrap();
    let options = Options::parse_from(["cfbrello", "--public-url=http://localhost", "--data-dir", data]);
    (options.open().unwrap(), dir)
}

/// Changes something as the owner.
macro_rules! change {
    ($app:expr, $method:ident($($argument:expr),*)) => {
        $app.mutate("ui", async |store| store.$method($($argument),*).await).await
    };
}

async fn add(app: &App, list_id: i64, title: &str) -> i64 {
    let new = NewCard { list_id, title: title.into(), top: false, fields: NewCardFields::default() };
    change!(app, create_card(&new)).unwrap()
}

async fn titles(app: &App, list: i64) -> Vec<String> {
    app.store().cards_of(list).await.unwrap().into_iter().map(|card| card.title).collect()
}

#[tokio::test]
async fn cards_move_between_lists_and_the_inbox() {
    let (app, _dir) = app();
    let board = change!(app, create_board("Home", Color::Blue, &["Today".into(), "Later".into()])).unwrap();
    let lists = app.store().board_with_lists(board).await.unwrap().lists;
    assert_eq!(lists.iter().map(|list| list.list.name.as_str()).collect::<Vec<_>>(), ["Today", "Later"]);
    let list = lists[0].list.id;
    let (a, b, c) = (add(&app, list, "a").await, add(&app, list, "b").await, add(&app, list, "c").await);
    change!(app, move_card(c, list, Some(a))).unwrap();
    assert_eq!(titles(&app, list).await, ["c", "a", "b"]);
    change!(app, move_card(a, INBOX, None)).unwrap();
    change!(app, move_card(b, INBOX, Some(a))).unwrap();
    assert_eq!(titles(&app, list).await, ["c"]);
    assert_eq!(titles(&app, INBOX).await, ["b", "a"]);
    assert_eq!(app.store().card(a).await.unwrap().history[0].data, json!({ "from": "Today", "to": "Inbox" }));
    let top = NewCard { list_id: INBOX, title: "top".into(), top: true, fields: NewCardFields::default() };
    change!(app, create_card(&top)).unwrap();
    assert_eq!(titles(&app, INBOX).await, ["top", "b", "a"]);
}

#[tokio::test]
async fn changes_at_the_same_time_do_not_mix() {
    let (app, _dir) = app();
    let cards = (0..5).map(|index| {
        let app = app.clone();
        tokio::spawn(async move { add(&app, INBOX, &index.to_string()).await })
    });
    let mut ids: Vec<i64> = futures_util::future::join_all(cards).await.into_iter().map(Result::unwrap).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 5);
    assert_eq!(titles(&app, INBOX).await.len(), 5);
    assert_eq!(app.revision().await.unwrap(), 5);

    // The second part of this change is not possible, so the first part must not be there.
    let result = app
        .mutate("ui", async |store| {
            store.move_card(ids[0], INBOX, None).await?;
            store.set_labels(ids[0], &[99]);
            Ok(())
        })
        .await;
    assert!(matches!(result, Err(Error::NotFound)));
    assert_eq!(app.revision().await.unwrap(), 5);
}

#[tokio::test]
async fn search_finds_prefixes_in_all_texts() {
    let (app, _dir) = app();
    let card = add(&app, INBOX, "Купить молоко").await;
    let patch = CardPatch { description: Some("В магазине \"Ромашка\"".into()), ..Default::default() };
    change!(app, update_card(card, &patch)).unwrap();
    let comment = change!(app, add_comment(card, "срочно")).unwrap();
    for query in ["МОЛ", "ромаш", "молоко купить", "сроч", "\"ромашка\" OR (", "молоко*"]
    {
        let found = app.store().search(query).await.unwrap().len();
        // "OR" is a word like all others, so this query has no result.
        assert_eq!(found, usize::from(!query.contains("OR")), "{query}");
    }
    assert!(app.store().search("\" * ( -").await.unwrap().is_empty());
    change!(app, delete_comment(comment)).unwrap();
    assert!(app.store().search("срочно").await.unwrap().is_empty());
    change!(app, update_card(card, &CardPatch { archived: Some(true), ..Default::default() })).unwrap();
    assert!(app.store().search("молоко").await.unwrap().is_empty());
}

#[tokio::test]
async fn deletion_needs_the_archive_and_removes_everything() {
    #[derive(Deserialize)]
    struct Count {
        cards: i64,
        blobs: i64,
    }
    let (app, _dir) = app();
    let board = change!(app, create_board("Old", Color::Red, &["List".into()])).unwrap();
    let list = app.store().board_with_lists(board).await.unwrap().lists[0].list.id;
    let card = add(&app, list, "Card").await;
    let blob = NewBlob { key: "key".into(), mime: "text/plain".into(), size: 1 };
    change!(app, add_attachment(card, "a.txt", &blob)).unwrap();
    change!(app, add_comment(card, "text")).unwrap();
    assert!(matches!(change!(app, delete_board(board)), Err(Error::BadRequest(_))));
    change!(app, update_board(board, &BoardPatch { archived: Some(true), ..Default::default() })).unwrap();
    change!(app, delete_board(board)).unwrap();
    assert!(matches!(app.store().card(card).await, Err(Error::NotFound)));
    let count = "SELECT (SELECT count(*) FROM card_fts) AS cards, (SELECT count(*) FROM dead_blob) AS blobs";
    let count: Count = app.db.one(sql!(count)).await.unwrap();
    assert_eq!((count.cards, count.blobs), (0, 1));
}

#[tokio::test]
async fn due_dates_are_checked() {
    let (app, _dir) = app();
    let card = add(&app, INBOX, "Card").await;
    let set = async |due: &str| {
        change!(app, update_card(card, &CardPatch { due: Some(due.into()), ..Default::default() }))?;
        Ok(app.store().located_card(card).await?.card.due)
    };
    assert_eq!(set("2027-01-05T09:30:00").await.unwrap().as_deref(), Some("2027-01-05T09:30"));
    assert_eq!(app.store().due_cards(Some("2027-01-05"), Some("2027-01-05"), false).await.unwrap().len(), 1);
    assert_eq!(app.store().due_cards(Some("2027-01-06"), None, false).await.unwrap().len(), 0);
    for wrong in ["tomorrow", "2027-02-30", "2027-1-5"] {
        assert!(matches!(set(wrong).await, Err(Error::BadRequest(_))), "{wrong}");
    }
    assert_eq!(set("").await.unwrap(), None);
}

#[tokio::test]
async fn checklists_keep_known_items() {
    let (app, _dir) = app();
    let card = add(&app, INBOX, "Card").await;
    let item = |id, text: &str, done| ChecklistItem { id, text: text.into(), done };
    let items = [item(None, "one", false), item(None, "two", false)];
    let id = change!(app, save_checklist(card, None, "Steps", &items)).unwrap();
    let one = app.store().checklist(card, id).await.unwrap().items[0].id;
    change!(app, check_item(one.unwrap(), true)).unwrap();
    // An ID of another list, or one that does not exist, gives a new item.
    let items = [item(Some(99), "new", false), item(one, "one", true)];
    change!(app, save_checklist(card, Some(id), "Steps", &items)).unwrap();
    let next = app.store().checklist(card, id).await.unwrap();
    assert_eq!(next.items.iter().map(|item| item.text.as_str()).collect::<Vec<_>>(), ["new", "one"]);
    assert_eq!(next.items[1].id, one);
    let summary = app.store().located_card(card).await.unwrap().card;
    assert_eq!((summary.checklist_done, summary.checklist_total), (1, 2));
}

#[tokio::test]
async fn unknown_ids_are_not_found() {
    let (app, _dir) = app();
    assert!(matches!(change!(app, create_list(99, "x", Color::Gray)), Err(Error::NotFound)));
    assert!(matches!(change!(app, move_card(99, INBOX, None)), Err(Error::NotFound)));
    assert!(matches!(change!(app, add_comment(99, "x")), Err(Error::NotFound)));
    assert!(matches!(change!(app, update_list(INBOX, &ListPatch::default())), Err(Error::BadRequest(_))));
}

#[tokio::test]
async fn backgrounds_fall_back_to_the_style() {
    let (app, _dir) = app();
    let board = change!(app, create_board("Home", Color::Blue, &[])).unwrap();
    let blob = NewBlob { key: "key".into(), mime: "image/png".into(), size: 1 };
    let image = change!(app, add_image("a.png", &blob)).unwrap();
    let patch = BoardPatch { image_id: Some(image), dim: Some(200), ..Default::default() };
    change!(app, update_board(board, &patch)).unwrap();
    let changed = app.store().board(board).await.unwrap();
    assert_eq!((changed.image_id, changed.dim), (Some(image), 90));
    change!(app, delete_image(image)).unwrap();
    assert_eq!(app.store().board(board).await.unwrap().image_id, None);
    assert!(matches!(change!(app, update_board(board, &patch)), Err(Error::NotFound)));
    change!(app, update_board(board, &BoardPatch { style: Some(Style::Plain), ..Default::default() })).unwrap();
    assert_eq!(app.store().board(board).await.unwrap().style, Style::Plain);
}

#[tokio::test]
async fn preferences_have_defaults() {
    let (app, _dir) = app();
    assert!(app.store().preferences().await.unwrap().accent.is_none());
    let insert = "INSERT INTO preferences (id, data) VALUES (1, ?)";
    app.db.run(sql!(insert, r#"{"accent":"pink","old":1}"#)).await.unwrap();
    assert_eq!(app.store().preferences().await.unwrap().accent, Some(Color::Pink));
}

/// Makes a card look as if it came into its list some days ago.
async fn age(app: &App, card: i64, days: i64) {
    let update = "UPDATE card SET listed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-' || ? || ' days') WHERE id = ?";
    app.db.run(sql!(update, days, card)).await.unwrap();
}

#[tokio::test]
async fn old_cards_go_to_the_archive() {
    let (app, _dir) = app();
    let board = change!(app, create_board("Home", Color::Blue, &["Done".into(), "Other".into()])).unwrap();
    let lists = app.store().board_with_lists(board).await.unwrap().lists;
    let (list, other) = (lists[0].list.id, lists[1].list.id);
    let rule = |days| ListPatch { archive_after_days: Some(days), ..Default::default() };
    for wrong in [-1, 3651] {
        assert!(matches!(change!(app, update_list(list, &rule(wrong))), Err(Error::BadRequest(_))));
    }
    change!(app, update_list(list, &rule(7))).unwrap();
    let mut cards = Vec::new();
    for (title, days) in [("old", 8), ("new", 6), ("edited", 8), ("moved", 8)] {
        let card = add(&app, list, title).await;
        age(&app, card, days).await;
        cards.push(card);
    }
    let elsewhere = add(&app, other, "elsewhere").await;
    age(&app, elsewhere, 100).await;
    // A change of the text does not start the time again, but a move does.
    change!(app, update_card(cards[2], &CardPatch { title: Some("edit".into()), ..Default::default() })).unwrap();
    change!(app, move_card(cards[2], list, Some(cards[0]))).unwrap();
    change!(app, move_card(cards[3], other, None)).unwrap();
    change!(app, move_card(cards[3], list, None)).unwrap();

    app.archive_expired().await.unwrap();
    assert_eq!(titles(&app, list).await, ["new", "moved"]);
    assert_eq!(titles(&app, other).await, ["elsewhere"]);
    let history = app.store().card(cards[0]).await.unwrap().history;
    assert_eq!((&*history[0].actor, &*history[0].kind), ("auto", "archived"));
    assert_eq!(history[0].data, json!({ "rule": "Done" }));
    let revision = app.revision().await.unwrap();
    app.archive_expired().await.unwrap();
    assert_eq!(app.revision().await.unwrap(), revision);

    // What comes back stays for the whole time again.
    change!(app, update_card(cards[0], &CardPatch { archived: Some(false), ..Default::default() })).unwrap();
    for archived in [true, false] {
        age(&app, cards[1], 100).await;
        change!(app, update_list(list, &ListPatch { archived: Some(archived), ..Default::default() })).unwrap();
        app.archive_expired().await.unwrap();
    }
    for archived in [true, false] {
        age(&app, cards[1], 100).await;
        change!(app, update_board(board, &BoardPatch { archived: Some(archived), ..Default::default() })).unwrap();
        app.archive_expired().await.unwrap();
    }
    assert_eq!(titles(&app, list).await, ["new", "moved", "old"]);

    let copy = change!(app, copy_board(board, "Copy", false)).unwrap();
    let copy = app.store().board_with_lists(copy).await.unwrap();
    let days = |name: &str| copy.lists.iter().find(|list| list.list.name == name).unwrap().list.archive_after_days;
    assert_eq!((days("Done"), days("Other")), (Some(7), None));
    change!(app, update_list(list, &rule(0))).unwrap();
    age(&app, cards[1], 100).await;
    app.archive_expired().await.unwrap();
    assert_eq!(titles(&app, list).await.len(), 3);
}

#[test]
fn old_databases_know_when_cards_came() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    for migration in [
        include_str!("../../migrations/001_init.sql"),
        include_str!("../../migrations/002_appearance.sql"),
        include_str!("../../migrations/003_changes.sql"),
        include_str!("../../migrations/004_rules.sql"),
        include_str!("../../migrations/005_google.sql"),
        include_str!("../../migrations/006_app.sql"),
    ] {
        conn.execute_batch(migration).unwrap();
    }
    conn.execute_batch(
        "INSERT INTO card (id, list_id, title, position, created_at) VALUES (1, 1, 'a', 0, '2026-01-01T00:00:00Z'),
           (2, 1, 'b', 1, '2026-01-01T00:00:00Z');
         INSERT INTO activity (card_id, actor, kind, data, created_at) VALUES
           (1, 'ui', 'moved', '{}', '2026-02-01T00:00:00Z'), (1, 'ui', 'renamed', '{}', '2026-03-01T00:00:00Z');",
    )
    .unwrap();
    conn.execute_batch(include_str!("../../migrations/007_archive.sql")).unwrap();
    let listed = |id: i64| -> String {
        conn.query_row("SELECT listed_at FROM card WHERE id = ?", [id], |row| row.get(0)).unwrap()
    };
    assert_eq!((listed(1), listed(2)), ("2026-02-01T00:00:00Z".into(), "2026-01-01T00:00:00Z".into()));
}

#[tokio::test]
async fn ids_of_deleted_cards_stay_free() {
    let (app, _dir) = app();
    let archived = || Some(true);
    let first = add(&app, INBOX, "first").await;
    let last = add(&app, INBOX, "last").await;
    change!(app, update_card(last, &CardPatch { archived: archived(), ..Default::default() })).unwrap();
    change!(app, delete_card(last)).unwrap();
    assert!(add(&app, INBOX, "next").await > last);

    let board = change!(app, create_board("Old", Color::Red, &["List".into()])).unwrap();
    let list = app.store().board_with_lists(board).await.unwrap().lists[0].list.id;
    let card = add(&app, list, "Card").await;
    change!(app, update_board(board, &BoardPatch { archived: archived(), ..Default::default() })).unwrap();
    change!(app, delete_board(board)).unwrap();
    assert!(add(&app, INBOX, "after the board").await > card);
    assert!(app.store().card(first).await.is_ok());
}

#[test]
fn mentions_have_clear_borders() {
    let ids = |text: &str| mentions::mentions(text).collect::<Vec<_>>();
    assert_eq!(ids("#1, (#2) и #3. #4"), [1, 2, 3, 4]);
    for text in ["a#1", "я#1", "#1a", "#1я", "##1", "#1_", "_#1", "&#1;", "/#1", "# 1", "#", "#1234567890123456"] {
        assert_eq!(ids(text), [0; 0], "{text}");
    }
}

#[tokio::test]
async fn cards_know_where_they_are_mentioned() {
    let (app, _dir) = app();
    let target = add(&app, INBOX, "target").await;
    let (a, b, c) = (add(&app, INBOX, "a").await, add(&app, INBOX, "b").await, add(&app, INBOX, "c").await);
    let describe = async |id: i64, text: String| {
        change!(app, update_card(id, &CardPatch { description: Some(text.clone()), ..Default::default() })).unwrap();
    };
    let found = async || {
        let cards = app.store().card(target).await.unwrap().mentioned_in;
        let mut ids: Vec<i64> = cards.into_iter().map(|card| card.card.id).collect();
        ids.sort();
        ids
    };
    describe(a, format!("See #{target}.")).await;
    describe(c, format!("{target} pieces, x#{target}, #{target}0")).await;
    describe(target, format!("I am #{target}")).await;
    let comment = change!(app, add_comment(b, &format!("Like #{target}"))).unwrap();
    assert_eq!(found().await, [a, b]);
    change!(app, delete_comment(comment)).unwrap();
    describe(a, "Nothing".into()).await;
    assert_eq!(found().await, [0; 0]);
}

#[tokio::test]
async fn search_finds_ids_and_new_cards() {
    let (app, _dir) = app();
    let card = add(&app, INBOX, "Card").await;
    let other = add(&app, INBOX, &format!("Room {card}")).await;
    for query in [card.to_string(), format!("#{card}")] {
        let ids: Vec<i64> = app.store().search(&query).await.unwrap().iter().map(|hit| hit.card.card.id).collect();
        assert_eq!(ids, [card, other], "{query}");
    }
    assert_eq!(app.store().search(" ").await.unwrap().len(), 2);
    assert!(app.store().search("#").await.unwrap().is_empty());
}

#[tokio::test]
async fn lists_sort_their_cards() {
    let (app, _dir) = app();
    let board = change!(app, create_board("Home", Color::Blue, &["List".into()])).unwrap();
    let list = app.store().board_with_lists(board).await.unwrap().lists[0].list.id;
    let sort = async |list: i64, sort: Sort| {
        change!(app, update_list(list, &ListPatch { sort_cards: Some(sort), ..Default::default() }))
    };
    let (a, b, c) = (add(&app, list, "a").await, add(&app, list, "b").await, add(&app, list, "c").await);
    let due = async |card: i64, due: &str| {
        change!(app, update_card(card, &CardPatch { due: Some(due.into()), ..Default::default() })).unwrap();
    };
    due(b, "2027-01-05T09:30").await;
    due(c, "2027-01-05").await;
    change!(app, move_card(c, list, Some(a))).unwrap();
    for (order, expected) in [
        (Sort::Oldest, ["a", "b", "c"]),
        (Sort::Newest, ["c", "b", "a"]),
        (Sort::Due, ["c", "b", "a"]),
        (Sort::Manual, ["c", "a", "b"]),
    ] {
        sort(list, order).await.unwrap();
        assert_eq!(titles(&app, list).await, expected, "{order:?}");
        let ids: Vec<i64> =
            app.store().board_with_lists(board).await.unwrap().lists[0].cards.iter().map(|c| c.id).collect();
        let snapshot = app.store().snapshot(None).await.unwrap();
        assert_eq!(snapshot.lists.iter().find(|other| other.list.id == list).unwrap().card_ids, ids, "{order:?}");
    }

    // The creation decides, also if the cards came from another list.
    sort(list, Sort::Oldest).await.unwrap();
    change!(app, move_card(a, INBOX, None)).unwrap();
    change!(app, move_card(a, list, None)).unwrap();
    assert_eq!(titles(&app, list).await, ["a", "b", "c"]);
    let copy = change!(app, copy_board(board, "Copy", false)).unwrap();
    assert_eq!(app.store().board_with_lists(copy).await.unwrap().lists[0].list.sort_cards, Sort::Oldest);

    sort(INBOX, Sort::Newest).await.unwrap();
    assert_eq!(app.store().inbox().await.unwrap().list.sort_cards, Sort::Newest);
    let both = ListPatch { sort_cards: Some(Sort::Manual), name: Some("Other".into()), ..Default::default() };
    assert!(matches!(change!(app, update_list(INBOX, &both)), Err(Error::BadRequest(_))));
}
