use clap::Parser;
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::{app::App, error::Error, server::Options};

/// The schema until a version.
fn old_database(version: usize) -> rusqlite::Connection {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    let migrations = [
        include_str!("../../migrations/001_init.sql"),
        include_str!("../../migrations/002_appearance.sql"),
        include_str!("../../migrations/003_changes.sql"),
        include_str!("../../migrations/004_rules.sql"),
        include_str!("../../migrations/005_google.sql"),
        include_str!("../../migrations/006_app.sql"),
        include_str!("../../migrations/007_archive.sql"),
        include_str!("../../migrations/008_card_numbers.sql"),
        include_str!("../../migrations/009_sort.sql"),
        include_str!("../../migrations/010_calendar.sql"),
    ];
    for migration in &migrations[..version] {
        conn.execute_batch(migration).unwrap();
    }
    conn
}

/// The first person, who has everything from the time before others came.
fn me() -> Actor {
    Actor::user(1)
}

fn app() -> (App, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_str().unwrap();
    let options = Options::parse_from(["cfbrello", "--public-url=http://localhost", "--data-dir", data]);
    (options.open().unwrap(), dir)
}

/// Changes something as the owner.
macro_rules! change {
    ($app:expr, $method:ident($($argument:expr),*)) => {
        $app.mutate(&me(), async |store| store.$method($($argument),*).await).await
    };
}

async fn add(app: &App, list_id: i64, title: &str) -> i64 {
    let new = NewCard { list_id, title: title.into(), top: false, fields: NewCardFields::default() };
    change!(app, create_card(&new)).unwrap()
}

async fn titles(app: &App, list: i64) -> Vec<String> {
    app.store(&me()).cards_of(list).await.unwrap().into_iter().map(|card| card.title).collect()
}

