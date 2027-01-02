//! Wakes the Android app with Firebase Cloud Messaging, so that new notifications come at once. A message has no data
//! about people or cards: the app gets the notifications from this server itself. Without Firebase, the app asks from
//! time to time.

use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use http::{HeaderMap, StatusCode, header};
use rsa::{
    PrivateKey,
    pkcs1v15::SigningKey,
    pkcs8::DecodePrivateKey,
    sha2::Sha256,
    signature::{SignatureEncoding, Signer},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::form_urlencoded;

use crate::{
    app::App,
    config::Push,
    db::sql,
    error::{Error, Result, bad},
    oauth,
    platform::log_error,
    store::{Actor, Waiting, take_waiting, try_later},
};

const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

pub fn router() -> Router<App> {
    Router::new().route("/push", get(keys).put(register).delete(forget))
}

/// What the app needs to register with Firebase. One app works with many servers, so they are not a part of it.
#[derive(Serialize)]
struct Keys<'a> {
    project_id: &'a str,
    sender_id: &'a str,
    app_id: &'a str,
    api_key: &'a str,
}

#[derive(Deserialize)]
struct Package {
    package: String,
}

/// 404 if this server does not use Firebase, or does not know this build of the app.
async fn keys(State(app): State<App>, _actor: Actor, Query(query): Query<Package>) -> Result<Json<Value>> {
    let push = app.config.push.as_ref().ok_or(Error::NotFound)?;
    let client = push.clients.iter().find(|client| client.package == query.package).ok_or(Error::NotFound)?;
    let keys = Keys {
        project_id: &push.project_id,
        sender_id: &push.sender_id,
        app_id: &client.app_id,
        api_key: &client.api_key,
    };
    Ok(Json(json!(keys)))
}

#[derive(Deserialize)]
struct Device {
    /// The installation ID of Firebase.
    id: String,
}

