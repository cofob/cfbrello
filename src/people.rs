//! The REST API for people, teams, invitations, and the access to boards. MCP clients cannot do these things.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{delete, get, patch, post, put},
};
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    app::{App, RequestKey},
    error::{Result, bad},
    notify, secret,
    store::*,
};

type Answer<T> = Result<Json<T>>;
const DONE: Result<StatusCode> = Ok(StatusCode::NO_CONTENT);

pub fn router() -> Router<App> {
    Router::new()
        .route("/people", get(people))
        .route("/time-zone", put(set_time_zone))
        .route("/teams", get(teams).post(create_team))
        .route("/teams/{id}", get(team).patch(update_team).delete(delete_team))
        .route("/teams/{id}/members", post(add_member))
        .route("/teams/{id}/members/{user}", put(set_member).delete(remove_member))
        .route("/boards/{id}/access", get(access).patch(update_access))
        .route("/boards/{id}/members", post(add_board_member))
        .route("/boards/{id}/members/{user}", put(set_board_member).delete(remove_board_member))
        .route("/boards/{id}/team", put(give_board))
        .route("/invitations", get(invitations).post(create_invitation))
        .route("/invitations/{id}", delete(delete_invitation))
        .route("/invitations/{id}/link", post(renew_invitation))
        .route("/invitations/accept", post(accept_invitation))
        .route("/accounts", get(accounts))
        .route("/accounts/{id}", patch(update_account).delete(delete_account))
        .route("/settings", get(settings).put(set_settings))
}

/// Works without a sign-in: the page of an invitation shows where it leads.
pub fn public_router() -> Router<App> {
    Router::new().route("/api/open-invitation", post(open_invitation))
}

async fn people(State(app): State<App>, actor: Actor) -> Answer<Vec<Person>> {
    Ok(Json(app.store(&actor).people().await?))
}

#[derive(Deserialize)]
struct Zone {
    time_zone: String,
}

async fn set_time_zone(State(app): State<App>, actor: Actor, Json(body): Json<Zone>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.set_time_zone(&body.time_zone).await).await?;
    DONE
}

// ---- Teams

#[derive(Serialize)]
struct Teams {
    teams: Vec<Team>,
    /// For administrators of the site: teams that need a new administrator.
    lost: Vec<Team>,
}

async fn teams(State(app): State<App>, actor: Actor) -> Answer<Teams> {
    let store = app.store(&actor);
    let lost = if store.user().await?.admin { store.lost_teams().await? } else { Vec::new() };
    Ok(Json(Teams { teams: store.teams().await?, lost }))
}

#[derive(Deserialize)]
struct NewTeam {
    name: String,
    color: Color,
    time_zone: Option<String>,
}

async fn create_team(State(app): State<App>, actor: Actor, key: RequestKey, Json(new): Json<NewTeam>) -> Answer<Team> {
    let create = async |store: Store| store.create_team(&new.name, new.color, new.time_zone.as_deref()).await;
    let id = app.create(&actor, &key, create).await?;
    Ok(Json(app.store(&actor).team(id).await?))
}

async fn team(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Answer<Team> {
    Ok(Json(app.store(&actor).team(id).await?))
}

async fn update_team(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(patch): Json<TeamPatch>,
) -> Answer<Team> {
    app.mutate(&actor, async |store| store.update_team(id, &patch).await).await?;
    Ok(Json(app.store(&actor).team(id).await?))
}

async fn delete_team(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_team(id).await).await?;
    DONE
}

/// A person by the ID or by the name for mentions.
#[derive(Deserialize)]
struct Who {
    user_id: Option<i64>,
    handle: Option<String>,
}

impl Who {
    async fn id(&self, app: &App, actor: &Actor) -> Result<i64> {
        match (self.user_id, &self.handle) {
            (Some(id), _) => Ok(id),
            (None, Some(handle)) => Ok(app.store(actor).person_by_handle(handle).await?.id),
            _ => bad("Give user_id or handle"),
        }
    }
}

#[derive(Deserialize)]
struct NewMember {
    #[serde(flatten)]
    who: Who,
    #[serde(default)]
    admin: bool,
}

async fn add_member(
    State(app): State<App>,
    actor: Actor,
    Path(team): Path<i64>,
    Json(new): Json<NewMember>,
) -> Result<StatusCode> {
    let user = new.who.id(&app, &actor).await?;
    app.mutate(&actor, async |store| store.set_member(team, user, new.admin).await).await?;
    DONE
}

#[derive(Deserialize)]
struct MemberBody {
    admin: bool,
}

async fn set_member(
    State(app): State<App>,
    actor: Actor,
    Path((team, user)): Path<(i64, i64)>,
    Json(body): Json<MemberBody>,
) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.set_member(team, user, body.admin).await).await?;
    DONE
}

async fn remove_member(
    State(app): State<App>,
    actor: Actor,
    Path((team, user)): Path<(i64, i64)>,
) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.remove_member(team, user).await).await?;
    DONE
}

// ---- Boards