#[tokio::test]
async fn cards_move_between_lists_and_the_inbox() {
    let (app, _dir) = app();
    let board = change!(app, create_board("Home", Color::Blue, &["Today".into(), "Later".into()], None)).unwrap();
    let lists = app.store(&me()).board_with_lists(board).await.unwrap().lists;
    assert_eq!(lists.iter().map(|list| list.list.name.as_str()).collect::<Vec<_>>(), ["Today", "Later"]);
    let list = lists[0].list.id.get();
    let (a, b, c) = (add(&app, list, "a").await, add(&app, list, "b").await, add(&app, list, "c").await);
    change!(app, move_card(c, list, Some(a))).unwrap();
    assert_eq!(titles(&app, list).await, ["c", "a", "b"]);
    change!(app, move_card(a, INBOX, None)).unwrap();
    change!(app, move_card(b, INBOX, Some(a))).unwrap();
    assert_eq!(titles(&app, list).await, ["c"]);
    assert_eq!(titles(&app, INBOX).await, ["b", "a"]);
    assert_eq!(app.store(&me()).card(a).await.unwrap().history[0].data, json!({ "from": "Today", "to": "Inbox" }));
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
        .mutate(&me(), async |store| {
            store.move_card(ids[0], INBOX, None).await?;
            store.update_card(ids[0], &CardPatch { label_ids: Some(vec![99]), ..Default::default() }).await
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
    let comment = change!(app, add_comment(card, "срочно", false)).unwrap();
    for query in ["МОЛ", "ромаш", "молоко купить", "сроч", "\"ромашка\" OR (", "молоко*"]
    {
        let found = app.store(&me()).search(query).await.unwrap().len();
        // "OR" is a word like all others, so this query has no result.
        assert_eq!(found, usize::from(!query.contains("OR")), "{query}");
    }
    assert!(app.store(&me()).search("\" * ( -").await.unwrap().is_empty());
    change!(app, delete_comment(comment)).unwrap();
    assert!(app.store(&me()).search("срочно").await.unwrap().is_empty());
    change!(app, update_card(card, &CardPatch { archived: Some(true), ..Default::default() })).unwrap();
    assert!(app.store(&me()).search("молоко").await.unwrap().is_empty());
}

#[tokio::test]
async fn deletion_needs_the_archive_and_removes_everything() {
    #[derive(Deserialize)]
    struct Count {
        cards: i64,
        blobs: i64,
    }
    let (app, _dir) = app();
    let board = change!(app, create_board("Old", Color::Red, &["List".into()], None)).unwrap();
    let list = app.store(&me()).board_with_lists(board).await.unwrap().lists[0].list.id.get();
    let card = add(&app, list, "Card").await;
    let blob = NewBlob { key: "key".into(), mime: "text/plain".into(), size: 1 };
    change!(app, add_attachment(FilePlace::Card(card), "a.txt", &blob)).unwrap();
    change!(app, add_comment(card, "text", false)).unwrap();
    assert!(matches!(change!(app, delete_board(board)), Err(Error::BadRequest(_))));
    change!(app, update_board(board, &BoardPatch { archived: Some(true), ..Default::default() })).unwrap();
    change!(app, delete_board(board)).unwrap();
    assert!(matches!(app.store(&me()).card(card).await, Err(Error::NotFound)));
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
        Ok(app.store(&me()).located_card(card).await?.card.due)
    };
    assert_eq!(set("2027-01-05T09:30:00").await.unwrap().as_deref(), Some("2027-01-05T09:30"));
    assert_eq!(
        app.store(&me()).due_cards(Some("2027-01-05"), Some("2027-01-05"), false, false).await.unwrap().len(),
        1
    );
    assert_eq!(app.store(&me()).due_cards(Some("2027-01-06"), None, false, false).await.unwrap().len(), 0);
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
    let one = app.store(&me()).checklist(card, id).await.unwrap().items[0].id;
    change!(app, check_item(one.unwrap(), true)).unwrap();
    // An ID of another list, or one that does not exist, gives a new item.
    let items = [item(Some(99), "new", false), item(one, "one", true)];
    change!(app, save_checklist(card, Some(id), "Steps", &items)).unwrap();
    let next = app.store(&me()).checklist(card, id).await.unwrap();
    assert_eq!(next.items.iter().map(|item| item.text.as_str()).collect::<Vec<_>>(), ["new", "one"]);
    assert_eq!(next.items[1].id, one);
    let summary = app.store(&me()).located_card(card).await.unwrap().card;
    assert_eq!((summary.checklist_done, summary.checklist_total), (1, 2));
}

#[tokio::test]
async fn unknown_ids_are_not_found() {
    let (app, _dir) = app();
    assert!(matches!(change!(app, create_list(99, "x", Color::Gray)), Err(Error::NotFound)));
    assert!(matches!(change!(app, move_card(99, INBOX, None)), Err(Error::NotFound)));
    assert!(matches!(change!(app, add_comment(99, "x", false)), Err(Error::NotFound)));
    assert!(matches!(change!(app, update_list(INBOX, &ListPatch::default())), Err(Error::BadRequest(_))));
}

#[tokio::test]
async fn backgrounds_fall_back_to_the_style() {
    let (app, _dir) = app();
    let board = change!(app, create_board("Home", Color::Blue, &[], None)).unwrap();
    let blob = NewBlob { key: "key".into(), mime: "image/png".into(), size: 1 };
    let image = change!(app, add_image("a.png", &blob)).unwrap();
    let patch = BoardPatch { image_id: Some(image), dim: Some(200), ..Default::default() };
    change!(app, update_board(board, &patch)).unwrap();
    let changed = app.store(&me()).board(board).await.unwrap();
    assert_eq!((changed.image_id, changed.dim), (Some(image), 90));
    change!(app, delete_image(image)).unwrap();
    assert_eq!(app.store(&me()).board(board).await.unwrap().image_id, None);
    assert!(matches!(change!(app, update_board(board, &patch)), Err(Error::NotFound)));
    change!(app, update_board(board, &BoardPatch { style: Some(Style::Plain), ..Default::default() })).unwrap();
    assert_eq!(app.store(&me()).board(board).await.unwrap().style, Style::Plain);
}

#[tokio::test]
async fn preferences_have_defaults() {
    let (app, _dir) = app();
    assert!(app.store(&me()).preferences().await.unwrap().accent.is_none());
    let insert = "INSERT INTO user_preferences (user_id, data) VALUES (1, ?)";
    app.db.run(sql!(insert, r#"{"accent":"pink","old":1}"#)).await.unwrap();
    assert_eq!(app.store(&me()).preferences().await.unwrap().accent, Some(Color::Pink));
}

/// Makes a card look as if it came into its list some days ago.
async fn age(app: &App, card: i64, days: i64) {
    let update = "UPDATE card SET listed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-' || ? || ' days') WHERE id = ?";
    app.db.run(sql!(update, days, card)).await.unwrap();
}

#[tokio::test]
async fn old_cards_go_to_the_archive() {
    let (app, _dir) = app();
    let board = change!(app, create_board("Home", Color::Blue, &["Done".into(), "Other".into()], None)).unwrap();
    let lists = app.store(&me()).board_with_lists(board).await.unwrap().lists;
    let (list, other) = (lists[0].list.id.get(), lists[1].list.id.get());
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
    let history = app.store(&me()).card(cards[0]).await.unwrap().history;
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
    let copy = app.store(&me()).board_with_lists(copy).await.unwrap();
    let days = |name: &str| copy.lists.iter().find(|list| list.list.name == name).unwrap().list.archive_after_days;
    assert_eq!((days("Done"), days("Other")), (Some(7), None));
    change!(app, update_list(list, &rule(0))).unwrap();
    age(&app, cards[1], 100).await;
    app.archive_expired().await.unwrap();
    assert_eq!(titles(&app, list).await.len(), 3);
}

#[test]
fn old_databases_know_when_cards_came() {
    let conn = old_database(6);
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

    let board = change!(app, create_board("Old", Color::Red, &["List".into()], None)).unwrap();
    let list = app.store(&me()).board_with_lists(board).await.unwrap().lists[0].list.id.get();
    let card = add(&app, list, "Card").await;
    change!(app, update_board(board, &BoardPatch { archived: archived(), ..Default::default() })).unwrap();
    change!(app, delete_board(board)).unwrap();
    assert!(add(&app, INBOX, "after the board").await > card);
    assert!(app.store(&me()).card(first).await.is_ok());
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
        let cards = app.store(&me()).card(target).await.unwrap().mentioned_in;
        let mut ids: Vec<i64> = cards.into_iter().map(|card| card.card.id).collect();
        ids.sort();
        ids
    };
    describe(a, format!("See #{target}.")).await;
    describe(c, format!("{target} pieces, x#{target}, #{target}0")).await;
    describe(target, format!("I am #{target}")).await;
    let comment = change!(app, add_comment(b, &format!("Like #{target}"), false)).unwrap();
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
        let ids: Vec<i64> = app.store(&me()).search(&query).await.unwrap().iter().map(|hit| hit.card.card.id).collect();
        assert_eq!(ids, [card, other], "{query}");
    }
    assert_eq!(app.store(&me()).search(" ").await.unwrap().len(), 2);
    assert!(app.store(&me()).search("#").await.unwrap().is_empty());
}

#[tokio::test]
async fn lists_sort_their_cards() {
    let (app, _dir) = app();
    let board = change!(app, create_board("Home", Color::Blue, &["List".into()], None)).unwrap();
    let list = app.store(&me()).board_with_lists(board).await.unwrap().lists[0].list.id.get();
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
            app.store(&me()).board_with_lists(board).await.unwrap().lists[0].cards.iter().map(|c| c.id).collect();
        let snapshot = app.store(&me()).snapshot(None).await.unwrap();
        assert_eq!(snapshot.lists.iter().find(|other| other.list.id.get() == list).unwrap().card_ids, ids, "{order:?}");
    }

    // The creation decides, also if the cards came from another list.
    sort(list, Sort::Oldest).await.unwrap();
    change!(app, move_card(a, INBOX, None)).unwrap();
    change!(app, move_card(a, list, None)).unwrap();
    assert_eq!(titles(&app, list).await, ["a", "b", "c"]);
    let copy = change!(app, copy_board(board, "Copy", false)).unwrap();
    assert_eq!(app.store(&me()).board_with_lists(copy).await.unwrap().lists[0].list.sort_cards, Sort::Oldest);

    sort(INBOX, Sort::Newest).await.unwrap();
    assert_eq!(app.store(&me()).inbox().await.unwrap().list.sort_cards, Sort::Newest);
    let both = ListPatch { sort_cards: Some(Sort::Manual), name: Some("Other".into()), ..Default::default() };
    assert!(matches!(change!(app, update_list(INBOX, &both)), Err(Error::BadRequest(_))));
}

