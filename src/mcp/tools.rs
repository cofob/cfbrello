use std::time::Duration;

use base64::{Engine, prelude::BASE64_STANDARD};
use futures_util::{FutureExt, future::BoxFuture, stream};
use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::resources;
use crate::{
    app::App,
    error::{Result, bad},
    fetch, files,
    store::*,
};

/// Larger files do not go through the context of a model.
pub const MAX_INLINE: i64 = 1024 * 1024;
/// Models can see images up to about this size.
const MAX_IMAGE: i64 = 4 * 1024 * 1024;

/// Who calls a tool.
pub struct Call {
    pub app: App,
    pub actor: String,
}

pub struct Tool {
    pub name: &'static str,
    pub read_only: bool,
    title: &'static str,
    description: &'static str,
    hints: &'static [&'static str],
    input: fn() -> Value,
    output: fn() -> Option<Value>,
    run: fn(Call, Value) -> BoxFuture<'static, Result<Value>>,
}

impl Tool {
    /// The entry in `tools/list`.
    pub fn describe(&self) -> Value {
        let hint = |name| self.hints.contains(&name);
        let mut tool = json!({
            "name": self.name,
            "title": self.title,
            "description": self.description.trim(),
            "inputSchema": (self.input)(),
            "annotations": {
                "title": self.title,
                "readOnlyHint": self.read_only,
                "destructiveHint": hint("destructive"),
                "idempotentHint": self.read_only || hint("idempotent"),
                "openWorldHint": hint("open_world"),
            },
        });
        if let Some(output) = (self.output)() {
            tool["outputSchema"] = output;
        }
        tool
    }

    /// Runs the tool and returns the result of `tools/call`.
    pub async fn call(&self, call: Call, arguments: Value) -> Result<Value> {
        (self.run)(call, arguments).await
    }
}

fn schema<T: JsonSchema>(settings: SchemaSettings) -> Value {
    let mut schema = settings.into_generator().into_root_schema_for::<T>().to_value();
    if let Some(schema) = schema.as_object_mut() {
        schema.remove("title");
        schema.remove("description");
        // A type without fields has no list of them.
        schema.entry("properties").or_insert_with(|| json!({}));
    }
    schema
}

/// The result of a tool: a value with a schema, or a list of content blocks.
trait Output {
    fn schema() -> Option<Value>;
    fn into_result(self) -> Result<Value>;
}

impl<T: Serialize + JsonSchema> Output for T {
    fn schema() -> Option<Value> {
        Some(schema::<T>(SchemaSettings::draft2020_12().for_serialize()))
    }

    fn into_result(self) -> Result<Value> {
        let value = serde_json::to_value(self)?;
        Ok(json!({ "content": [text_block(&value.to_string())], "structuredContent": value, "isError": false }))
    }
}

struct Content(Vec<Value>);

impl Output for Content {
    fn schema() -> Option<Value> {
        None
    }

    fn into_result(self) -> Result<Value> {
        Ok(json!({ "content": self.0, "isError": false }))
    }
}

