//! Public boards: everybody with the link reads them without a sign-in.
//!
//! The answers have their own types, so a new field of a card is not public until somebody adds it here.

use std::collections::{BTreeMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, State},
    response::{IntoResponse, Response},
    routing::get,
};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use serde::Serialize;
use serde_json::Value;

use crate::{
    app::App,
    error::{Error, Result},
    files, secret,
    store::*,
};

pub fn router() -> Router<App> {
    Router::new()
        .route("/api/public/{key}", get(board))
        .route("/api/public/{key}/image", get(image))
        .route("/api/public/{key}/cards/{id}", get(card))
        .route("/api/public/{key}/files/{id}/{name}", get(file))
}

#[derive(Serialize)]
struct PublicBoard {
    name: String,
    color: Color,
    style: Style,
    /// The board has a picture as its background.
    image: bool,
    dim: i64,
    lists: Vec<PublicList>,
}

#[derive(Serialize)]
struct PublicList {
    id: i64,
    name: String,
    color: Color,
    cards: Vec<PublicCard>,
}

#[derive(Serialize)]
struct PublicLabel {
    id: i64,
    name: String,
    color: Color,
}

#[derive(Serialize)]
struct PublicCard {
    id: i64,
    title: String,
    start: Option<String>,
    due: Option<String>,
    done: bool,
    labels: Vec<PublicLabel>,
    /// Names.
    assignees: Vec<String>,
    has_description: bool,
    checklist_done: i64,
    checklist_total: i64,
    comments: i64,
    attachments: i64,
    cover: Option<PublicFile>,
}

#[derive(Clone, Serialize)]
struct PublicFile {
    id: i64,
    /// Null for a file of the card itself.
    comment_id: Option<i64>,
    name: String,
    mime: String,
    size: i64,
}

#[derive(Serialize)]
struct PublicChecklist {
    id: i64,
    name: String,
    items: Vec<PublicItem>,
}

#[derive(Serialize)]
struct PublicItem {
    text: String,
    done: bool,
}