#[test]
fn old_events_keep_their_places() {
    let conn = old_database(9);
    conn.execute_batch(
        "INSERT INTO card (id, list_id, title, position, due) VALUES (1, 1, 'deadline', 0, '2026-12-31T16:22'),
           (2, 1, 'long', 1, '2026-12-31T23:00'), (3, 1, 'from Google', 2, '2026-12-31T10:00'),
           (4, 1, 'task', 3, '2026-12-31'), (5, 1, 'moved', 4, '2027-01-01T10:00');
         INSERT INTO google_link (card_id, kind, remote_id, title, due, done, minutes, notes) VALUES
           (1, 'event', 'a', 'deadline', '2026-12-31T16:22', 0, 30, 'x'),
           (2, 'event', 'b', 'long', '2026-12-31T23:00', 0, 120, 'x'),
           (3, 'event', 'c', 'from Google', '2026-12-31T10:00', 0, 30, NULL),
           (4, 'task', 'd', 'task', '2026-12-31', 0, 30, 'x'),
           (5, 'event', 'e', 'moved', '2026-12-31T10:00', 0, 60, 'x');",
    )
    .unwrap();
    conn.execute_batch(include_str!("../../migrations/010_calendar.sql")).unwrap();
    let period = |table: &str, id: &str, card: i64| -> (Option<String>, String) {
        let query = format!("SELECT start, due FROM {table} WHERE {id} = ?");
        conn.query_row(&query, [card], |row| Ok((row.get(0)?, row.get(1)?))).unwrap()
    };
    let both = |start: &str, due: &str| (Some(start.to_owned()).filter(|start| !start.is_empty()), due.to_owned());
    // The deadline stays, so the event moves with the next synchronization.
    assert_eq!(period("card", "id", 1), both("", "2026-12-31T16:22"));
    assert_eq!(period("google_link", "card_id", 1), both("", "2026-12-31T16:52"));
    for (card, expected) in [
        (2, both("2026-12-31T23:00", "2027-01-01T01:00")),
        (3, both("2026-12-31T10:00", "2026-12-31T10:30")),
        (4, both("", "2026-12-31")),
    ] {
        assert_eq!(period("card", "id", card), expected);
        assert_eq!(period("google_link", "card_id", card), expected);
    }
    assert_eq!(period("card", "id", 5), both("", "2027-01-01T10:00"));
    let change: String = conn.query_row("SELECT data FROM change", [], |row| row.get(0)).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&change).unwrap(), json!({ "boards": [], "cards": [2, 3] }));

    // Without such cards, there is no change.
    let empty = old_database(9);
    empty.execute_batch(include_str!("../../migrations/010_calendar.sql")).unwrap();
    assert_eq!(empty.query_row("SELECT count(*) FROM change", [], |row| row.get::<_, i64>(0)).unwrap(), 0);
}

