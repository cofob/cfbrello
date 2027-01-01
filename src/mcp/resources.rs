use base64::{Engine, prelude::BASE64_STANDARD};
use serde::Serialize;
use serde_json::{Value, json};

use super::tools::MAX_INLINE;
use crate::{
    app::App,
    error::{Error, Result},
    events::Seen,
    files,
    store::{Actor, Attachment},
};

const INBOX: &str = "cfbrello://inbox";
const JSON: &str = "application/json";

pub fn templates() -> Value {
    let template = |kind: &str, title: &str, description: &str, mime: Option<&str>| {
        let uri = format!("cfbrello://{kind}/{{id}}");
        let mut template = json!({ "uriTemplate": uri, "name": kind, "title": title, "description": description });
        if let Some(mime) = mime {
            template["mimeType"] = mime.into();
        }
        template
    };
    let card = "A card with its description, checklists, comments, and history";
    json!([
        template("boards", "Board", "A board with its lists and cards", Some(JSON)),
        template("cards", "Card", card, Some(JSON)),
        template("attachments", "Attachment", "The content of an attachment", None),
    ])
}

pub async fn list(app: &App, actor: &Actor) -> Result<Value> {
    let inbox = json!({ "uri": INBOX, "name": "Inbox", "description": "Cards that are on no board", "mimeType": JSON });
    let boards =
        app.store(actor).boards(false).await?.into_iter().map(
            |board| json!({ "uri": format!("cfbrello://boards/{}", board.id), "name": board.name, "mimeType": JSON }),
        );
    Ok(std::iter::once(inbox).chain(boards).collect())
}

/// The contents for `resources/read`.
pub async fn read(app: &App, actor: &Actor, uri: &str) -> Result<Value> {
    let store = app.store(actor);
    if uri == INBOX {
        return document(uri, &store.inbox().await?);
    }
    let (kind, id) = uri.strip_prefix("cfbrello://").and_then(|path| path.split_once('/')).ok_or(Error::NotFound)?;
    let id: i64 = id.parse().map_err(|_| Error::NotFound)?;
    match kind {
        "boards" => document(uri, &store.board_with_lists(id).await?),
        "cards" => document(uri, &store.card(id).await?),
        "attachments" => {
            let attachment = store.attachment(id).await?;
            if attachment.size > MAX_INLINE {
                return Err(Error::TooLarge);
            }
            let bytes = files::read(app, &attachment).await?;
            let (field, content) = match text(&attachment, &bytes) {
                Some(text) => ("text", text.to_owned()),
                None => ("blob", BASE64_STANDARD.encode(&bytes)),
            };
            Ok(json!({ "uri": uri, "mimeType": attachment.mime, field: content }))
        }
        _ => Err(Error::NotFound),
    }
}

/// The content of a text file, if a model can read it.
pub fn text<'a>(attachment: &Attachment, bytes: &'a [u8]) -> Option<&'a str> {
    let mime = &attachment.mime;
    let is_text = mime.starts_with("text/")
        || ["json", "xml", "yaml", "toml", "javascript", "sql", "x-sh"].iter().any(|kind| mime.contains(kind))
        || mime == "application/octet-stream";
    std::str::from_utf8(bytes).ok().filter(|text| is_text && !text.contains('\0'))
}

fn document(uri: &str, value: &impl Serialize) -> Result<Value> {
    Ok(json!({ "uri": uri, "mimeType": JSON, "text": serde_json::to_string(value)? }))
}

/// The URIs of the resources that a change makes different.
pub fn changed(change: &Seen) -> Vec<String> {
    let boards = change.boards.iter().map(|&id| match id {
        0 => INBOX.to_owned(),
        id => format!("cfbrello://boards/{id}"),
    });
    boards.chain(change.cards.iter().map(|id| format!("cfbrello://cards/{id}"))).collect()
}
