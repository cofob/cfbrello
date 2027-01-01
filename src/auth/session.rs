use axum::{
    extract::{FromRequestParts, Request, State},
    middleware::Next,
    response::{IntoResponse, Response},
};
use http::{HeaderMap, HeaderValue, Method, StatusCode, header, request::Parts};
use serde::Deserialize;

use crate::{
    app::App,
    db::{Statement, sql},
    error::{Error, Result},
    oauth, secret,
    store::Actor,
};

const LIFETIME: i64 = 30 * 24 * 60 * 60;
const DAY: i64 = 24 * 60 * 60;

/// Browsers accept `__Host-` cookies only over HTTPS, so local development has no prefix.
pub fn cookie_name(app: &App, name: &str) -> String {
    let secure = app.config.public_url.scheme() == "https";
    format!("{}cfbrello-{name}", if secure { "__Host-" } else { "" })
}

pub fn set_cookie(app: &App, name: &str, value: &str, max_age: i64) -> HeaderValue {
    let secure = if app.config.public_url.scheme() == "https" { "; Secure" } else { "" };
    let name = cookie_name(app, name);
    HeaderValue::from_str(&format!("{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}"))
        .expect("cookie values are base64url")
}

pub fn cookie<'a>(app: &App, headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let name = cookie_name(app, name);
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

/// Creates a session and returns its cookie.
pub async fn start(app: &App, user: i64) -> Result<HeaderValue> {
    let token = secret::random();
    let hash = secret::hash(&token);
    let insert = "INSERT INTO session (hash, user_id, expires_at) VALUES (?, ?, unixepoch() + ?)";
    app.db.run(sql!(insert, hash, user, LIFETIME)).await?;
    Ok(set_cookie(app, "session", &token, LIFETIME))
}

#[derive(Deserialize)]
struct Session {
    user_id: i64,
    /// Seconds until the session ends.
    rest: i64,
}

async fn find(app: &App, headers: &HeaderMap) -> Result<Option<Session>> {
    let Some(token) = cookie(app, headers, "session") else { return Ok(None) };
    let query = "SELECT s.user_id, s.expires_at - unixepoch() AS rest FROM session s JOIN user u ON u.id = s.user_id
        WHERE s.hash = ? AND s.expires_at > unixepoch() AND u.disabled_at IS NULL";
    app.db.optional(sql!(query, secret::hash(token))).await
}

/// The person who is signed in with this browser.
pub async fn user(app: &App, headers: &HeaderMap) -> Result<Option<i64>> {
    Ok(find(app, headers).await?.map(|session| session.user_id))
}

/// Lets people in, from the browser or from the app. The request then has an `Actor`.
pub async fn require_user(State(app): State<App>, mut request: Request, next: Next) -> Result<Response> {
    if !request.headers().contains_key(header::AUTHORIZATION) {
        return require_browser(State(app), request, next).await;
    }
    // Other sites cannot send this header, so it needs no check of the origin.
    let user = oauth::app_grant(&app, request.headers()).await?.ok_or(Error::Unauthorized)?.user;
    request.extensions_mut().insert(Actor::user(user));
    Ok(next.run(request).await)
}

/// Lets people in only from the browser. Changes must also come from a page of this site.
pub async fn require_browser(State(app): State<App>, mut request: Request, next: Next) -> Result<Response> {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        check_origin(&app, request.headers())?;
    }
    let session = find(&app, request.headers()).await?.ok_or(Error::Unauthorized)?;
    request.extensions_mut().insert(Actor::user(session.user_id));
    let token = cookie(&app, request.headers(), "session").unwrap_or_default().to_owned();
    let mut response = next.run(request).await;
    // Once a day, the 30 days start again.
    if session.rest < LIFETIME - DAY && !app.db.is_read_only() {
        app.db.run(extend(&token)).await?;
        response.headers_mut().append(header::SET_COOKIE, set_cookie(&app, "session", &token, LIFETIME));
    }
    Ok(response)
}

impl<S: Sync> FromRequestParts<S> for Actor {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self> {
        parts.extensions.get().cloned().ok_or(Error::Unauthorized)
    }
}

fn extend(token: &str) -> Statement {
    sql!("UPDATE session SET expires_at = unixepoch() + ? WHERE hash = ?", LIFETIME, secret::hash(token))
}

fn check_origin(app: &App, headers: &HeaderMap) -> Result<()> {
    match headers.get(header::ORIGIN) {
        Some(origin) if origin.as_bytes() == app.config.origin().as_bytes() => Ok(()),
        _ => Err(Error::Forbidden("The request does not come from this site")),
    }
}

pub async fn logout(State(app): State<App>, headers: HeaderMap) -> Result<Response> {
    check_origin(&app, &headers)?;
    if let Some(token) = cookie(&app, &headers, "session") {
        app.db.run(sql!("DELETE FROM session WHERE hash = ?", secret::hash(token))).await?;
    }
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, set_cookie(&app, "session", "", 0))]).into_response())
}