#[tokio::test]
async fn cards_go_to_the_lists_of_their_days() {
    let (app, _dir) = app();
    let names = ["Today", "Week", "Later", "Waiting", "Done"].map(String::from);
    let board = change!(app, create_board("Home", Color::Blue, &names, None)).unwrap();
    let ids: Vec<i64> =
        app.store(&me()).board_with_lists(board).await.unwrap().lists.iter().map(|list| list.list.id.get()).collect();
    let [today, week, later, waiting, done] = ids[..] else { panic!() };
    let rule = async |list: i64, takes: Takes| {
        change!(app, update_list(list, &ListPatch { takes_due: Some(takes), ..Default::default() }))
    };
    for (list, takes) in [(today, Takes::Today), (week, Takes::Week), (later, Takes::Later)] {
        rule(list, takes).await.unwrap();
    }
    let collects = ListPatch { collects_done: Some(true), ..Default::default() };
    change!(app, update_list(done, &collects)).unwrap();
    assert!(matches!(rule(done, Takes::Today).await, Err(Error::BadRequest(_))));
    assert!(matches!(change!(app, update_list(today, &collects)), Err(Error::BadRequest(_))));
    // Each day is the last one of a week for some start of the week, so this test works on all days.
    let set_week = async |days_left: i64| {
        let now: jiff::civil::Date = app.store(&me()).clock(Scope::User(1)).await.unwrap().time[..10].parse().unwrap();
        let start = (i64::from(now.weekday().to_sunday_zero_offset()) + days_left + 1).rem_euclid(7);
        let preferences = Preferences { week_start: Some(start as u8), ..Default::default() };
        app.mutate(&me(), async |store| store.set_preferences(&preferences)).await.unwrap();
    };
    set_week(3).await;
    let day = |days: i64| {
        let time = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * days);
        time.strftime("%Y-%m-%d").to_string()
    };
    let list_of = async |card: i64| app.store(&me()).located_card(card).await.unwrap().card.list_id.get();
    let new = async |list_id: i64, due: String| {
        let fields = NewCardFields { due: Some(due), ..Default::default() };
        let new = NewCard { list_id, title: "Card".into(), top: false, fields };
        change!(app, create_card(&new)).unwrap()
    };
    let due = async |card: i64, due: String| {
        change!(app, update_card(card, &CardPatch { due: Some(due.clone()), ..Default::default() })).unwrap();
    };

    let card = new(later, day(0)).await;
    assert_eq!(list_of(card).await, today);
    for (days, list) in [(1, week), (3, week), (4, later), (-5, today)] {
        due(card, day(days)).await;
        assert_eq!(list_of(card).await, list, "{days}");
    }
    let history = app.store(&me()).card(card).await.unwrap().history;
    assert_eq!(history[0].data, json!({ "from": "Later", "to": "Today", "rule": "Today" }));
    // The start decides.
    due(card, day(10)).await;
    change!(app, update_card(card, &CardPatch { start: Some(day(2)), ..Default::default() })).unwrap();
    assert_eq!(list_of(card).await, week);

    // Other lists and cards without a date keep their cards.
    let waits = new(waiting, day(0)).await;
    let free = add(&app, later, "Free").await;
    due(card, String::new()).await;
    app.sort_by_date().await.unwrap();
    assert_eq!((list_of(waits).await, list_of(free).await, list_of(card).await), (waiting, later, week));

    // The owner can start earlier, and the day brings cards only closer.
    let early = new(later, day(5)).await;
    change!(app, move_card(early, today, None)).unwrap();
    let next = new(later, day(5)).await;
    let revision = app.revision().await.unwrap();
    app.sort_by_date().await.unwrap();
    assert_eq!(app.revision().await.unwrap(), revision);
    set_week(6).await;
    app.sort_by_date().await.unwrap();
    assert_eq!((list_of(early).await, list_of(next).await), (today, week));
    assert_eq!(&*app.store(&me()).card(next).await.unwrap().history[0].actor, "auto");
    app.db.run(sql!("UPDATE card SET due = ? WHERE id = ?", day(0), next)).await.unwrap();
    change!(app, update_card(early, &CardPatch { done: Some(true), ..Default::default() })).unwrap();
    app.sort_by_date().await.unwrap();
    assert_eq!((list_of(early).await, list_of(next).await), (done, today));

    // One list of a board has a rule, and without a list for today, the week takes the card.
    rule(waiting, Takes::Later).await.unwrap();
    assert_eq!(app.store(&me()).list(later).await.unwrap().takes_due, Takes::None);
    rule(today, Takes::None).await.unwrap();
    assert_eq!(list_of(new(waiting, day(0)).await).await, week);
}

