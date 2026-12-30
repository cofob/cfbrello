//! Uploads and downloads of attachments.

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use futures_util::TryStreamExt;
use http::{HeaderMap, HeaderValue, StatusCode, header};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;

use crate::{
    app::{App, OWNER, RequestKey, is_picture},
    db::sql,
    error::{Error, Result},
    secret,
    store::{Actor, Attachment, Image},
};

const TICKET_SECONDS: i64 = 10 * 60;

#[derive(Deserialize)]
pub struct UploadQuery {
    name: String,
}

fn content(body: Body) -> impl futures_util::Stream<Item = Result<bytes::Bytes>> + Send {
    body.into_data_stream().map_err(|error| Error::BadRequest(format!("The upload stopped: {error}")))
}

fn mime(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::CONTENT_TYPE)?.to_str().ok()
}

pub async fn upload(
    State(app): State<App>,
    Path(card): Path<i64>,
    Query(query): Query<UploadQuery>,
    key: RequestKey,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Attachment>> {
    Ok(Json(app.attach(OWNER, &key, card, &query.name, mime(&headers), content(body)).await?))
}

pub async fn download(
    State(app): State<App>,
    Path((id, _name)): Path<(i64, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    let attachment = app.store().attachment(id).await?;
    send(&app, attachment.into(), &headers).await
}

/// Types that a browser can show without a risk. SVG and HTML can contain scripts, so they are downloads.
fn is_safe_inline(mime: &str) -> bool {
    is_picture(mime) || mime.starts_with("audio/") || mime.starts_with("video/")
}

/// What a download needs to know about a file.
struct Stored {
    name: String,
    mime: String,
    size: i64,
    blob_key: String,
}

impl From<Attachment> for Stored {
    fn from(Attachment { name, mime, size, blob_key, .. }: Attachment) -> Self {
        Self { name, mime, size, blob_key }
    }
}

pub async fn upload_image(State(app): State<App>, Query(query): Query<UploadQuery>, body: Body) -> Result<Json<Image>> {
    Ok(Json(app.add_image(&query.name, content(body)).await?))
}

pub async fn download_image(State(app): State<App>, Path(id): Path<i64>, headers: HeaderMap) -> Result<Response> {
    let Image { name, mime, size, blob_key, .. } = app.store().image(id).await?;
    send(&app, Stored { name, mime, size, blob_key }, &headers).await
}

async fn send(app: &App, file: Stored, headers: &HeaderMap) -> Result<Response> {
    let size = file.size as u64;
    let range = headers.get(header::RANGE).and_then(|range| parse_range(range.to_str().ok()?, size));
    if range.as_ref().is_some_and(|range| range.is_empty()) {
        let range = [(header::CONTENT_RANGE, format!("bytes */{size}"))];
        return Ok((StatusCode::RANGE_NOT_SATISFIABLE, range).into_response());
    }
    let std::ops::Range { start, end } = range.clone().unwrap_or(0..size);

    let kind = if is_safe_inline(&file.mime) { "inline" } else { "attachment" };
    let name = utf8_percent_encode(&file.name, NON_ALPHANUMERIC);
    let mut response = app.blobs.get(&file.blob_key, range.clone()).await?.into_response();
    let headers = response.headers_mut();
    let mime =
        HeaderValue::from_str(&file.mime).unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    headers.insert(header::CONTENT_TYPE, mime);
    headers.insert(header::CONTENT_LENGTH, (end - start).into());
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("{kind}; filename*=UTF-8''{name}")).expect("the name is percent-encoded"),
    );
    if range.is_some() {
        let range = format!("bytes {start}-{}/{size}", end - 1);
        headers.insert(header::CONTENT_RANGE, HeaderValue::from_str(&range).expect("only digits"));
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    Ok(response)
}

/// Reads one range, which is empty if the file ends before it. Several ranges are ignored, and then the client gets
/// the whole file.
fn parse_range(value: &str, size: u64) -> Option<std::ops::Range<u64>> {
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    match (start.trim(), end.trim()) {
        ("", suffix) => Some(size.saturating_sub(suffix.parse().ok()?)..size),
        (start, "") => Some(start.parse().ok()?..size),
        (start, end) => {
            let (start, end): (u64, u64) = (start.parse().ok()?, end.parse().ok()?);
            (start <= end).then(|| start..end.saturating_add(1).min(size))
        }
    }
}

/// A link that uploads one file to a card. It works one time and without a session.
pub async fn upload_link(app: &App, actor: &Actor, card: i64, name: Option<String>) -> Result<String> {
    app.store().located_card(card).await?;
    link(app, actor, Some(card), None, name).await
}

/// A link that downloads an attachment without a session.
pub async fn download_link(app: &App, actor: &Actor, attachment: i64) -> Result<String> {
    link(app, actor, None, Some(attachment), None).await
}

async fn link(
    app: &App,
    actor: &Actor,
    card: Option<i64>,
    attachment: Option<i64>,
    name: Option<String>,
) -> Result<String> {
    let token = secret::random();
    let insert = "INSERT INTO ticket (hash, card_id, attachment_id, name, actor, grant_id, expires_at)
        VALUES (?, ?, ?, ?, ?, ?, unixepoch() + ?)";
    let Actor { name: actor, grant } = actor;
    let insert = sql!(insert, secret::hash(&token), card, attachment, name, &**actor, grant, TICKET_SECONDS);
    app.db.run(insert).await?;
    Ok(format!("{}/t/{token}", app.config.origin()))
}

pub async fn ticket_download(
    State(app): State<App>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    let query = "SELECT a.* FROM ticket JOIN attachment a ON a.id = attachment_id
        WHERE hash = ? AND expires_at > unixepoch()";
    let attachment: Attachment = app.db.one(sql!(query, secret::hash(&token))).await?;
    send(&app, attachment.into(), &headers).await
}

#[derive(Deserialize)]
pub struct TicketQuery {
    name: Option<String>,
}

pub async fn ticket_upload(
    State(app): State<App>,
    Path(token): Path<String>,
    Query(query): Query<TicketQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Attachment>> {
    #[derive(Deserialize)]
    struct Ticket {
        card_id: i64,
        name: Option<String>,
        actor: String,
        grant_id: Option<i64>,
    }
    let delete = "DELETE FROM ticket WHERE hash = ? AND card_id IS NOT NULL AND expires_at > unixepoch()
        RETURNING card_id, name, actor, grant_id";
    let ticket: Ticket = app.db.one(sql!(delete, secret::hash(&token))).await?;
    let name = ticket.name.or(query.name).unwrap_or_else(|| "file".into());
    let actor = Actor { name: ticket.actor.into(), grant: ticket.grant_id };
    Ok(Json(app.attach(actor, &RequestKey::default(), ticket.card_id, &name, mime(&headers), content(body)).await?))
}

/// The whole content of a small file.
pub async fn read(app: &App, attachment: &Attachment) -> Result<bytes::Bytes> {
    let body = app.blobs.get(&attachment.blob_key, None).await?;
    Ok(axum::body::to_bytes(body, usize::MAX).await?)
}
