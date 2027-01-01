//! The REST API of the frontend.

use std::{convert::Infallible, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::{
        IntoResponse, Response,
        sse::{Event, Sse},
    },
    routing::{delete, get, patch, post, put},
};
use futures_util::{StreamExt, stream};
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    app::{App, RequestKey},
    error::Result,
    events::{self, changes},
    notify, oauth,
    store::*,
};

type Answer<T> = Result<Json<T>>;

pub fn router() -> Router<App> {
    Router::new()
        .route("/me", get(me))
        .route("/sync", get(sync))
        .route("/events", get(events))
        .route("/boards", get(boards).post(create_board))
        .route("/boards/{id}", get(board).patch(update_board).delete(delete_board))
        .route("/boards/{id}/move", post(move_board))
        .route("/boards/{id}/lists", post(create_list))
        .route("/lists/{id}", patch(update_list).delete(delete_list))
        .route("/lists/{id}/move", post(move_list))
        .route("/inbox", get(inbox))
        .route("/cards", get(cards).post(create_card))
        .route("/cards/{id}", get(card).patch(update_card).delete(delete_card))
        .route("/cards/{id}/move", post(move_card))
        .route("/cards/{id}/checklists", post(create_checklist))
        .route("/cards/{id}/checklists/{checklist}", put(update_checklist))
        .route("/cards/{id}/comments", post(create_comment))
        .route("/checklists/{id}", delete(delete_checklist))
        .route("/items/{id}", patch(check_item))
        .route("/comments/{id}", patch(update_comment).delete(delete_comment))
        .route("/attachments/{id}", delete(delete_attachment))
        .route("/backgrounds", get(images))
        .route("/backgrounds/{id}", delete(delete_image))
        .route("/preferences", put(set_preferences))
        .route("/labels", get(labels).post(create_label))
        .route("/labels/{id}", put(update_label).delete(delete_label))
        .route("/search", get(search))
        .route("/due", get(due))
        .route("/archive", get(archive))
        .route("/archive/cards", get(archived_cards))
        .route("/connections", get(oauth::connections))
        .route("/connections/{id}", delete(oauth::disconnect))
}

#[derive(Serialize)]
struct Me {
    user: User,
    /// Notifications that the person did not read.
    unread: i64,
    /// The server can send mails.
    mail: bool,
    /// The administrators allow public boards.
    public_boards: bool,
    mcp_url: String,
    max_upload: u64,
    preferences: Preferences,
    /// The state that the other answers have at least. `/events` continues after it.
    revision: i64,
}

async fn me(State(app): State<App>, actor: Actor) -> Answer<Me> {
    let revision = app.revision().await?;
    let store = app.store(&actor);
    let (user, preferences) = (store.user().await?, store.preferences().await?);
    let (unread, settings) = (store.unread().await?, store.settings().await?);
    Ok(Json(Me {
        user,
        unread,
        mail: notify::is_available(&app),
        public_boards: settings.public_boards,
        mcp_url: app.config.mcp_url(),
        max_upload: app.config.max_upload(),
        preferences,
        revision,
    }))
}

#[derive(Deserialize)]
struct SyncQuery {
    after: Option<i64>,
}

#[derive(Serialize)]
struct Sync {
    unread: i64,
    mail: bool,
    public_boards: bool,
    /// If another person is signed in now, the app forgets everything that it has.
    user: User,
    teams: Vec<Team>,
    people: Vec<Person>,
    max_upload: u64,
    mcp_url: String,
    preferences: Preferences,
    #[serde(flatten)]
    snapshot: Snapshot,
}

/// Everything that the app shows without a connection, or what changed after a revision.
async fn sync(State(app): State<App>, actor: Actor, Query(query): Query<SyncQuery>) -> Answer<Sync> {
    let store = app.store(&actor);
    Ok(Json(Sync {
        unread: store.unread().await?,
        mail: notify::is_available(&app),
        public_boards: store.settings().await?.public_boards,
        user: store.user().await?,
        teams: store.teams().await?,
        people: store.people().await?,
        max_upload: app.config.max_upload(),
        mcp_url: app.config.mcp_url(),
        // The preferences have no old state that another change needs, so they can be newer than the revision.
        preferences: store.preferences().await?,
        snapshot: store.snapshot(query.after).await?,
    }))
}

