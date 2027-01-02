use std::{collections::HashSet, time::Duration};

use base64::{Engine, prelude::BASE64_STANDARD};
use futures_util::{FutureExt, future::BoxFuture, stream};
use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::resources;
use crate::{
    app::{App, RequestKey},
    error::{Error, Result, bad},
    fetch, files, notify,
    store::*,
};

/// Larger files do not go through the context of a model.
pub const MAX_INLINE: i64 = 1024 * 1024;
/// Models can see images up to about this size.
const MAX_IMAGE: i64 = 4 * 1024 * 1024;

/// Who calls a tool.
pub struct Call {
    pub app: App,
    pub actor: Actor,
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
                "idempotentHint": (self.read_only && !hint("continues")) || hint("idempotent"),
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
object!(ChangesFilter {
    /// Only changes from this time on, with a time zone, for example `2027-01-31T09:00:00Z`.
    since: Option<String>,
    board_id: Option<i64>,
    /// 100 if you leave it out, and 500 at most.
    limit: Option<i64>,
});
object!(UpdatesFilter {
    /// Starts from this time and not from the last call. With a time zone, for example `2027-01-31T09:00:00Z`.
    since: Option<String>,
    /// 100 if you leave it out, and 500 at most.
    limit: Option<i64>,
});
object!(DueRange {
    /// First day, `YYYY-MM-DD`. Leave it out to include all overdue cards.
    from: Option<String>,
    /// Last day, `YYYY-MM-DD`.
    to: Option<String>,
    #[serde(default)]
    include_done: bool,
    /// Without cards of teams that only other people work on.
    #[serde(default)]
    only_own: bool,
});
object!(NewBoard {
    name: String,
    color: Option<Color>,
    /// Names of the first lists, from left to right.
    #[serde(default)]
    lists: Vec<String>,
    /// Team that gets the board. Leave it out for a board that only you see.
    team_id: Option<i64>,
});
object!(BoardChange {
    board_id: i64,
    #[serde(flatten)]
    patch: BoardPatch,
    /// Moves the board before this one. 0 moves it to the end. Boards with a star always come first.
    before_board_id: Option<i64>,
});
object!(BoardCopy {
    board_id: i64,
    /// Name of the new board.
    name: String,
    /// Also copies the cards, without their comments and attachments.
    #[serde(default)]
    with_cards: bool,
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
object!(NewCards {
    /// Up to 50 cards.
    cards: Vec<NewCard>,
});
object!(CardChanges {
    /// Up to 50 changes, each with the ID of its card.
    cards: Vec<CardChange>,
});
object!(CardsMove {
    /// Up to 50 cards, in the order that they get.
    card_ids: Vec<i64>,
    /// The new list. It can be on another board. The Inbox is list 1.
    list_id: i64,
    /// Puts the cards before this card. Leave it out to put them at the end of the list.
    before_card_id: Option<i64>,
});
object!(CardCopy {
    card_id: i64,
    /// List of the copy. Leave it out for the same list.
    list_id: Option<i64>,
    /// Title of the copy. Leave it out for the same title.
    title: Option<String>,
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
    /// Team whose boards use the new label. Leave it out for a label of your own boards and the Inbox.
    team_id: Option<i64>,
});
object!(NotificationsFilter {
    /// Also those that the person read already.
    #[serde(default)]
    include_read: bool,
    /// Only older ones than this ID, for the next page.
    before_id: Option<i64>,
});
object!(CardWatch { card_id: i64, watch: bool });
object!(NewComment {
    card_id: i64,
    /// Markdown.
    body: String,
    /// You will add files to the comment next, so its text can be empty.
    #[serde(default)]
    with_files: bool,
});
object!(CommentChange {
    comment_id: i64,
    /// Markdown.
    body: String,
});
object!(NewFile {
    /// Give this or `comment_id`.
    card_id: Option<i64>,
    /// Puts the file into a comment that you wrote.
    comment_id: Option<i64>,
    /// File name with its extension.
    name: String,
    /// Content as base64, up to 1 MB. Give this or `url`.
    data: Option<String>,
    /// Public https:// address of the file. The server downloads it. Give this or `data`.
    url: Option<String>,
});
object!(NewUpload {
    /// Give this or `comment_id`.
    card_id: Option<i64>,
    /// Puts the file into a comment that you wrote.
    comment_id: Option<i64>,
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
struct Archive {
    boards: Vec<Board>,
    lists: Vec<List>,
    /// The newest 500 cards.
    cards: Vec<LocatedCard>,
}

#[derive(Serialize, JsonSchema)]
struct Changes {
    changes: Vec<Event>,
}

#[derive(Serialize, JsonSchema)]
struct Hits {
    cards: Vec<SearchHit>,
}

#[derive(Serialize, JsonSchema)]
struct Teams {
    /// You.
    me: Person,
    teams: Vec<Team>,
    /// Everybody whom you meet in teams and on boards, also guests.
    people: Vec<Person>,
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
    /// Lists the boards of the person and of their teams with the own role, and the Inbox with its cards.
    read list_boards("List boards") = |call, _input: Nothing| -> Boards {
        let store = call.app.store(&call.actor);
        Ok(Boards { boards: store.boards(false).await?, inbox: store.inbox().await? })
    }

    /// Gets a board with all its lists and cards.
    read get_board("Get board") = |call, input: BoardId| -> BoardWithLists {
        call.app.store(&call.actor).board_with_lists(input.board_id).await
    }

    /// Gets a card with its description, checklists, attachments, comments, and history.
    read get_card("Get card") = |call, input: CardId| -> CardDetails {
        call.app.store(&call.actor).card(input.card_id).await
    }

    /// Finds cards by their words, board, list, label, due date, or state. All fields are optional.
    read search_cards("Search cards") = |call, filter: CardFilter| -> Hits {
        let query = filter.query.filter(|query| !query.trim().is_empty());
        Ok(Hits { cards: call.app.store(&call.actor).find_cards(&CardFilter { query, ..filter }).await? })
    }

    /// Lists what is in the archive. The update tools restore things with archived = false.
    read list_archive("List archive") = |call, _input: Nothing| -> Archive {
        let store = call.app.store(&call.actor);
        Ok(Archive {
            boards: store.boards(true).await?,
            lists: store.archived_lists().await?,
            cards: store.archived_cards().await?,
        })
    }

    /// Lists what people and MCP clients changed on the boards and cards, the newest first.
    read list_changes("List changes") = |call, input: ChangesFilter| -> Changes {
        let changes = call.app.store(&call.actor).events(input.since.as_deref(), input.board_id, input.limit).await?;
        Ok(Changes { changes })
    }

    /// Reads what is new since the last call of this tool, the oldest first: what people, other MCP clients, Google, and
    /// automations changed, with new comments, but not your own changes. Each connection has its own position. The first
    /// call returns the last 7 days. With `since`, it starts from that time, and later calls continue from there. If
    /// `more` is true, call it again for the rest.
    read read_updates("Read updates", continues) = |call, input: UpdatesFilter| -> Updates {
        let Some(grant) = call.actor.grant else { return Err(Error::NotFound) };
        call.app.store(&call.actor).read_updates(grant, input.since.as_deref(), input.limit).await
    }

    /// Lists cards by due date, the earliest first.
    read list_due_cards("List due cards") = |call, input: DueRange| -> Cards {
        let store = call.app.store(&call.actor);
        Ok(Cards { cards: store.due_cards(input.from.as_deref(), input.to.as_deref(), input.include_done, input.only_own).await? })
    }

    /// Lists the teams of the person with their members, and the IDs and handles of people. `@handle` in a description or
    /// a comment tells a person about it.
    read list_teams("List teams and people") = |call, _input: Nothing| -> Teams {
        let store = call.app.store(&call.actor);
        let User { id, name, handle, .. } = store.user().await?;
        Ok(Teams { me: Person { id, name, handle }, teams: store.teams().await?, people: store.people().await? })
    }

    /// Lists the notifications of the person, the newest first: new tasks, mentions, and comments of other people.
    read list_notifications("List notifications") = |call, input: NotificationsFilter| -> Notifications {
        call.app.store(&call.actor).notifications(input.before_id, !input.include_read, 50).await
    }

    /// Lists the labels. Labels without a team are for the Inbox and the own boards, the others for boards of their team.
    read list_labels("List labels") = |call, _input: Nothing| -> Labels {
        Ok(Labels { labels: call.app.store(&call.actor).labels().await? })
    }

    /// Gets the content of an attachment. Images and text come directly. All files also come as a link that works
    /// for 10 minutes without a sign-in.
    read get_attachment("Get attachment") = |call, input: AttachmentId| -> Content {
        attachment(&call, input.attachment_id).await
    }

    /// Creates a board.
    write create_board("Create board") = |call, new: NewBoard| -> Board {
        let color = new.color.unwrap_or(Color::Blue);
        let id = call.app.mutate(&call.actor, async |store| store.create_board(&new.name, color, &new.lists, new.team_id).await).await?;
        call.app.store(&call.actor).board(id).await
    }

    /// Copies a board with its lists and their automations, for example to use it as a template.
    write copy_board("Copy board") = |call, copy: BoardCopy| -> Board {
        let run = async |store: Store| store.copy_board(copy.board_id, &copy.name, copy.with_cards).await;
        let id = call.app.mutate(&call.actor, run).await?;
        call.app.store(&call.actor).board(id).await
    }

    /// Renames, stars, moves, archives, or restores a board, or changes its color and background.
    write update_board("Update board", idempotent) = |call, change: BoardChange| -> Board {
        let id = change.board_id;
        call.app
            .mutate(&call.actor, async |store| {
                store.update_board(id, &change.patch).await?;
                match change.before_board_id {
                    Some(before) => store.move_board(id, Some(before)).await,
                    None => Ok(()),
                }
            })
            .await?;
        call.app.store(&call.actor).board(id).await
    }

    /// Adds a list at the right end of a board.
    write create_list("Create list") = |call, new: NewList| -> List {
        let color = new.color.unwrap_or(Color::Gray);
        let id = call.app.mutate(&call.actor, async |store| store.create_list(new.board_id, &new.name, color).await).await?;
        call.app.store(&call.actor).list(id).await
    }

    /// Renames, recolors, moves, archives, or restores a list, or sets its automations: what happens to cards that come
    /// into it, if it takes the done cards of the board, and when its cards go to the archive.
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
        call.app.store(&call.actor).list(id).await
    }

    /// Creates a card.
    write create_card("Create card") = |call, new: NewCard| -> LocatedCard {
        let id = call.app.mutate(&call.actor, async |store| store.create_card(&new).await).await?;
        call.app.store(&call.actor).located_card(id).await
    }

    /// Changes the title, description, due date, labels, cover, or state of a card. It also archives and restores it.
    write update_card("Update card", destructive, idempotent) = |call, change: CardChange| -> LocatedCard {
        let id = change.card_id;
        call.app.mutate(&call.actor, async |store| store.update_card(id, &change.patch).await).await?;
        call.app.store(&call.actor).located_card(id).await
    }

    /// Moves a card in its list, to another list, or to another board.
    write move_card("Move card", idempotent) = |call, to: CardMove| -> LocatedCard {
        let id = to.card_id;
        call.app.mutate(&call.actor, async |store| store.move_card(id, to.list_id, to.before_card_id).await).await?;
        call.app.store(&call.actor).located_card(id).await
    }

    /// Creates several cards. If one of them is wrong, none is created.
    write create_cards("Create cards") = |call, new: NewCards| -> Cards {
        check_count(new.cards.len())?;
        let ids = call
            .app
            .mutate(&call.actor, async |store| {
                let mut ids = Vec::new();
                for (index, card) in new.cards.iter().enumerate() {
                    let id = store.create_card(card).await;
                    ids.push(id.map_err(|error| about(format!("Card {} of the request", index + 1), error))?);
                }
                Ok(ids)
            })
            .await?;
        Ok(Cards { cards: call.app.store(&call.actor).located_cards(&ids).await? })
    }

    /// Changes several cards as update_card does. If one change is wrong, no card changes.
    write update_cards("Update cards", destructive, idempotent) = |call, changes: CardChanges| -> Cards {
        check_count(changes.cards.len())?;
        let ids: Vec<i64> = changes.cards.iter().map(|change| change.card_id).collect();
        if ids.iter().collect::<HashSet<_>>().len() < ids.len() {
            return bad("Give only one change for each card");
        }
        call.app
            .mutate(&call.actor, async |store| {
                for CardChange { card_id, patch } in &changes.cards {
                    let result = store.update_card(*card_id, patch).await;
                    result.map_err(|error| about(format!("Card {card_id}"), error))?;
                }
                Ok(())
            })
            .await?;
        Ok(Cards { cards: call.app.store(&call.actor).located_cards(&ids).await? })
    }

    /// Moves several cards to one place. They stay in the given order.
    write move_cards("Move cards", idempotent) = |call, to: CardsMove| -> Cards {
        check_count(to.card_ids.len())?;
        let mut known = HashSet::new();
        let ids: Vec<i64> = to.card_ids.into_iter().filter(|&id| known.insert(id)).collect();
        let run = async |store: Store| store.move_cards(&ids, to.list_id, to.before_card_id).await;
        call.app.mutate(&call.actor, run).await?;
        Ok(Cards { cards: call.app.store(&call.actor).located_cards(&ids).await? })
    }

    /// Copies a card with its description, due date, labels, and checklists, but not its comments and attachments.
    write copy_card("Copy card") = |call, copy: CardCopy| -> LocatedCard {
        let run = async |store: Store| store.copy_card(copy.card_id, copy.list_id, copy.title.as_deref()).await;
        let id = call.app.mutate(&call.actor, run).await?;
        call.app.store(&call.actor).located_card(id).await
    }

    /// Adds a checklist to a card, or replaces the items of an existing one.
    write set_checklist("Set checklist", destructive) = |call, new: ChecklistChange| -> Checklist {
        let card = new.card_id;
        let id = call.app
            .mutate(&call.actor, async |store| store.save_checklist(card, new.checklist_id, &new.name, &new.items).await)
            .await?;
        call.app.store(&call.actor).checklist(card, id).await
    }

    /// Checks or unchecks one item of a checklist, and returns its card.
    write check_item("Check item", idempotent) = |call, item: ItemChange| -> LocatedCard {
        let card = call.app.mutate(&call.actor, async |store| store.check_item(item.item_id, item.done).await).await?;
        call.app.store(&call.actor).located_card(card).await
    }

    /// Creates a label, or changes the name and color of an existing one on all cards.
    write save_label("Save label") = |call, new: LabelChange| -> Label {
        call.app.mutate(&call.actor, async |store| store.save_label(new.label_id, &new.name, new.color, new.team_id).await).await
    }

    /// Starts or stops the notifications about new comments on a card.
    write watch_card("Watch card", idempotent) = |call, input: CardWatch| -> CardDetails {
        call.app.mutate(&call.actor, async |store| store.watch(input.card_id, input.watch).await).await?;
        call.app.store(&call.actor).card(input.card_id).await
    }

    /// Marks notifications as read: some of them, all about one card, or all.
    write mark_notifications_read("Mark notifications as read", idempotent) = |call, which: Which| -> Notifications {
        notify::read(&call.app, &call.actor, &which).await?;
        call.app.store(&call.actor).notifications(None, true, 50).await
    }

    /// Adds a comment to a card. To put files into it, call add_attachment or create_upload_url with its ID.
    write add_comment("Add comment") = |call, new: NewComment| -> Comment {
        let id = call.app.mutate(&call.actor, async |store| store.add_comment(new.card_id, &new.body, new.with_files).await).await?;
        call.app.store(&call.actor).comment(id).await
    }

    /// Changes a comment that this client wrote.
    write update_comment("Update comment", destructive, idempotent) = |call, change: CommentChange| -> Comment {
        let id = change.comment_id;
        call.app.mutate(&call.actor, async |store| store.update_comment(id, &change.body).await).await?;
        call.app.store(&call.actor).comment(id).await
    }

    /// Adds a small file, or a file from a public address, to a card or to your comment. For a file on a computer, use create_upload_url.
    write add_attachment("Add attachment", open_world) = |call, new: NewFile| -> Attachment {
        attach(&call, new).await
    }

    /// Makes an address for the upload of one file of any size to a card or to your comment, for example with curl.
    write create_upload_url("Create upload URL") = |call, new: NewUpload| -> Upload {
        let url = files::upload_link(&call.app, &call.actor, place(new.card_id, new.comment_id)?, Some(new.name)).await?;
        Ok(Upload { command: format!("curl -fsS -T FILE '{url}'"), url })
    }
}

/// Each card needs some reads, and Cloudflare limits their number.
fn check_count(count: usize) -> Result<()> {
    if (1..=50).contains(&count) { Ok(()) } else { bad("Give 1 to 50 cards") }
}

/// Tells the model which part of a request is wrong.
fn about(part: String, error: Error) -> Error {
    match error {
        Error::NotFound => {
            Error::BadRequest(format!("{part}: it, its list, or something in the change does not exist"))
        }
        Error::BadRequest(message) => Error::BadRequest(format!("{part}: {message}")),
        error => error,
    }
}

fn place(card: Option<i64>, comment: Option<i64>) -> Result<FilePlace> {
    match (card, comment) {
        (Some(card), None) => Ok(FilePlace::Card(card)),
        (None, Some(comment)) => Ok(FilePlace::Comment(comment)),
        _ => bad("Give card_id or comment_id"),
    }
}

async fn attach(Call { app, actor }: &Call, new: NewFile) -> Result<Attachment> {
    let place = place(new.card_id, new.comment_id)?;
    match (new.data, new.url) {
        (Some(data), None) => {
            if data.len() as i64 > MAX_INLINE / 3 * 4 + 4 {
                return bad("The file is larger than 1 MB. Use create_upload_url.");
            }
            let Ok(bytes) = BASE64_STANDARD.decode(data.trim()) else { return bad("The data is not base64") };
            let content = stream::iter([Ok(bytes.into())]);
            app.attach(actor, &RequestKey::default(), place, &new.name, None, content).await
        }
        (None, Some(url)) => {
            let Ok(url) = url.parse() else { return bad("The URL is not valid") };
            let file = fetch::download(&app.http, &url, Duration::from_secs(120)).await?;
            app.attach(actor, &RequestKey::default(), place, &new.name, file.mime.as_deref(), file.content).await
        }
        _ => bad("Give data or url"),
    }
}

async fn attachment(Call { app, actor }: &Call, id: i64) -> Result<Content> {
    let attachment = app.store(actor).attachment(id).await?;
    let Attachment { name, mime, size, .. } = &attachment;
    // A link needs a row in the database.
    let mut content = if app.db.is_read_only() {
        vec![text_block("The server is read-only, so there is no download link now.")]
    } else {
        let url = files::download_link(app, actor, id).await?;
        vec![json!({ "type": "resource_link", "uri": url, "name": name, "mimeType": mime, "size": size })]
    };
    if matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp") && *size <= MAX_IMAGE {
        let bytes = files::read(app, &attachment).await?;
        content.push(json!({ "type": "image", "data": BASE64_STANDARD.encode(bytes), "mimeType": mime }));
    } else if *size <= MAX_INLINE {
        let bytes = files::read(app, &attachment).await?;
        content.extend(resources::text(&attachment, &bytes).map(text_block));
    }
    Ok(Content(content))
}