pub fn text_block(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

macro_rules! object {
    ($(#[$meta:meta])* $name:ident { $($(#[$field_meta:meta])* $field:ident: $type:ty),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Deserialize, JsonSchema)]
        struct $name { $($(#[$field_meta])* $field: $type),* }
    };
}

object!(Nothing {});
object!(BoardId { board_id: i64 });
object!(CardId { card_id: i64 });
object!(AttachmentId { attachment_id: i64 });
object!(Search {
    /// Words from the title, the description, or the comments. Each word can be the start of a longer word.
    query: String,
});
object!(DueRange {
    /// First day, `YYYY-MM-DD`. Leave it out to include all overdue cards.
    from: Option<String>,
    /// Last day, `YYYY-MM-DD`.
    to: Option<String>,
    #[serde(default)]
    include_done: bool,
});
object!(NewBoard {
    name: String,
    color: Option<Color>,
    /// Names of the first lists, from left to right.
    #[serde(default)]
    lists: Vec<String>,
});
object!(BoardChange {
    board_id: i64,
    #[serde(flatten)]
    patch: BoardPatch,
});
object!(NewList {
    board_id: i64,
    name: String,
    color: Option<Color>,
});
object!(ListChange {
    list_id: i64,
    #[serde(flatten)]
    patch: ListPatch,
    /// Moves the list before this list of the same board. 0 moves it to the end.
    before_list_id: Option<i64>,
});
object!(CardChange {
    card_id: i64,
    #[serde(flatten)]
    patch: CardPatch,
});
object!(CardMove {
    card_id: i64,
    /// The new list. It can be on another board. The Inbox is list 1.
    list_id: i64,
    /// Puts the card before this card. Leave it out to put the card at the end of the list.
    before_card_id: Option<i64>,
});
object!(ChecklistChange {
    card_id: i64,
    /// Leave it out to add a new checklist.
    checklist_id: Option<i64>,
    name: String,
    /// All items in order. Existing items that are not here are removed.
    items: Vec<ChecklistItem>,
});
object!(ItemChange { item_id: i64, done: bool });
object!(LabelChange {
    /// Leave it out to create a new label.
    label_id: Option<i64>,
    name: String,
    color: Color,
});
object!(NewComment {
    card_id: i64,
    /// Markdown.
    body: String,
});
object!(NewFile {
    card_id: i64,
    /// File name with its extension.
    name: String,
    /// Content as base64, up to 1 MB. Give this or `url`.
    data: Option<String>,
    /// Public https:// address of the file. The server downloads it. Give this or `data`.
    url: Option<String>,
});
object!(NewUpload {
    card_id: i64,
    /// File name with its extension.
    name: String,
});

#[derive(Serialize, JsonSchema)]
struct Boards {
    boards: Vec<Board>,
    /// The Inbox is list 1 and is on no board.
    inbox: ListWithCards,
}

#[derive(Serialize, JsonSchema)]
struct Cards {
    cards: Vec<LocatedCard>,
}

#[derive(Serialize, JsonSchema)]
struct Hits {
    cards: Vec<SearchHit>,
}

#[derive(Serialize, JsonSchema)]
struct Labels {
    labels: Vec<Label>,
}

#[derive(Serialize, JsonSchema)]
struct Upload {
    /// Send the file to this address with an HTTP PUT request. It works one time, for 10 minutes.
    url: String,
    /// The same as a shell command.
    command: String,
}

/// Makes the list of tools. The comment of a tool is its description for the model.
macro_rules! tools {
    ($(
        $(#[doc = $doc:literal])+
        $access:ident $name:ident($title:literal $(, $hint:ident)*) =
            |$call:ident, $input:ident: $type:ty| -> $output:ty $body:block
    )*) => {
        pub static TOOLS: &[Tool] = &[$(Tool {
            name: stringify!($name),
            read_only: matches!(stringify!($access).as_bytes(), b"read"),
            title: $title,
            description: concat!($($doc),+),
            hints: &[$(stringify!($hint)),*],
            input: || schema::<$type>(SchemaSettings::draft2020_12()),
            output: <$output as Output>::schema,
            run: |$call, arguments| {
                async move {
                    let $input: $type = match serde_json::from_value(arguments) {
                        Ok(input) => input,
                        Err(error) => return bad(format!("The arguments are not valid: {error}")),
                    };
                    let output: Result<$output> = async { $body }.await;
                    output?.into_result()
                }
                .boxed()
            },
        }),*];
    };
}

tools! {
    /// Lists all boards, and the Inbox with its cards.
    read list_boards("List boards") = |call, _input: Nothing| -> Boards {
        let store = call.app.store();
        Ok(Boards { boards: store.boards(false).await?, inbox: store.inbox().await? })
    }

    /// Gets a board with all its lists and cards.
    read get_board("Get board") = |call, input: BoardId| -> BoardWithLists {
        call.app.store().board_with_lists(input.board_id).await
    }

    /// Gets a card with its description, checklists, attachments, comments, and history.
    read get_card("Get card") = |call, input: CardId| -> CardDetails {
        call.app.store().card(input.card_id).await
    }

    /// Finds cards by words in their titles, descriptions, and comments. Archived cards are not included.
    read search_cards("Search cards") = |call, input: Search| -> Hits {
        Ok(Hits { cards: call.app.store().search(&input.query).await? })
    }

    /// Lists cards by due date, the earliest first.
    read list_due_cards("List due cards") = |call, input: DueRange| -> Cards {
        let store = call.app.store();
        Ok(Cards { cards: store.due_cards(input.from.as_deref(), input.to.as_deref(), input.include_done).await? })
    }

    /// Lists the labels. All boards share them.
    read list_labels("List labels") = |call, _input: Nothing| -> Labels {
        Ok(Labels { labels: call.app.store().labels().await? })
    }

    /// Gets the content of an attachment. Images and text come directly. All files also come as a link that works
    /// for 10 minutes without a sign-in.
    read get_attachment("Get attachment") = |call, input: AttachmentId| -> Content {
        attachment(&call, input.attachment_id).await
    }

    /// Creates a board.
    write create_board("Create board") = |call, new: NewBoard| -> Board {
        let color = new.color.unwrap_or(Color::Blue);
        let id = call.app.mutate(&call.actor, async |store| store.create_board(&new.name, color, &new.lists).await).await?;
        call.app.store().board(id).await
    }

    /// Renames, stars, archives, or restores a board, or changes its color and background.
    write update_board("Update board", idempotent) = |call, change: BoardChange| -> Board {
        let id = change.board_id;
        call.app.mutate(&call.actor, async |store| store.update_board(id, &change.patch).await).await?;
        call.app.store().board(id).await
    }

    /// Adds a list at the right end of a board.
    write create_list("Create list") = |call, new: NewList| -> List {
        let color = new.color.unwrap_or(Color::Gray);
        let id = call.app.mutate(&call.actor, async |store| store.create_list(new.board_id, &new.name, color).await).await?;
        call.app.store().list(id).await
    }

    /// Renames, recolors, moves, archives, or restores a list.
    write update_list("Update list", idempotent) = |call, change: ListChange| -> List {
        let id = change.list_id;
        call.app
            .mutate(&call.actor, async |store| {
                store.update_list(id, &change.patch).await?;
                match change.before_list_id {
                    Some(before) => store.move_list(id, Some(before)).await,
                    None => Ok(()),
                }
            })
            .await?;
        call.app.store().list(id).await
    }

    /// Creates a card.
    write create_card("Create card") = |call, new: NewCard| -> LocatedCard {
        let id = call.app.mutate(&call.actor, async |store| store.create_card(&new).await).await?;
        call.app.store().located_card(id).await
    }

    /// Changes the title, description, due date, labels, cover, or state of a card. It also archives and restores it.
    write update_card("Update card", destructive, idempotent) = |call, change: CardChange| -> LocatedCard {
        let id = change.card_id;
        call.app.mutate(&call.actor, async |store| store.update_card(id, &change.patch).await).await?;
        call.app.store().located_card(id).await
    }

    /// Moves a card in its list, to another list, or to another board.
    write move_card("Move card", idempotent) = |call, to: CardMove| -> LocatedCard {
        let id = to.card_id;
        call.app.mutate(&call.actor, async |store| store.move_card(id, to.list_id, to.before_card_id).await).await?;
        call.app.store().located_card(id).await
    }

    /// Adds a checklist to a card, or replaces the items of an existing one.
    write set_checklist("Set checklist", destructive) = |call, new: ChecklistChange| -> Checklist {
        let card = new.card_id;
        let id = call.app
            .mutate(&call.actor, async |store| store.save_checklist(card, new.checklist_id, &new.name, &new.items).await)
            .await?;
        call.app.store().checklist(card, id).await
    }

    /// Checks or unchecks one item of a checklist, and returns its card.
    write check_item("Check item", idempotent) = |call, item: ItemChange| -> LocatedCard {
        let card = call.app.mutate(&call.actor, async |store| store.check_item(item.item_id, item.done).await).await?;
        call.app.store().located_card(card).await
    }

    /// Creates a label, or changes the name and color of an existing one on all cards.
    write save_label("Save label") = |call, new: LabelChange| -> Label {
        call.app.mutate(&call.actor, async |store| store.save_label(new.label_id, &new.name, new.color).await).await
    }

    /// Adds a comment to a card.
    write add_comment("Add comment") = |call, new: NewComment| -> Comment {
        let id = call.app.mutate(&call.actor, async |store| store.add_comment(new.card_id, &new.body).await).await?;
        call.app.store().comment(id).await
    }

    /// Adds a small file, or a file from a public address, to a card. For a file on a computer, use create_upload_url.
    write add_attachment("Add attachment", open_world) = |call, new: NewFile| -> Attachment {
        attach(&call, new).await
    }

    /// Makes an address for the upload of one file of any size to a card, for example with curl.
    write create_upload_url("Create upload URL") = |call, new: NewUpload| -> Upload {
        let url = files::upload_link(&call.app, &call.actor, new.card_id, Some(new.name)).await?;
        Ok(Upload { command: format!("curl -fsS -T FILE '{url}'"), url })
    }
}

async fn attach(Call { app, actor }: &Call, new: NewFile) -> Result<Attachment> {
    match (new.data, new.url) {
        (Some(data), None) => {
            if data.len() as i64 > MAX_INLINE / 3 * 4 + 4 {
                return bad("The file is larger than 1 MB. Use create_upload_url.");
            }
            let Ok(bytes) = BASE64_STANDARD.decode(data.trim()) else { return bad("The data is not base64") };
            let content = stream::iter([Ok(bytes.into())]);
            app.attach(actor, new.card_id, &new.name, None, content).await
        }
        (None, Some(url)) => {
            let Ok(url) = url.parse() else { return bad("The URL is not valid") };
            let file = fetch::download(&app.http, &url, Duration::from_secs(120)).await?;
            app.attach(actor, new.card_id, &new.name, file.mime.as_deref(), file.content).await
        }
        _ => bad("Give data or url"),
    }
}

async fn attachment(Call { app, .. }: &Call, id: i64) -> Result<Content> {
    let attachment = app.store().attachment(id).await?;
    let Attachment { name, mime, size, .. } = &attachment;
    let url = files::download_link(app, "mcp", id).await?;
    let mut content =
        vec![json!({ "type": "resource_link", "uri": url, "name": name, "mimeType": mime, "size": size })];
    if matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp") && *size <= MAX_IMAGE {
        let bytes = files::read(app, &attachment).await?;
        content.push(json!({ "type": "image", "data": BASE64_STANDARD.encode(bytes), "mimeType": mime }));
    } else if *size <= MAX_INLINE {
        let bytes = files::read(app, &attachment).await?;
        content.extend(resources::text(&attachment, &bytes).map(text_block));
    }
    Ok(Content(content))
}
