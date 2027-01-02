use axum::{
    extract::{Request, State},
    middleware::Next,
    response::{IntoResponse, Response},
};
use http::{HeaderMap, StatusCode, header};
use serde::Deserialize;

use super::{APP, READ_WRITE, token::APP_SECONDS};
use crate::{
    app::App,
    db::{flag, sql},
    error::Result,
    secret,
    store::{Actor, Viewer},
};

/// The approval behind a request of an MCP client.
#[derive(Clone, Debug)]
pub struct Access {
    pub grant: i64,
    /// `mcp:<client>`, for the history.
    pub actor: Actor,
    pub write: bool,
}

/// Lets in only requests with an access token.
pub async fn require_token(State(app): State<App>, mut request: Request, next: Next) -> Result<Response> {
    let token = bearer(request.headers()).map(secret::hash);
    let access = match &token {
        Some(hash) => access(&app, hash).await?,
        None => None,
    };
    let Some(access) = access else {
        let error = if token.is_some() { r#"error="invalid_token", "# } else { "" };
        return Ok(challenge(&app, StatusCode::UNAUTHORIZED, error));
    };
    // The header is in requests since 2026-07-28. Tools check the scope again for older clients.
    if !access.write && is_write_call(request.headers()) {
        return Ok(challenge(&app, StatusCode::FORBIDDEN, r#"error="insufficient_scope", "#));
    }
    request.extensions_mut().insert(access);
    Ok(next.run(request).await)
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let (scheme, token) = headers.get(header::AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

fn is_write_call(headers: &HeaderMap) -> bool {
    let is = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    is("mcp-method") == Some("tools/call") && is("mcp-name").is_some_and(crate::mcp::is_write_tool)
}

/// Tells the client where it gets a token, and for which scopes.
fn challenge(app: &App, status: StatusCode, error: &str) -> Response {
    let origin = app.config.origin();
    let value = format!(
        r#"Bearer {error}scope="{READ_WRITE}", resource_metadata="{origin}/.well-known/oauth-protected-resource/mcp""#
    );
    (status, [(header::WWW_AUTHENTICATE, value)]).into_response()
}

#[derive(Deserialize)]
struct Found {
    id: i64,
    user_id: i64,
    name: String,
    scope: String,
    /// The time of the last use changes at most once a minute.
    #[serde(deserialize_with = "flag")]
    stale: bool,
}

async fn access(app: &App, hash: &str) -> Result<Option<Access>> {
    let query = "SELECT g.id, g.user_id, c.name, g.scope, coalesce(g.last_used_at, 0) < unixepoch() - 60 AS stale
        FROM oauth_token t JOIN oauth_grant g ON g.id = t.grant_id JOIN oauth_client c ON c.id = g.client_id
        JOIN user u ON u.id = g.user_id AND u.disabled_at IS NULL WHERE t.hash = ? AND NOT t.refresh AND t.expires_at > unixepoch() AND g.scope <> ?";
    let Some(found) = app.db.optional::<Found>(sql!(query, hash, APP)).await? else { return Ok(None) };
    if found.stale && !app.db.is_read_only() {
        app.db.run(sql!("UPDATE oauth_grant SET last_used_at = unixepoch() WHERE id = ?", found.id)).await?;
    }
    let name = format!("mcp:{}", found.name).into();
    let actor = Actor { name, viewer: Viewer::User(found.user_id), grant: Some(found.id) };
    Ok(Some(Access { grant: found.id, actor, write: found.scope == READ_WRITE }))
}

/// The approval of the app, and its person.
pub struct AppGrant {
    pub id: i64,
    pub user: i64,
}

/// The approval behind a request with a token of the app. With each use, its time starts again.
pub async fn app_grant(app: &App, headers: &HeaderMap) -> Result<Option<AppGrant>> {
    #[derive(Deserialize)]
    struct Found {
        id: i64,
        user_id: i64,
        #[serde(deserialize_with = "flag")]
        stale: bool,
    }
    let Some(hash) = bearer(headers).map(secret::hash) else { return Ok(None) };
    let query = "SELECT g.id, g.user_id, coalesce(g.last_used_at, 0) < unixepoch() - 60 AS stale
        FROM oauth_token t JOIN oauth_grant g ON g.id = t.grant_id
        JOIN user u ON u.id = g.user_id AND u.disabled_at IS NULL WHERE t.hash = ? AND t.expires_at > unixepoch() AND g.scope = ?";
    let Some(found) = app.db.optional::<Found>(sql!(query, hash, APP)).await? else { return Ok(None) };
    if found.stale && !app.db.is_read_only() {
        app.db
            .batch(vec![
                sql!("UPDATE oauth_grant SET last_used_at = unixepoch() WHERE id = ?", found.id),
                sql!("UPDATE oauth_token SET expires_at = unixepoch() + ? WHERE hash = ?", APP_SECONDS, hash),
            ])
            .await?;
    }
    Ok(Some(AppGrant { id: found.id, user: found.user_id }))
}

/// Whether the person still allows the client. Long streams ask this again.
pub async fn is_active(app: &App, grant: i64) -> Result<bool> {
    #[derive(Deserialize)]
    struct Id {}
    Ok(app
        .db
        .optional::<Id>(sql!(
            "SELECT g.id FROM oauth_grant g JOIN user u ON u.id = g.user_id WHERE g.id = ? AND u.disabled_at IS NULL",
            grant
        ))
        .await?
        .is_some())
}