#[tokio::test]
async fn events_that_are_over_are_done() {
    let (app, _dir) = app();
    let names = ["Later".into(), "Done".into()];
    let board = change!(app, create_board("Home", Color::Blue, &names, None)).unwrap();
    let done = app.store(&me()).board_with_lists(board).await.unwrap().lists[1].list.id.get();
    let collects = ListPatch { collects_done: Some(true), ..Default::default() };
    change!(app, update_list(done, &collects)).unwrap();
    let calendar = ImportedCalendar { id: "own".into(), board_id: board, label_id: None };
    change!(app, import_calendars(std::slice::from_ref(&calendar))).unwrap();
    let event = |id: &str, occurrence: &str, day: &str| Occurrence {
        event_id: id.into(),
        occurrence: occurrence.into(),
        repeats: !occurrence.is_empty(),
        title: id.into(),
        start: Some(format!("{day}T10:00")),
        due: format!("{day}T11:00"),
        ..Default::default()
    };
    // Returns whether something changed, and the title, the due date, and the list of each card.
    let import = async |time: &str, events: &[Occurrence]| {
        let clock = Clock::new(time.parse().unwrap(), None, 1).unwrap();
        let changed = app.store(&me()).import_events(&calendar, events, &clock, false).await.unwrap();
        change!(app, import_events(&calendar, events, &clock, true)).unwrap();
        assert!(!app.store(&me()).import_events(&calendar, events, &clock, false).await.unwrap(), "{time}");
        let mut cards = Vec::new();
        for list in app.store(&me()).board_with_lists(board).await.unwrap().lists {
            cards.extend(list.cards.into_iter().map(|card| (card.title, card.due.unwrap(), list.list.name.clone())));
        }
        cards.sort();
        (changed, cards)
    };
    let card = |id: &str, day: &str, list: &str| (id.to_owned(), format!("{day}T11:00"), list.to_owned());
    let (first, second) = (event("a", "", "2027-03-01"), event("b", "2027-03-01T10:00", "2027-03-01"));
    let next = event("b", "2027-04-10T10:00", "2027-04-10");
    let (_, cards) = import("2027-03-01T10:30:00Z", &[first.clone(), second]).await;
    assert_eq!(cards, [card("a", "2027-03-01", "Later"), card("b", "2027-03-01", "Later")]);
    // Google does not send what is over.
    let over = [card("a", "2027-03-01", "Done"), card("b", "2027-03-01", "Done")];
    assert_eq!(import("2027-03-01T11:00:00Z", &[]).await, (true, over.to_vec()));
    assert_eq!(import("2027-03-02T11:00:00Z", &[]).await, (false, over.to_vec()));

    // The next event of the series was too far away before.
    let (_, cards) = import("2027-03-12T11:00:00Z", &[next]).await;
    assert_eq!(cards, [card("a", "2027-03-01", "Done"), card("b", "2027-04-10", "Later")]);

    // The owner can open a card again whose event is over.
    let id = app.store(&me()).find_cards(&CardFilter { query: Some("a".into()), ..Default::default() }).await.unwrap();
    let id = id[0].card.card.id;
    let open = CardPatch { done: Some(false), title: Some("mine".into()), ..Default::default() };
    change!(app, update_card(id, &open)).unwrap();
    let next = event("b", "2027-04-10T10:00", "2027-04-10");
    assert!(!import("2027-03-12T11:00:00Z", std::slice::from_ref(&next)).await.0);

    // An event that is not there anymore takes its card away.
    let (_, cards) = import("2027-03-12T11:00:00Z", &[]).await;
    assert_eq!(cards, [card("mine", "2027-03-01", "Done")]);
    let (_, cards) = import("2027-03-12T11:00:00Z", &[next]).await;
    assert_eq!(cards.len(), 2);
}

