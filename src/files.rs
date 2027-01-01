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
    app::{App, RequestKey, is_picture},
    db::sql,
    error::{Error, Result},
    secret,
    store::{Actor, Attachment, FilePlace, Image, Viewer},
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
    actor: Actor,
    Path(card): Path<i64>,
    Query(query): Query<UploadQuery>,
    key: RequestKey,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Attachment>> {
    let place = FilePlace::Card(card);
    Ok(Json(app.attach(&actor, &key, place, &query.name, mime(&headers), content(body)).await?))
}

pub async fn upload_to_comment(
    State(app): State<App>,
    actor: Actor,
    Path(comment): Path<i64>,
    Query(query): Query<UploadQuery>,
    key: RequestKey,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Attachment>> {
    let place = FilePlace::Comment(comment);
    Ok(Json(app.attach(&actor, &key, place, &query.name, mime(&headers), content(body)).await?))
}

pub async fn download(
    State(app): State<App>,
    actor: Actor,
    Path((id, _name)): Path<(i64, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    let attachment = app.store(&actor).attachment(id).await?;
    send(&app, attachment.into(), &headers).await
}

/// Types that a browser can show without a risk. SVG and HTML can contain scripts, so they are downloads.
fn is_safe_inline(mime: &str) -> bool {
    is_picture(mime) || mime.starts_with("audio/") || mime.starts_with("video/")
}

/// What a download needs to know about a file.
pub struct Stored {
    name: String,
    mime: String,
    size: i64,
    blob_key: String,
}

impl From<Image> for Stored {
    fn from(Image { name, mime, size, blob_key, .. }: Image) -> Self {
        Self { name, mime, size, blob_key }
    }
}

impl From<Attachment> for Stored {
    fn from(Attachment { name, mime, size, blob_key, .. }: Attachment) -> Self {
        Self { name, mime, size, blob_key }
    }
}

pub async fn upload_image(
    State(app): State<App>,
    actor: Actor,
    Query(query): Query<UploadQuery>,
    body: Body,
) -> Result<Json<Image>> {
    Ok(Json(app.add_image(&actor, &query.name, content(body)).await?))
}

pub async fn download_image(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response> {
    let image = app.store(&actor).image(id).await?;
    send(&app, image.into(), &headers).await
}

pub async fn send(app: &App, file: Stored, headers: &HeaderMap) -> Result<Response> {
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

/// A link that uploads one file to a card or to a comment. It works one time and without a session.
pub async fn upload_link(app: &App, actor: &Actor, place: FilePlace, name: Option<String>) -> Result<String> {
    let (card, comment) = app.store(actor).check_place(place).await?;
    link(app, actor, Some(card), comment, None, name).await
}

/// A link that downloads an attachment without a session.
pub async fn download_link(app: &App, actor: &Actor, attachment: i64) -> Result<String> {
    link(app, actor, None, None, Some(attachment), None).await
}

async fn link(
    app: &App,
    by: &Actor,
    card: Option<i64>,
    comment: Option<i64>,
    attachment: Option<i64>,
    name: Option<String>,
) -> Result<String> {
    let token = secret::random();
    let insert =
        "INSERT INTO ticket (hash, card_id, comment_id, attachment_id, name, actor, user_id, grant_id, expires_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, unixepoch() + ?)";
    let Actor { name: actor, grant, .. } = by;
    let insert =
        sql!(insert, secret::hash(&token), card, comment, attachment, name, &**actor, by.id(), grant, TICKET_SECONDS);
    app.db.run(insert).await?;
    Ok(format!("{}/t/{token}", app.config.origin()))
}

/// What a link is for. The person who made it must still have access.
#[derive(Deserialize)]
struct Ticket {
    card_id: Option<i64>,
    comment_id: Option<i64>,
    attachment_id: Option<i64>,
    name: Option<String>,
    actor: String,
    user_id: i64,
    grant_id: Option<i64>,
}

const TICKET: &str = "card_id, comment_id, attachment_id, name, actor, user_id, grant_id";
const VALID: &str = "expires_at > unixepoch() AND user_id IN (SELECT id FROM user WHERE disabled_at IS NULL)";

impl Ticket {
    fn actor(&self) -> Actor {
        Actor { name: self.actor.as_str().into(), viewer: Viewer::User(self.user_id), grant: self.grant_id }
    }
}

pub async fn ticket_download(
    State(app): State<App>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    let query = format!("SELECT {TICKET} FROM ticket WHERE hash = ? AND {VALID}");
    let ticket: Ticket = app.db.one(sql!(query, secret::hash(&token))).await?;
    let id = ticket.attachment_id.ok_or(Error::NotFound)?;
    let attachment = app.store(&ticket.actor()).attachment(id).await?;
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
    let delete = format!("DELETE FROM ticket WHERE hash = ? AND card_id IS NOT NULL AND {VALID} RETURNING {TICKET}");
    let ticket: Ticket = app.db.one(sql!(delete, secret::hash(&token))).await?;
    let card = ticket.card_id.ok_or(Error::NotFound)?;
    let place = ticket.comment_id.map_or(FilePlace::Card(card), FilePlace::Comment);
    let actor = ticket.actor();
    let name = ticket.name.or(query.name).unwrap_or_else(|| "file".into());
    Ok(Json(app.attach(actor, &RequestKey::default(), place, &name, mime(&headers), content(body)).await?))
}

/// The whole content of a small file.
pub async fn read(app: &App, attachment: &Attachment) -> Result<bytes::Bytes> {
    let body = app.blobs.get(&attachment.blob_key, None).await?;
    Ok(axum::body::to_bytes(body, usize::MAX).await?)
}
