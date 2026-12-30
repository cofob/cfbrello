use axum::{
    extract::{Request, State},
    middleware::Next,
    response::{IntoResponse, Response},
};
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use serde::Deserialize;

use crate::{
    app::App,
    db::{Statement, sql},
    error::{Error, Result},
    oauth, secret,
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
pub async fn start(app: &App) -> Result<HeaderValue> {
    let token = secret::random();
    let hash = secret::hash(&token);
    app.db.run(sql!("INSERT INTO session (hash, expires_at) VALUES (?, unixepoch() + ?)", hash, LIFETIME)).await?;
    Ok(set_cookie(app, "session", &token, LIFETIME))
}

#[derive(Deserialize)]
struct Session {
    /// Seconds until the session ends.
    rest: i64,
}

async fn find(app: &App, headers: &HeaderMap) -> Result<Option<Session>> {
    let Some(token) = cookie(app, headers, "session") else { return Ok(None) };
    let query = "SELECT expires_at - unixepoch() AS rest FROM session WHERE hash = ? AND expires_at > unixepoch()";
    app.db.optional(sql!(query, secret::hash(token))).await
}

pub async fn is_owner(app: &App, headers: &HeaderMap) -> Result<bool> {
    Ok(find(app, headers).await?.is_some())
}

/// Lets the owner in, from the browser or from the app.
pub async fn require_owner(State(app): State<App>, request: Request, next: Next) -> Result<Response> {
    if !request.headers().contains_key(header::AUTHORIZATION) {
        return require_browser(State(app), request, next).await;
    }
    // Other sites cannot send this header, so it needs no check of the origin.
    if oauth::is_app(&app, request.headers()).await? { Ok(next.run(request).await) } else { Err(Error::Unauthorized) }
}

/// Lets only the browser of the owner in. Changes must also come from a page of this site.
pub async fn require_browser(State(app): State<App>, request: Request, next: Next) -> Result<Response> {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        check_origin(&app, request.headers())?;
    }
    let session = find(&app, request.headers()).await?.ok_or(Error::Unauthorized)?;
    let token = cookie(&app, request.headers(), "session").unwrap_or_default().to_owned();
    let mut response = next.run(request).await;
    // Once a day, the 30 days start again.
    if session.rest < LIFETIME - DAY {
        app.db.run(extend(&token)).await?;
        response.headers_mut().append(header::SET_COOKIE, set_cookie(&app, "session", &token, LIFETIME));
    }
    Ok(response)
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
