//! The authorization endpoint, and the approval by a person.

use axum::{
    Json,
    extract::{Path, Query, State},
    response::{IntoResponse, Redirect, Response},
};
use http::{HeaderMap, StatusCode, Uri};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use url::Url;

use super::{APP, READ, READ_WRITE, clients};
use crate::{
    app::App,
    auth,
    config::is_loopback,
    db::{flag, sql},
    error::{Result, bad},
    secret,
    store::Actor,
};

const REQUEST_SECONDS: i64 = 10 * 60;
const CODE_SECONDS: i64 = 60;

#[derive(Deserialize)]
pub struct AuthorizeQuery {
    client_id: String,
    redirect_uri: Option<String>,
    response_type: Option<String>,
    state: Option<String>,
    scope: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
    resource: Option<String>,
}

/// Only people who are signed in get past the first lines, so nobody else can start requests to other servers.
pub async fn authorize(
    State(app): State<App>,
    headers: HeaderMap,
    uri: Uri,
    Query(query): Query<AuthorizeQuery>,
) -> Result<Response> {
    if auth::user(&app, &headers).await?.is_none() {
        let here = uri.path_and_query().map(|path| path.as_str()).unwrap_or("/");
        let here = utf8_percent_encode(here, NON_ALPHANUMERIC);
        return Ok(Redirect::to(&format!("/auth/login?return_to={here}")).into_response());
    }
    let client = clients::find(&app, query.client_id.clone()).await?;
    let redirect_uri = match &query.redirect_uri {
        Some(uri) if client.redirect_uris.iter().any(|known| clients::matches(known, uri)) => uri.clone(),
        None if client.redirect_uris.len() == 1 => client.redirect_uris[0].clone(),
        // Without a known address there is no safe place for the error.
        _ => return bad("The redirect URI does not belong to this client"),
    };
    let request = match check(&app, &query) {
        Ok((challenge, scope)) => (challenge, scope),
        Err((error, description)) => {
            let fields = [("error", error), ("error_description", description)];
            let url = answer_url(&app, &redirect_uri, query.state.as_deref(), &fields)?;
            return Ok(Redirect::to(&url).into_response());
        }
    };
    let (challenge, scope) = (request.0.to_owned(), request.1);
    let id = secret::random();
    let page = format!("/consent/{id}");
    let insert = "INSERT INTO oauth_request (id, client_id, redirect_uri, state, scope, challenge, expires_at)
        VALUES (?, ?, ?, ?, ?, ?, unixepoch() + ?)";
    app.db.run(sql!(insert, id, client.id, redirect_uri, query.state, scope, challenge, REQUEST_SECONDS)).await?;
    Ok(Redirect::to(&page).into_response())
}

/// Returns the PKCE challenge and the scope.
fn check<'a>(app: &App, query: &'a AuthorizeQuery) -> Result<(&'a str, &'static str), (&'static str, &'static str)> {
    if query.response_type.as_deref() != Some("code") {
        return Err(("unsupported_response_type", "Only the response type code is supported"));
    }
    let challenge = query.code_challenge.as_deref().filter(|challenge| challenge.len() == 43);
    let (Some(challenge), Some("S256")) = (challenge, query.code_challenge_method.as_deref()) else {
        return Err(("invalid_request", "PKCE with S256 is required"));
    };
    if !is_our_resource(app, query.resource.as_deref()) {
        return Err(("invalid_target", "The resource is not this MCP server"));
    }
    let scopes: Vec<&str> = query.scope.as_deref().unwrap_or(READ_WRITE).split_whitespace().collect();
    if scopes.contains(&APP) {
        return Ok((challenge, APP));
    }
    Ok((challenge, if scopes.contains(&"write") || !scopes.contains(&READ) { READ_WRITE } else { READ }))
}

/// Old clients send no resource. Tokens of this server work only for this server.
pub fn is_our_resource(app: &App, resource: Option<&str>) -> bool {
    let Some(resource) = resource else { return true };
    let resource = resource.trim_end_matches('/');
    resource == app.config.mcp_url() || resource == app.config.origin()
}

/// Adds the fields of an answer, the state, and the issuer (RFC 9207) to a redirect URI.
fn answer_url(app: &App, redirect_uri: &str, state: Option<&str>, fields: &[(&str, &str)]) -> Result<String> {
    let mut url = Url::parse(redirect_uri)?;
    url.query_pairs_mut()
        .extend_pairs(fields)
        .extend_pairs(state.map(|state| ("state", state)))
        .append_pair("iss", &app.config.origin());
    Ok(url.into())
}