#[test]
fn the_first_person_gets_everything() {
    let conn = old_database(10);
    conn.execute_batch(
        "INSERT INTO board (id, name, starred, position) VALUES (1, 'Home', 1, 3), (2, 'Work', 0, 1);
         INSERT INTO list (id, board_id, name, position) VALUES (2, 1, 'Open', 0);
         INSERT INTO label (id, name, color) VALUES (1, 'Garden', 'green');
         INSERT INTO card (id, list_id, title, position) VALUES (1, 1, 'a', 0), (2, 2, 'b', 0);
         INSERT INTO comment (card_id, body, actor) VALUES (1, 'Hi', 'mcp:Claude');
         INSERT INTO activity (card_id, actor, kind, data) VALUES (1, 'ui', 'created', '{}'), (1, 'auto', 'moved', '{}');
         INSERT INTO session (hash, expires_at) VALUES ('s', 1);
         INSERT INTO oauth_client (id, name, redirect_uris) VALUES ('c', 'Claude', '[]');
         INSERT INTO oauth_grant (client_id, scope) VALUES ('c', 'read');
         INSERT INTO preferences (id, data) VALUES (1, '{\"accent\":\"pink\"}');
         INSERT INTO google_account (id, refresh_token, origin, calendar_id, time_zone, calendars)
           VALUES (1, 'r', 'o', 'c', 'Europe/Warsaw', '[]');
         INSERT INTO google_link (card_id, kind, remote_id, title, done) VALUES (2, 'task', 't', 'b', 0);
         INSERT INTO google_calendar (id, board_id, label_id) VALUES ('w', 1, 1);
         INSERT INTO google_import (card_id, calendar_id, event_id, repeats, url) VALUES (1, 'w', 'e', 0, '');",
    )
    .unwrap();
    let migration = include_str!("../../migrations/011_users.sql");
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    conn.execute_batch(migration).unwrap();
    let count = |query: &str| conn.query_row::<i64, _, _>(query, [], |row| row.get(0)).unwrap();
    for table in ["session", "oauth_grant", "comment", "google_user", "google_card", "google_source", "google_event"] {
        assert_eq!(count(&format!("SELECT count(*) FROM {table} WHERE user_id = 1")), 1, "{table}");
    }
    for table in ["label", "list"] {
        assert_eq!(count(&format!("SELECT count(*) FROM {table} WHERE owner_id = 1")), 1, "{table}");
    }
    assert_eq!(count("SELECT count(*) FROM board_access WHERE user_id = 1 AND role = 4"), 2);
    assert_eq!(count("SELECT position FROM board_user WHERE board_id = 1 AND starred"), 3);
    assert_eq!(count("SELECT count(*) FROM activity WHERE user_id IS NULL"), 1);
    // The old version still runs for a moment.
    conn.execute_batch("INSERT INTO board (id, name, position) VALUES (3, 'Late', 9);").unwrap();
    assert_eq!(count("SELECT owner_id FROM board WHERE id = 3"), 1);
    assert_eq!(count("SELECT locked_until > unixepoch() + 3600 FROM google_account"), 1);
}