#[derive(Serialize)]
struct PublicComment {
    id: i64,
    body: String,
    /// Null if the board hides the names.
    author: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct PublicActivity {
    id: i64,
    kind: String,
    data: BTreeMap<&'static str, String>,
    author: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct PublicDetails {
    #[serde(flatten)]
    card: PublicCard,
    list: String,
    description: String,
    checklists: Vec<PublicChecklist>,
    files: Vec<PublicFile>,
    discussion: Vec<PublicComment>,
    history: Vec<PublicActivity>,
}

/// A public board, as everybody on the internet sees it.
struct Open {
    store: Store,
    id: i64,
    show: Public,
}

async fn open(app: &App, key: &str) -> Result<Open> {
    let id = app.store(&Actor::system("server")).public_board(key).await?;
    let store = app.store(&Actor::public(id));
    let show = store.public(id).await?;
    Ok(Open { store, id, show })
}

/// Files of comments are as public as the comments.
fn is_shown(file: &Attachment, show: &Public) -> bool {
    show.files && (show.comments || file.comment_id.is_none())
}

fn public_file(file: &Attachment) -> PublicFile {
    PublicFile {
        id: file.id,
        comment_id: file.comment_id,
        name: file.name.clone(),
        mime: file.mime.clone(),
        size: file.size,
    }
}

fn public_card(card: Card, show: &Public, covers: &[Attachment]) -> PublicCard {
    let hidden = |count: i64, shown: bool| if shown { count } else { 0 };
    PublicCard {
        id: card.id,
        title: card.title,
        start: card.start,
        due: card.due,
        done: card.done,
        labels: card.labels.into_iter().map(|Label { id, name, color, .. }| PublicLabel { id, name, color }).collect(),
        assignees: card.assignees.into_iter().filter(|_| show.people).map(|person| person.name).collect(),
        has_description: card.has_description,
        checklist_done: card.checklist_done,
        checklist_total: card.checklist_total,
        comments: hidden(card.comments, show.comments),
        attachments: hidden(card.attachments, show.files),
        cover: card
            .cover
            .and_then(|id| covers.iter().find(|file| file.id == id && is_shown(file, show)))
            .map(public_file),
    }
}

/// The name of an author. Programs have names too, and they also tell something about the people.
fn author(actor: &str, author: Option<&Person>, show: &Public) -> Option<String> {
    let name = match author {
        Some(person) => person.name.clone(),
        None => actor.trim_start_matches('@').trim_start_matches("mcp:").to_owned(),
    };
    show.people.then_some(name)
}

/// The answer with a validator, so that an open page can ask often.
fn answer(headers: &HeaderMap, value: &impl Serialize) -> Result<Response> {
    let body = serde_json::to_string(value)?;
    let tag = format!("\"{}\"", &secret::hash(&body)[..32]);
    let same = headers.get(header::IF_NONE_MATCH).is_some_and(|known| known.as_bytes() == tag.as_bytes());
    let mut response = if same {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        Json(serde_json::value::RawValue::from_string(body)?).into_response()
    };
    let headers = response.headers_mut();
    headers.insert(header::ETAG, HeaderValue::from_str(&tag)?);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    Ok(response)
}

async fn board(State(app): State<App>, Path(key): Path<String>, headers: HeaderMap) -> Result<Response> {
    let Open { store, id, show } = open(&app, &key).await?;
    let BoardWithLists { board, lists } = store.board_with_lists(id).await?;
    let covers = if show.files { store.covers().await? } else { Vec::new() };
    let lists = lists.into_iter().map(|ListWithCards { list, cards }| PublicList {
        id: list.id.get(),
        name: list.name,
        color: list.color,
        cards: cards.into_iter().map(|card| public_card(card, &show, &covers)).collect(),
    });
    let Board { name, color, style, image_id, dim, .. } = board;
    answer(&headers, &PublicBoard { name, color, style, image: image_id.is_some(), dim, lists: lists.collect() })
}

async fn card(State(app): State<App>, Path((key, id)): Path<(String, i64)>, headers: HeaderMap) -> Result<Response> {
    let Open { store, id: board, show } = open(&app, &key).await?;
    store.check_visible(id).await?;
    let details = store.card(id).await?;
    let lists: HashSet<String> =
        store.board_with_lists(board).await?.lists.into_iter().map(|list| list.list.name).collect();
    let files: Vec<Attachment> = details.files.into_iter().filter(|file| is_shown(file, &show)).collect();
    let LocatedCard { card, list, .. } = details.card;
    let comments = details.discussion.into_iter().filter(|_| show.comments).map(|comment| PublicComment {
        id: comment.id,
        author: author(&comment.actor, comment.author.as_ref(), &show),
        body: comment.body,
        created_at: comment.created_at,
    });
    let history = details.history.into_iter().filter(|_| show.history).filter_map(|activity| {
        Some(PublicActivity {
            id: activity.id,
            data: public_data(&activity, &show, &lists)?,
            author: author(&activity.actor, activity.author.as_ref(), &show),
            kind: activity.kind,
            created_at: activity.created_at,
        })
    });
    let checklists = details.checklists.into_iter().map(|Checklist { id, name, items }| PublicChecklist {
        id,
        name,
        items: items.into_iter().map(|item| PublicItem { text: item.text, done: item.done }).collect(),
    });
    let answered = PublicDetails {
        card: public_card(card, &show, &files),
        list,
        description: details.description,
        checklists: checklists.collect(),
        files: files.iter().map(public_file).collect(),
        discussion: comments.collect(),
        history: history.collect(),
    };
    answer(&headers, &answered)
}

/// The parts of a change that everybody can see. None hides the whole change.
fn public_data(activity: &Activity, show: &Public, lists: &HashSet<String>) -> Option<BTreeMap<&'static str, String>> {
    let fields: &[&'static str] = match activity.kind.as_str() {
        "attachment_added" | "attachment_deleted" if show.files => &["name"],
        "assigned" if show.people => &["from", "to"],
        "created" => &["list"],
        "moved" => &["from", "to"],
        "renamed" | "due_changed" | "labels_changed" => &["from", "to"],
        "described" | "done" | "reopened" | "archived" | "restored" => &[],
        "checklist_added" | "checklist_deleted" => &["name"],
        "item_checked" | "item_unchecked" => &["text"],
        _ => return None,
    };
    // A card can come from a private board, and the name of its old list is not for everybody.
    let places = matches!(activity.kind.as_str(), "created" | "moved");
    let text = |name: &str| activity.data.get(name).and_then(Value::as_str).map(str::to_owned);
    let fields = fields.iter().filter_map(|&name| Some((name, text(name)?)));
    Some(fields.filter(|(_, text)| !places || lists.contains(text)).collect())
}

async fn file(
    State(app): State<App>,
    Path((key, id, _name)): Path<(String, i64, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    let Open { store, show, .. } = open(&app, &key).await?;
    let attachment = store.attachment(id).await?;
    if !is_shown(&attachment, &show) {
        return Err(Error::NotFound);
    }
    store.check_visible(attachment.card_id).await?;
    for_everybody(files::send(&app, attachment.into(), &headers).await?)
}

async fn image(State(app): State<App>, Path(key): Path<String>, headers: HeaderMap) -> Result<Response> {
    let Open { store, id, .. } = open(&app, &key).await?;
    let image = store.board(id).await?.image_id.ok_or(Error::NotFound)?;
    for_everybody(files::send(&app, store.image(image).await?.into(), &headers).await?)
}

/// A board can stop to be public at any time, so nobody keeps its files for long.
fn for_everybody(mut response: Response) -> Result<Response> {
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=60"));
    response.headers_mut().insert("x-robots-tag", HeaderValue::from_static("noindex"));
    Ok(response)
}