async fn access(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Answer<Access> {
    Ok(Json(app.store(&actor).access(id).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum TeamRole {
    None,
    Viewer,
    Commenter,
    Editor,
}

#[derive(Deserialize)]
struct AccessPatch {
    /// The role of members of the team without their own role.
    team_role: Option<TeamRole>,
    public: Option<PublicPatch>,
}

async fn update_access(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(patch): Json<AccessPatch>,
) -> Answer<Access> {
    app.mutate(&actor, async |store| {
        if let Some(role) = &patch.team_role {
            let role = match role {
                TeamRole::None => None,
                TeamRole::Viewer => Some(Role::Viewer),
                TeamRole::Commenter => Some(Role::Commenter),
                TeamRole::Editor => Some(Role::Editor),
            };
            store.set_team_role(id, role).await?;
        }
        match &patch.public {
            Some(public) => store.set_public(id, public).await,
            None => Ok(()),
        }
    })
    .await?;
    Ok(Json(app.store(&actor).access(id).await?))
}

#[derive(Deserialize)]
struct NewBoardMember {
    #[serde(flatten)]
    who: Who,
    role: Role,
}

async fn add_board_member(
    State(app): State<App>,
    actor: Actor,
    Path(board): Path<i64>,
    Json(new): Json<NewBoardMember>,
) -> Result<StatusCode> {
    let user = new.who.id(&app, &actor).await?;
    app.mutate(&actor, async |store| store.set_board_member(board, user, new.role).await).await?;
    DONE
}

#[derive(Deserialize)]
struct RoleBody {
    role: Role,
}

async fn set_board_member(
    State(app): State<App>,
    actor: Actor,
    Path((board, user)): Path<(i64, i64)>,
    Json(body): Json<RoleBody>,
) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.set_board_member(board, user, body.role).await).await?;
    DONE
}

async fn remove_board_member(
    State(app): State<App>,
    actor: Actor,
    Path((board, user)): Path<(i64, i64)>,
) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.remove_board_member(board, user).await).await?;
    DONE
}

#[derive(Deserialize)]
struct Owner {
    /// Null makes it a board of only this person.
    team_id: Option<i64>,
}

async fn give_board(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(owner): Json<Owner>,
) -> Answer<Board> {
    app.mutate(&actor, async |store| store.give_board(id, owner.team_id).await).await?;
    Ok(Json(app.store(&actor).board(id).await?))
}

// ---- Invitations

#[derive(Deserialize)]
struct Place {
    team: Option<i64>,
    board: Option<i64>,
}

async fn invitations(State(app): State<App>, actor: Actor, Query(place): Query<Place>) -> Answer<Vec<Invitation>> {
    Ok(Json(app.store(&actor).invitations(place.team, place.board).await?))
}

#[derive(Serialize)]
struct Invited {
    #[serde(flatten)]
    invitation: Invitation,
    /// Only this answer has it, because the database knows only its hash.
    url: String,
    /// A mail with the link went out.
    mailed: bool,
}

fn invitation_url(app: &App, token: &str) -> String {
    format!("{}/invite/{token}", app.config.origin())
}

async fn create_invitation(
    State(app): State<App>,
    actor: Actor,
    Json(mut new): Json<NewInvitation>,
) -> Answer<Invited> {
    new.email = new.email.map(|email| email.trim().to_owned()).filter(|email| !email.is_empty());
    let token = secret::random();
    let id = app.mutate(&actor, async |store| store.create_invitation(&new, &token).await).await?;
    let invitation = app.store(&actor).invitation(id).await?;
    let url = invitation_url(&app, &token);
    let mailed = notify::send_invitation(&app, &invitation, &url).await;
    Ok(Json(Invited { invitation, url, mailed }))
}

/// Makes a new link, for example if the first one got lost. It goes only to the person who asks.
async fn renew_invitation(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Answer<Invited> {
    let token = secret::random();
    app.mutate(&actor, async |store| store.renew_invitation(id, &token).await).await?;
    let invitation = app.store(&actor).invitation(id).await?;
    Ok(Json(Invited { invitation, url: invitation_url(&app, &token), mailed: false }))
}

async fn delete_invitation(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_invitation(id).await).await?;
    DONE
}

#[derive(Deserialize)]
struct Token {
    token: String,
}

/// The secret is in the body, so that it is in no log.
async fn open_invitation(State(app): State<App>, Json(body): Json<Token>) -> Answer<Value> {
    let store = app.store(&Actor::system("server"));
    let Invitation { by, team, board, role, expires_at, .. } =
        store.open_invitation(&secret::hash(&body.token)).await?;
    Ok(Json(json!({ "by": by, "team": team, "board": board, "role": role, "expires_at": expires_at })))
}

async fn accept_invitation(State(app): State<App>, actor: Actor, Json(body): Json<Token>) -> Answer<Value> {
    let hash = secret::hash(&body.token);
    let Invitation { team_id, board_id, .. } = app.mutate(&actor, async |store| store.accept(&hash).await).await?;
    Ok(Json(json!({ "team_id": team_id, "board_id": board_id })))
}

// ---- The site

async fn accounts(State(app): State<App>, actor: Actor) -> Answer<Vec<Account>> {
    Ok(Json(app.store(&actor).accounts(app.config.owner_sub.as_deref()).await?))
}

async fn update_account(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    Json(patch): Json<AccountPatch>,
) -> Result<StatusCode> {
    let owner = app.config.owner_sub.as_deref();
    app.mutate(&actor, async |store| store.update_account(id, &patch, owner).await).await?;
    DONE
}

async fn delete_account(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.delete_account(id).await).await?;
    DONE
}

async fn settings(State(app): State<App>, actor: Actor) -> Answer<Settings> {
    Ok(Json(app.store(&actor).settings().await?))
}

async fn set_settings(State(app): State<App>, actor: Actor, Json(new): Json<Settings>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.set_settings(&new).await).await?;
    DONE
}
