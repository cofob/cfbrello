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