#[derive(Serialize)]
pub struct Consent {
    client: String,
    /// The host that published the metadata of the client. Null for a client that registered itself.
    verified_host: Option<String>,
    redirect_to: String,
    /// The answer goes to a program on the computer of the browser.
    loopback: bool,
    write: bool,
    /// The client is an app with all rights of the person.
    app: bool,
}

pub async fn consent(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Consent>> {
    #[derive(Deserialize)]
    struct Asked {
        client_id: String,
        name: String,
        redirect_uri: String,
        scope: String,
    }
    let query = "SELECT client_id, name, redirect_uri, scope FROM oauth_request JOIN oauth_client c ON c.id = client_id
        WHERE oauth_request.id = ? AND expires_at > unixepoch()";
    let asked: Asked = app.db.one(sql!(query, id)).await?;
    let redirect = Url::parse(&asked.redirect_uri)?;
    let host = |url: &Url| url.host_str().map(str::to_owned);
    Ok(Json(Consent {
        client: asked.name,
        verified_host: Url::parse(&asked.client_id).ok().as_ref().and_then(host),
        redirect_to: host(&redirect)
            .filter(|_| redirect.scheme().starts_with("http"))
            .unwrap_or(format!("{}:", redirect.scheme())),
        loopback: is_loopback(&redirect),
        write: asked.scope == READ_WRITE,
        app: asked.scope == APP,
    }))
}

#[derive(Deserialize)]
pub struct Decision {
    allow: bool,
    /// The person can give less than the client asks for.
    write: bool,
}

#[derive(Serialize)]
pub struct Decided {
    redirect: String,
}

pub async fn decide(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<String>,
    Json(decision): Json<Decision>,
) -> Result<Json<Decided>> {
    let code = secret::random();
    let hash = secret::hash(&code);
    #[derive(Deserialize)]
    struct Request {
        client_id: String,
        redirect_uri: String,
        state: Option<String>,
        scope: String,
        challenge: String,
    }
    let delete = "DELETE FROM oauth_request WHERE id = ? AND expires_at > unixepoch()
        RETURNING client_id, redirect_uri, state, scope, challenge";
    let request: Request = app.db.one(sql!(delete, id)).await?;
    if decision.allow {
        let full = decision.write || request.scope == APP;
        let scope = if full { request.scope.as_str() } else { READ };
        let code = "INSERT INTO oauth_code (hash, grant_id, redirect_uri, challenge, expires_at)
            VALUES (?, last_insert_rowid(), ?, ?, unixepoch() + ?)";
        app.db
            .batch(vec![
                sql!(
                    "INSERT INTO oauth_grant (client_id, user_id, scope) VALUES (?, ?, ?)",
                    request.client_id,
                    actor.id(),
                    scope
                ),
                sql!(code, hash, request.redirect_uri, request.challenge, CODE_SECONDS),
            ])
            .await?;
    }
    let field = if decision.allow { ("code", code.as_str()) } else { ("error", "access_denied") };
    Ok(Json(Decided { redirect: answer_url(&app, &request.redirect_uri, request.state.as_deref(), &[field])? }))
}

#[derive(Serialize, Deserialize)]
pub struct Connection {
    id: i64,
    client: String,
    #[serde(deserialize_with = "flag")]
    write: bool,
    #[serde(deserialize_with = "flag")]
    app: bool,
    /// Unix seconds.
    created_at: i64,
    last_used_at: Option<i64>,
}

pub async fn connections(State(app): State<App>, actor: Actor) -> Result<Json<Vec<Connection>>> {
    let query = "SELECT g.id, c.name AS client, g.scope = ? AS write, g.scope = ? AS app, g.created_at, g.last_used_at
        FROM oauth_grant g JOIN oauth_client c ON c.id = g.client_id
        WHERE g.user_id = ? ORDER BY g.id DESC";
    Ok(Json(app.db.all(sql!(query, READ_WRITE, APP, actor.id())).await?))
}

pub async fn disconnect(State(app): State<App>, actor: Actor, Path(id): Path<i64>) -> Result<StatusCode> {
    app.db.run(sql!("DELETE FROM oauth_grant WHERE id = ? AND user_id = ?", id, actor.id())).await?;
    Ok(StatusCode::NO_CONTENT)
}