/// Adds a person. Returns the actor.
async fn join(app: &App, name: &str) -> Actor {
    let token = format!("token of {name}");
    let new = NewInvitation { team_id: None, board_id: None, role: None, email: None };
    change!(app, create_invitation(&new, &token)).unwrap();
    let identity = Identity { sub: name.into(), username: Some(name.into()), ..Default::default() };
    let hash = crate::secret::hash(&token);
    let id = app.mutate(Actor::system("server"), async |store| store.join(&identity, &hash).await).await.unwrap();
    Actor::user(id)
}

#[tokio::test]
async fn everybody_has_an_own_inbox() {
    let (app, _dir) = app();
    let anna = join(&app, "anna").await;
    let mine = add(&app, INBOX, "mine").await;
    let new = NewCard { list_id: INBOX, title: "hers".into(), top: false, fields: NewCardFields::default() };
    let hers = app.mutate(&anna, async |store| store.create_card(&new).await).await.unwrap();
    assert_eq!(titles(&app, INBOX).await, ["mine"]);
    let inbox = app.store(&anna).inbox().await.unwrap();
    let inbox = serde_json::to_value(inbox).unwrap();
    assert_eq!((&inbox["id"], &inbox["cards"][0]["list_id"]), (&json!(1), &json!(1)));
    assert_eq!(inbox["cards"][0]["title"], "hers");
    let found = app.store(&anna).find_cards(&CardFilter { list_id: Some(INBOX), ..Default::default() }).await.unwrap();
    assert_eq!(found.len(), 1);
    assert!(matches!(app.store(&anna).card(mine).await, Err(Error::NotFound)));
    assert!(matches!(change!(app, move_card(hers, INBOX, None)), Err(Error::NotFound)));
    let real = app.store(&anna).inbox().await.unwrap().list.id.get();
    assert!(real > 1);
    assert!(matches!(change!(app, move_card(mine, real, None)), Err(Error::NotFound)));
}

#[tokio::test]
async fn labels_follow_cards_to_a_team() {
    let (app, _dir) = app();
    let anna = join(&app, "anna").await;
    let team = change!(app, create_team("Band", Color::Blue, Some("Europe/Warsaw"))).unwrap();
    change!(app, set_member(team, anna.id().unwrap(), false)).unwrap();
    let board = change!(app, create_board("Songs", Color::Blue, &["Open".into()], Some(team))).unwrap();
    let list = app.store(&me()).board_with_lists(board).await.unwrap().lists[0].list.id.get();
    let own = change!(app, save_label(None, "Loud", Color::Red, None)).unwrap().id;
    let card = add(&app, INBOX, "Song").await;
    change!(app, update_card(card, &CardPatch { label_ids: Some(vec![own]), ..Default::default() })).unwrap();
    change!(app, move_card(card, list, None)).unwrap();
    let moved = app.store(&anna).located_card(card).await.unwrap().card;
    assert_eq!((moved.labels.len(), moved.labels[0].name.as_str()), (1, "Loud"));
    assert_eq!(moved.labels[0].team_id, Some(team));
    // The label of a person does not fit on a board of a team.
    let patch = CardPatch { label_ids: Some(vec![own]), ..Default::default() };
    assert!(matches!(change!(app, update_card(card, &patch)), Err(Error::NotFound)));
    assert_eq!(app.store(&anna).labels().await.unwrap().len(), 1);
    // On the way back, the own label is there already.
    change!(app, move_card(card, INBOX, None)).unwrap();
    assert_eq!(app.store(&me()).located_card(card).await.unwrap().card.labels[0].id, own);
    assert!(matches!(app.store(&anna).card(card).await, Err(Error::NotFound)));
}