async fn set_preferences(State(app): State<App>, actor: Actor, Json(new): Json<Preferences>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.set_preferences(&new)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn images(State(app): State<App>, actor: Actor) -> Answer<Vec<Image>> {
    Ok(Json(app.store(&actor).images().await?))
}

async fn delete_image(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_image(id).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct EventsQuery {
    after: Option<i64>,
}

/// Tells the browser which boards and cards changed. After a break, the browser sends the last ID that it knows.
async fn events(
    State(app): State<App>,
    actor: Actor,
    Query(query): Query<EventsQuery>,
    headers: HeaderMap,
) -> Response {
    let last = headers.get("last-event-id").and_then(|id| id.to_str().ok()?.parse().ok());
    let events = changes(&app, &actor, last.or(query.after), App::STREAM).map(|event| {
        let event = match event {
            events::Event::Changed { revision, change } => {
                Event::default().event("change").id(revision.to_string()).data(json!(change).to_string())
            }
            events::Event::Idle => Event::default().comment(""),
            events::Event::Lost { revision } => Event::default().event("reload").id(revision.to_string()).data("{}"),
        };
        Ok::<_, Infallible>(event)
    });
    // The first message opens the stream at once and makes the next connection quick.
    let hello = stream::once(async { Ok(Event::default().retry(Duration::from_millis(500)).comment("hello")) });
    ([("x-accel-buffering", "no")], Sse::new(hello.chain(events))).into_response()
}

#[derive(Deserialize)]
struct Before {
    before: Option<i64>,
}

async fn boards(State(app): State<App>, actor: Actor) -> Answer<Vec<Board>> {
    Ok(Json(app.store(&actor).boards(false).await?))
}

#[derive(Deserialize)]
struct NewBoard {
    name: String,
    color: Color,
    #[serde(default)]
    lists: Vec<String>,
    /// Without it, only this person sees the board.
    team_id: Option<i64>,
}

async fn create_board(
    State(app): State<App>,
    actor: Actor,
    key: RequestKey,
    Json(new): Json<NewBoard>,
) -> Answer<Board> {
    let id = app
        .create(&actor, &key, async |store| store.create_board(&new.name, new.color, &new.lists, new.team_id).await)
        .await?;
    Ok(Json(app.store(&actor).board(id).await?))
}

async fn board(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Answer<BoardWithLists> {
    Ok(Json(app.store(&actor).board_with_lists(id).await?))
}

async fn update_board(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(patch): Json<BoardPatch>,
) -> Answer<Board> {
    app.mutate(&actor, async |store| store.update_board(id, &patch).await).await?;
    Ok(Json(app.store(&actor).board(id).await?))
}

async fn delete_board(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_board(id).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn move_board(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(to): Json<Before>,
) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.move_board(id, to.before).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct NewList {
    name: String,
}

async fn create_list(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    key: RequestKey,
    Json(new): Json<NewList>,
) -> Answer<List> {
    let id = app.create(&actor, &key, async |store| store.create_list(id, &new.name, Color::Gray).await).await?;
    Ok(Json(app.store(&actor).list(id).await?))
}

async fn update_list(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(patch): Json<ListPatch>,
) -> Answer<List> {
    app.mutate(&actor, async |store| store.update_list(id, &patch).await).await?;
    Ok(Json(app.store(&actor).list(id).await?))
}

async fn delete_list(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_list(id).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn move_list(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(to): Json<Before>,
) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.move_list(id, to.before).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn inbox(State(app): State<App>, actor: Actor) -> Answer<ListWithCards> {
    Ok(Json(app.store(&actor).inbox().await?))
}

#[derive(Deserialize)]
struct CardIds {
    ids: String,
}

/// The cards that a text mentions. IDs without a card are left out.
async fn cards(State(app): State<App>, actor: Actor, Query(query): Query<CardIds>) -> Answer<Vec<LocatedCard>> {
    let ids: Vec<i64> = query.ids.split(',').filter_map(|id| id.parse().ok()).take(200).collect();
    Ok(Json(app.store(&actor).located_cards(&ids).await?))
}

async fn create_card(
    State(app): State<App>,
    actor: Actor,
    key: RequestKey,
    Json(new): Json<NewCard>,
) -> Answer<LocatedCard> {
    let id = app.create(&actor, &key, async |store| store.create_card(&new).await).await?;
    Ok(Json(app.store(&actor).located_card(id).await?))
}

async fn card(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Answer<CardDetails> {
    Ok(Json(app.store(&actor).card(id).await?))
}

async fn update_card(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(patch): Json<CardPatch>,
) -> Answer<LocatedCard> {
    app.mutate(&actor, async |store| store.update_card(id, &patch).await).await?;
    Ok(Json(app.store(&actor).located_card(id).await?))
}

async fn delete_card(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_card(id).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct CardPlace {
    list_id: i64,
    before: Option<i64>,
}

async fn move_card(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(to): Json<CardPlace>,
) -> Answer<LocatedCard> {
    app.mutate(&actor, async |store| store.move_card(id, to.list_id, to.before).await).await?;
    Ok(Json(app.store(&actor).located_card(id).await?))
}

#[derive(Deserialize)]
struct ChecklistBody {
    name: String,
    items: Vec<ChecklistItem>,
}

async fn create_checklist(
    State(app): State<App>,
    actor: Actor,
    Path(card): Path<i64>,
    key: RequestKey,
    Json(body): Json<ChecklistBody>,
) -> Answer<Checklist> {
    let id =
        app.create(&actor, &key, async |store| store.save_checklist(card, None, &body.name, &body.items).await).await?;
    Ok(Json(app.store(&actor).checklist(card, id).await?))
}

async fn update_checklist(
    State(app): State<App>,
    actor: Actor,
    Path((card, id)): Path<(i64, i64)>,
    Json(body): Json<ChecklistBody>,
) -> Answer<Checklist> {
    app.mutate(&actor, async |store| store.save_checklist(card, Some(id), &body.name, &body.items).await).await?;
    Ok(Json(app.store(&actor).checklist(card, id).await?))
}

async fn delete_checklist(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_checklist(id).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Done {
    done: bool,
}

async fn check_item(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(body): Json<Done>,
) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.check_item(id, body.done).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct CommentBody {
    body: String,
    /// Files come after the comment, so it can be without text.
    #[serde(default)]
    with_files: bool,
}

async fn create_comment(
    State(app): State<App>,
    actor: Actor,
    Path(card): Path<i64>,
    key: RequestKey,
    Json(new): Json<CommentBody>,
) -> Answer<Comment> {
    let id = app.create(&actor, &key, async |store| store.add_comment(card, &new.body, new.with_files).await).await?;
    Ok(Json(app.store(&actor).comment(id).await?))
}

async fn update_comment(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(new): Json<CommentBody>,
) -> Answer<Comment> {
    app.mutate(&actor, async |store| store.update_comment(id, &new.body).await).await?;
    Ok(Json(app.store(&actor).comment(id).await?))
}

async fn delete_comment(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_comment(id).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_attachment(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_attachment(id).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct LabelBody {
    name: String,
    color: Color,
    /// Only for a new label.
    team_id: Option<i64>,
}

async fn labels(State(app): State<App>, actor: Actor) -> Answer<Vec<Label>> {
    Ok(Json(app.store(&actor).labels().await?))
}

async fn create_label(
    State(app): State<App>,
    actor: Actor,
    key: RequestKey,
    Json(new): Json<LabelBody>,
) -> Answer<Label> {
    let create = async |store: Store| Ok(store.save_label(None, &new.name, new.color, new.team_id).await?.id);
    let id = app.create(&actor, &key, create).await?;
    Ok(Json(app.store(&actor).label(id).await?))
}

async fn update_label(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(new): Json<LabelBody>,
) -> Answer<Label> {
    Ok(Json(app.mutate(&actor, async |store| store.save_label(Some(id), &new.name, new.color, None).await).await?))
}

async fn delete_label(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_label(id).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
}

async fn search(State(app): State<App>, actor: Actor, Query(query): Query<SearchQuery>) -> Answer<Vec<SearchHit>> {
    Ok(Json(app.store(&actor).search(&query.q).await?))
}

#[derive(Deserialize)]
struct DueQuery {
    from: Option<String>,
    to: Option<String>,
    #[serde(default)]
    done: bool,
    /// Without cards of teams that other people work on.
    #[serde(default)]
    own: bool,
}

async fn due(State(app): State<App>, actor: Actor, Query(query): Query<DueQuery>) -> Answer<Vec<LocatedCard>> {
    Ok(Json(app.store(&actor).due_cards(query.from.as_deref(), query.to.as_deref(), query.done, query.own).await?))
}

async fn archived_cards(
    State(app): State<App>,
    actor: Actor,
    Query(filter): Query<ArchiveFilter>,
) -> Answer<ArchivePage> {
    Ok(Json(app.store(&actor).archive_page(&filter).await?))
}

async fn archive(State(app): State<App>, actor: Actor) -> Answer<Value> {
    let store = app.store(&actor);
    Ok(Json(json!({
        "boards": store.boards(true).await?,
        "lists": store.archived_lists().await?,
        "cards": store.archived_cards().await?,
    })))
}