/// The device belongs to the sign-in of the app, and goes away with it.
async fn register(
    State(app): State<App>,
    _actor: Actor,
    headers: HeaderMap,
    Json(device): Json<Device>,
) -> Result<StatusCode> {
    let grant = grant(&app, &headers).await?;
    if app.config.push.is_none() {
        return Err(Error::NotFound);
    }
    if device.id.is_empty() || device.id.len() > 500 {
        return bad("This is not an ID of Firebase");
    }
    app.db
        .batch(vec![
            // The same phone after a new sign-in.
            sql!("DELETE FROM push_device WHERE fid = ? AND grant_id <> ?", device.id, grant),
            sql!(
                "INSERT INTO push_device (grant_id, fid) VALUES (?, ?) ON CONFLICT (grant_id) DO UPDATE SET fid = excluded.fid",
                grant,
                device.id
            ),
        ])
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn forget(State(app): State<App>, _actor: Actor, headers: HeaderMap) -> Result<StatusCode> {
    let grant = grant(&app, &headers).await?;
    app.db.run(sql!("DELETE FROM push_device WHERE grant_id = ?", grant)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn grant(app: &App, headers: &HeaderMap) -> Result<i64> {
    match oauth::app_grant(app, headers).await? {
        Some(grant) => Ok(grant.id),
        None => Err(Error::Forbidden("Only the app can do this")),
    }
}

/// Wakes the phones of the people who have new notifications.
pub async fn run(app: &App) -> Result<()> {
    if app.db.is_read_only() {
        return Ok(());
    }
    let Some(push) = &app.config.push else { return Ok(()) };
    let waiting = take_waiting(&app.db).await?;
    if waiting.is_empty() {
        return Ok(());
    }
    let token = match access_token(app, push).await {
        Ok(token) => token,
        Err(error) => {
            log_error(format_args!("cannot sign in to Firebase: {error:#}"));
            return try_later(&app.db, &waiting).await;
        }
    };
    let sent = waiting.iter().map(async |device| match wake(app, push, &token, &device.fid).await {
        Ok(Answer::Sent) => Ok(None),
        Ok(Answer::Gone) => {
            app.db.run(sql!("DELETE FROM push_device WHERE fid = ?", device.fid)).await?;
            Ok(None)
        }
        Err(error) => {
            log_error(format_args!("cannot wake a phone: {error:#}"));
            Ok(Some(device.clone()))
        }
    });
    let failed: Vec<Result<Option<Waiting>>> = futures_util::future::join_all(sent).await;
    let failed: Vec<Waiting> = failed.into_iter().collect::<Result<Vec<_>>>()?.into_iter().flatten().collect();
    if failed.is_empty() { Ok(()) } else { try_later(&app.db, &failed).await }
}

enum Answer {
    Sent,
    /// The app is not on the phone anymore, or uses another project.
    Gone,
}

async fn wake(app: &App, push: &Push, token: &str, fid: &str) -> anyhow::Result<Answer> {
    let message = json!({ "message": {
        "fid": fid,
        // Only a sign to synchronize. Google sees this message.
        "data": { "sync": "1" },
        // Several messages for a phone without a connection become one.
        "android": { "priority": "HIGH", "ttl": "86400s", "collapse_key": "sync" },
    }});
    let request = http::Request::post(format!("{}/v1/projects/{}/messages:send", push.api, push.project_id))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(message.to_string().into_bytes())?;
    let response = app.http.send(request).await?;
    if response.status().is_success() {
        return Ok(Answer::Sent);
    }
    let error = serde_json::from_slice::<Value>(response.body()).unwrap_or_default()["error"].take();
    let codes = error["details"].as_array().into_iter().flatten().filter_map(|detail| detail["errorCode"].as_str());
    if codes.into_iter().any(|code| matches!(code, "UNREGISTERED" | "SENDER_ID_MISMATCH")) {
        return Ok(Answer::Gone);
    }
    let reason = error["message"].as_str().unwrap_or("no reason");
    anyhow::bail!("Firebase answered with status {}: {reason}", response.status().as_u16())
}

/// Signs in with the key of the service account.
async fn access_token(app: &App, push: &Push) -> anyhow::Result<String> {
    #[derive(Deserialize)]
    struct Now {
        now: i64,
    }
    #[derive(Deserialize)]
    struct Token {
        access_token: String,
    }
    let saved = format!("fcm {} {}", push.account.client_email, push.account.private_key_id);
    if let Some(token) = app.cache.get(&saved).await {
        return Ok(token);
    }
    // A Worker has no clock for Rust, but the database has one.
    let now = app.db.one(sql!("SELECT unixepoch() AS now")).await;
    let Now { now } = now.map_err(|error| anyhow::anyhow!("{error:?}"))?;
    let claims = json!({
        "iss": push.account.client_email, "scope": SCOPE, "aud": push.account.token_uri, "iat": now, "exp": now + 3600,
    });
    let form = form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer")
        .append_pair("assertion", &sign(&push.account.private_key, &claims)?)
        .finish();
    let request = http::Request::post(&push.account.token_uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(form.into_bytes())?;
    let response = app.http.send(request).await?;
    anyhow::ensure!(response.status().is_success(), "Google answered with status {}", response.status().as_u16());
    let Token { access_token } = serde_json::from_slice(response.body())?;
    // It works for an hour.
    app.cache.put(&saved, &access_token, Duration::from_secs(50 * 60)).await;
    Ok(access_token)
}

pub fn read_key(pem: &str) -> anyhow::Result<PrivateKey> {
    PrivateKey::from_pkcs8_pem(pem).map_err(|error| anyhow::anyhow!("the key of the service account is wrong: {error}"))
}

/// A JSON Web Token with RS256.
fn sign(key: &str, claims: &Value) -> anyhow::Result<String> {
    let encode = |value: &Value| BASE64_URL_SAFE_NO_PAD.encode(value.to_string());
    let content = format!("{}.{}", encode(&json!({ "alg": "RS256", "typ": "JWT" })), encode(claims));
    let signature = SigningKey::<Sha256>::new(read_key(key)?).try_sign(content.as_bytes())?;
    Ok(format!("{content}.{}", BASE64_URL_SAFE_NO_PAD.encode(signature.to_bytes())))
}
