use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::access::{ListId, role};
use crate::db::{flag, json_text};

macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "lowercase")]
        #[schemars(inline)]
        pub enum $name { $($variant),+ }
    };
}
text_enum!(Color { Gray, Red, Orange, Yellow, Green, Teal, Blue, Purple, Pink });
text_enum!(
    /// How the color of a board fills its background.
    Style { Soft, Plain, Vivid, Mesh, Dots, Grid, Stripes }
);
text_enum!(
    /// What a list does with the state of a card that comes into it.
    Mark { Keep, Done, Open }
);
text_enum!(
    /// The order in which a list shows its cards. `oldest` and `newest` are about their creation. With `due`, cards
    /// without a due date come last.
    Sort { Manual, Oldest, Newest, Due }
);
text_enum!(
    /// Which dated cards of the board a list takes: until today, until the end of this week, or all later ones.
    Takes { None, Today, Week, Later }
);

/// What a person can do on a board. Each role includes the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum Role {
    /// Reads the board.
    Viewer = 1,
    /// Writes comments.
    Commenter,
    /// Changes cards, lists, and labels.
    Editor,
    /// Changes the board and who sees it, and deletes things.
    Admin,
}

impl Role {
    pub fn of(number: i64) -> Option<Self> {
        [Self::Viewer, Self::Commenter, Self::Editor, Self::Admin].into_iter().find(|&role| role as i64 == number)
    }

    /// The error for a person who needs this role.
    pub fn missing(self) -> &'static str {
        match self {
            Self::Viewer => "You cannot see this board",
            Self::Commenter => "You can only read this board",
            Self::Editor => "You cannot change the cards and lists of this board",
            Self::Admin => "Only administrators of the board can do this",
        }
    }
}

/// A person, as others see them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Person {
    pub id: i64,
    pub name: String,
    /// The name for mentions: `@handle`.
    pub handle: String,
}