#[tokio::test]
async fn boards_move_to_teams_with_their_rules() {
    let (app, _dir) = app();
    let anna = join(&app, "anna").await;
    let team = change!(app, create_team("Band", Color::Blue, None)).unwrap();
    change!(app, set_member(team, anna.id().unwrap(), false)).unwrap();
    let board = change!(app, create_board("Songs", Color::Blue, &["Open".into()], None)).unwrap();
    let list = app.store(&me()).board_with_lists(board).await.unwrap().lists[0].list.id.get();
    let own = change!(app, save_label(None, "Loud", Color::Red, None)).unwrap().id;
    change!(app, update_list(list, &ListPatch { add_label_id: Some(own), ..Default::default() })).unwrap();
    let card = add(&app, list, "Song").await;
    assert!(app.store(&anna).boards(false).await.unwrap().is_empty());
    change!(app, give_board(board, Some(team))).unwrap();
    let seen = app.store(&anna).board_with_lists(board).await.unwrap();
    assert_eq!(seen.board.role, Role::Editor);
    let label = seen.lists[0].list.add_label_id.unwrap();
    assert_ne!(label, own);
    assert_eq!(app.store(&anna).card(card).await.unwrap().card.card.labels[0].id, label);
    change!(app, set_team_role(board, None)).unwrap();
    assert!(app.store(&anna).boards(false).await.unwrap().is_empty());
    change!(app, set_board_member(board, anna.id().unwrap(), Role::Viewer)).unwrap();
    assert_eq!(app.store(&anna).board(board).await.unwrap().role, Role::Viewer);
    change!(app, give_board(board, None)).unwrap();
    assert!(app.store(&anna).boards(false).await.unwrap().is_empty());
    assert_eq!(app.store(&me()).card(card).await.unwrap().card.card.labels[0].id, own);
}

#[tokio::test]
async fn teams_keep_an_administrator() {
    let (app, _dir) = app();
    let anna = join(&app, "anna").await;
    let anna_id = anna.id().unwrap();
    let team = app.mutate(&anna, async |store| store.create_team("Band", Color::Blue, None).await).await.unwrap();
    let leave = app.mutate(&anna, async |store| store.remove_member(team, anna_id).await).await;
    assert!(matches!(leave, Err(Error::BadRequest(_))));
    // The administrator of the site does not see teams of others, but can help when nobody is left.
    assert!(app.store(&me()).teams().await.unwrap().is_empty());
    assert!(change!(app, set_member(team, 1, true)).is_err());
    let disable = AccountPatch { disabled: Some(true), admin: None };
    change!(app, update_account(anna_id, &disable, None)).unwrap();
    assert_eq!(app.store(&me()).lost_teams().await.unwrap().len(), 1);
    change!(app, set_member(team, 1, true)).unwrap();
    assert_eq!(app.store(&me()).teams().await.unwrap().len(), 1);
    change!(app, delete_account(anna_id)).unwrap();
    assert!(app.store(&me()).lost_teams().await.unwrap().is_empty());
}

#[tokio::test]
async fn invitations_work_one_time() {
    let (app, _dir) = app();
    let team = change!(app, create_team("Band", Color::Blue, None)).unwrap();
    let new = NewInvitation { team_id: Some(team), board_id: None, role: Some(Role::Viewer), email: None };
    change!(app, create_invitation(&new, "token")).unwrap();
    let hash = crate::secret::hash("token");
    let joined = futures_util::future::join_all(["anna", "boris"].map(|name| {
        let (app, hash) = (app.clone(), hash.clone());
        async move {
            let identity = Identity { sub: name.into(), username: Some("same".into()), ..Default::default() };
            app.mutate(Actor::system("server"), async |store| store.join(&identity, &hash).await).await
        }
    }))
    .await;
    assert_eq!(joined.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(app.store(&me()).team(team).await.unwrap().members.len(), 2);
}