pub(super) fn maybe_json<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    match Option::<String>::deserialize(deserializer)? {
        Some(text) => serde_json::from_str(&text).map_err(serde::de::Error::custom),
        None => Ok(None),
    }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Board {
    pub id: i64,
    pub name: String,
    pub color: Color,
    #[serde(deserialize_with = "flag")]
    pub starred: bool,
    #[serde(deserialize_with = "flag")]
    pub archived: bool,
    /// When it went to the archive. UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
    /// Number of cards that are not archived.
    pub cards: i64,
    pub style: Style,
    /// Background image. It covers the style.
    pub image_id: Option<i64>,
    /// How much the image fades into the theme, in percent.
    pub dim: i64,
    /// Null for a board of one person.
    pub team_id: Option<i64>,
    pub team: Option<String>,
    /// What you can do on the board.
    #[serde(deserialize_with = "role")]
    pub role: Role,
    /// Everybody with the link can read the board without a sign-in.
    #[serde(deserialize_with = "flag")]
    pub public: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct List {
    pub id: ListId,
    /// Null for the Inbox.
    pub board_id: Option<i64>,
    pub name: String,
    pub color: Color,
    #[serde(deserialize_with = "flag")]
    pub archived: bool,
    /// When it went to the archive. UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
    /// Marks each card that comes into the list as done or as open.
    pub mark_cards: Mark,
    /// Each card that comes into the list gets this label.
    pub add_label_id: Option<i64>,
    /// Cards of the board move to this list when they are marked as done.
    #[serde(deserialize_with = "flag")]
    pub collects_done: bool,
    /// A card goes to the archive when it is in the list for this number of days.
    pub archive_after_days: Option<i64>,
    pub sort_cards: Sort,
    /// Open cards with a date move between the lists of the board that have this rule.
    pub takes_due: Takes,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ListWithCards {
    #[serde(flatten)]
    pub list: List,
    pub cards: Vec<Card>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct BoardWithLists {
    #[serde(flatten)]
    pub board: Board,
    pub lists: Vec<ListWithCards>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Label {
    pub id: i64,
    pub name: String,
    pub color: Color,
    /// The team whose boards use the label. Null for your own labels, for the Inbox and your own boards.
    #[serde(default)]
    pub team_id: Option<i64>,
}

/// A card as the board shows it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Card {
    pub id: i64,
    pub list_id: ListId,
    pub title: String,
    /// When the work starts, in the format of `due`. Null if the card has only a deadline.
    pub start: Option<String>,
    /// The deadline: local date `YYYY-MM-DD`, or local date and time `YYYY-MM-DDTHH:MM`.
    pub due: Option<String>,
    #[serde(deserialize_with = "flag")]
    pub done: bool,
    #[serde(deserialize_with = "flag")]
    pub archived: bool,
    /// When it, its list, or its board went to the archive. UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
    #[serde(deserialize_with = "json_text")]
    pub labels: Vec<Label>,
    #[serde(deserialize_with = "flag")]
    pub has_description: bool,
    pub checklist_done: i64,
    pub checklist_total: i64,
    pub comments: i64,
    /// Without the files of comments.
    pub attachments: i64,
    /// ID of the image attachment that the board shows on the card.
    pub cover: Option<i64>,
    /// The people who work on the card.
    #[serde(deserialize_with = "json_text")]
    pub assignees: Vec<Person>,
    /// The event in your Google Calendar that the card shows.
    pub event_url: Option<String>,
    /// The card shows an event from the calendar of a person. Its title and dates change only there.
    #[serde(deserialize_with = "flag")]
    pub from_event: bool,
    /// The event repeats. When the card is done, it gets the dates of the next one.
    #[serde(deserialize_with = "flag")]
    pub repeats: bool,
}

/// A card with the names of its list and board.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct LocatedCard {
    #[serde(flatten)]
    pub card: Card,
    pub list: String,
    /// Null for the Inbox.
    pub board_id: Option<i64>,
    pub board: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct SearchHit {
    #[serde(flatten)]
    pub card: LocatedCard,
    /// Text around the match. Empty without a query.
    pub snippet: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CardDetails {
    #[serde(flatten)]
    pub card: LocatedCard,
    /// Markdown.
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
    pub checklists: Vec<Checklist>,
    pub files: Vec<Attachment>,
    pub discussion: Vec<Comment>,
    /// Cards whose description or comments mention this card as `#<id>`.
    pub mentioned_in: Vec<LocatedCard>,
    /// You get a notification about each new comment.
    pub watching: bool,
    /// What you can do with the card.
    pub role: Role,
    /// The newest 100 changes, newest first.
    pub history: Vec<Activity>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Checklist {
    pub id: i64,
    pub name: String,
    #[serde(deserialize_with = "json_text")]
    pub items: Vec<ChecklistItem>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ChecklistItem {
    /// Give the ID of an existing item to keep it. Leave it out for a new item.
    #[serde(default)]
    pub id: Option<i64>,
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Attachment {
    pub id: i64,
    pub card_id: i64,
    /// The comment with this file. Null for a file of the card itself.
    #[serde(default)]
    pub comment_id: Option<i64>,
    pub name: String,
    pub mime: String,
    /// Bytes.
    pub size: i64,
    pub created_at: String,
    #[serde(skip_serializing)]
    #[schemars(skip)]
    pub blob_key: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Comment {
    pub id: i64,
    /// Markdown.
    pub body: String,
    /// `ui` for you, `@name` for another person, `mcp:<client>` for an MCP client.
    pub actor: String,
    /// The person, also if an MCP client wrote it.
    #[serde(default, deserialize_with = "maybe_json")]
    pub author: Option<Person>,
    pub created_at: String,
    pub edited_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Activity {
    pub id: i64,
    pub actor: String,
    #[serde(default, deserialize_with = "maybe_json")]
    pub author: Option<Person>,
    pub kind: String,
    #[serde(deserialize_with = "json_text")]
    pub data: Value,
    pub created_at: String,
}

/// Archived cards, the newest first.
#[derive(Debug, Serialize)]
pub struct ArchivePage {
    pub cards: Vec<LocatedCard>,
    /// There are older ones.
    pub more: bool,
}

/// Which archived cards to show.
#[derive(Debug, Default, Deserialize)]
pub struct ArchiveFilter {
    pub q: Option<String>,
    pub board: Option<i64>,
    pub list: Option<i64>,
    #[serde(default)]
    pub offset: i64,
}

/// A change of a card or a board.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Event {
    /// `ui` for you, `@name` for another person, `mcp:<client>` for an MCP client, `google` for Google, `auto` for a
    /// rule that waits.
    pub actor: String,
    /// The person, also if an MCP client or Google made the change for them.
    #[serde(default, deserialize_with = "maybe_json")]
    pub author: Option<Person>,
    pub kind: String,
    #[serde(deserialize_with = "json_text")]
    pub data: Value,
    /// UTC.
    pub created_at: String,
    /// Null for a change of the board or of its lists.
    pub card_id: Option<i64>,
    pub card: Option<String>,
    /// Null for the Inbox.
    pub board_id: Option<i64>,
    pub board: Option<String>,
    /// The text of a new or edited comment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Only cards that match all given fields.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct CardFilter {
    /// Words from the title, the description, or the comments. Each word can be the start of a longer word.
    pub query: Option<String>,
    pub board_id: Option<i64>,
    /// The Inbox is list 1.
    pub list_id: Option<i64>,
    pub label_id: Option<i64>,
    /// Only cards of this person.
    pub assignee_id: Option<i64>,
    pub done: Option<bool>,
    /// First due day, `YYYY-MM-DD`.
    pub due_from: Option<String>,
    /// Last due day, `YYYY-MM-DD`.
    pub due_to: Option<String>,
    /// Finds only archived cards, not the others.
    #[serde(default)]
    pub archived: bool,
    /// 50 if you leave it out, and 200 at most.
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Image {
    pub id: i64,
    pub name: String,
    pub mime: String,
    pub size: i64,
    #[serde(skip_serializing)]
    pub blob_key: String,
}

macro_rules! choice {
    ($name:ident { $first:ident, $($variant:ident),+ }) => {
        #[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name { #[default] $first, $($variant),+ }
    };
}
choice!(Density { Compact, Comfortable, Dense });
choice!(Corners { Normal, Square, Round });
choice!(ListWidth { Normal, Narrow, Wide });
choice!(ListSurface { Solid, Glass });
choice!(Clock { Auto, H12, H24 });
choice!(StartPage { Boards, Last, Inbox, Planner });

/// The appearance of the application. A field that is not in the database has its default value.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// None is the color of the design system.
    pub accent: Option<Color>,
    pub density: Density,
    pub corners: Corners,
    pub list_width: ListWidth,
    pub list_surface: ListSurface,
    pub hide_covers: bool,
    pub hide_done: bool,
    pub still: bool,
    /// 0 is Sunday. None follows the region of the browser.
    pub week_start: Option<u8>,
    pub clock: Clock,
    pub start_page: StartPage,
}

/// Fields to change. Fields that are left out stay as they are.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct BoardPatch {
    pub name: Option<String>,
    pub color: Option<Color>,
    pub starred: Option<bool>,
    pub archived: Option<bool>,
    /// Background made from the color. It also removes the background image.
    pub style: Option<Style>,
    /// Background image that you uploaded.
    pub image_id: Option<i64>,
    /// How much the image fades into the theme: 0 to 90 percent.
    pub dim: Option<i64>,
}

/// Fields to change. Fields that are left out stay as they are.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ListPatch {
    pub name: Option<String>,
    pub color: Option<Color>,
    pub archived: Option<bool>,
    /// Automation: marks each card that comes into the list as done or as open.
    pub mark_cards: Option<Mark>,
    /// Automation: each card that comes into the list gets this label. 0 removes the rule.
    pub add_label_id: Option<i64>,
    /// Automation: cards of the board move to this list when they are marked as done. Only one list can do this.
    pub collects_done: Option<bool>,
    /// Automation: a card goes to the archive when it is in the list for this number of days, 1 to 3650. Cards that are
    /// already there for longer go at once. 0 removes the rule.
    pub archive_after_days: Option<i64>,
    /// Automation: the list keeps its cards in this order. In a sorted list, the place of a moved card has no effect.
    /// The Inbox can also have it.
    pub sort_cards: Option<Sort>,
    /// Automation: open cards with a date move between the lists of the board that have this rule. A new date puts a
    /// card into the right list, and later the card only moves to a more urgent one. `none` removes the rule.
    pub takes_due: Option<Takes>,
}

/// Fields to change. Fields that are left out stay as they are.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct CardPatch {
    pub title: Option<String>,
    /// Markdown.
    pub description: Option<String>,
    /// The deadline: local date `YYYY-MM-DD`, or local date and time `YYYY-MM-DDTHH:MM`. An empty string removes it.
    /// The start moves with it.
    pub due: Option<String>,
    /// When the work starts, in the format of `due` and not after it. An empty string removes it.
    pub start: Option<String>,
    pub done: Option<bool>,
    pub archived: Option<bool>,
    /// All labels of the card. An empty list removes them.
    pub label_ids: Option<Vec<i64>>,
    /// IDs of all people who work on the card. They must see its board. An empty list removes them.
    pub assignee_ids: Option<Vec<i64>>,
    /// ID of an image attachment of this card. 0 removes the cover.
    pub cover: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NewCard {
    /// List of the card. The Inbox is list 1.
    pub list_id: i64,
    pub title: String,
    /// Puts the card at the top of the list, not at the end.
    #[serde(default)]
    pub top: bool,
    #[serde(flatten)]
    pub fields: NewCardFields,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct NewCardFields {
    /// Markdown.
    pub description: Option<String>,
    /// The deadline: local date `YYYY-MM-DD`, or local date and time `YYYY-MM-DDTHH:MM`.
    pub due: Option<String>,
    /// When the work starts, in the format of `due` and not after it.
    pub start: Option<String>,
    pub label_ids: Option<Vec<i64>>,
    /// IDs of the people who work on the card. They must see its board.
    pub assignee_ids: Option<Vec<i64>>,
}
