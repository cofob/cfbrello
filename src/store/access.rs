//! Who sees what. Each `Store` works for one viewer, so its reads return only what this person can see, and its writes
//! check the role on the board first.

use std::sync::Arc;

use super::*;

/// For whom the store works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Viewer {
    /// The server itself, for its regular work. It sees everything.
    System,
    User(i64),
    /// Everybody on the internet, for one public board.
    Public(i64),
}

/// Who changes something.
#[derive(Clone, Debug)]
pub struct Actor {
    /// `ui` for a person, `mcp:<client>` for an MCP client, or the name of a part of the server.
    pub name: Arc<str>,
    pub viewer: Viewer,
    /// The approval of an MCP client. Two clients can have the same name.
    pub grant: Option<i64>,
}

impl Actor {
    /// A person in the browser or in the app.
    pub fn user(id: i64) -> Self {
        Self::part("ui", id)
    }

    /// A part of the server that works for a person.
    pub fn part(name: &str, user: i64) -> Self {
        Self { name: name.into(), viewer: Viewer::User(user), grant: None }
    }

    pub fn system(name: &str) -> Self {
        Self { name: name.into(), viewer: Viewer::System, grant: None }
    }

    /// Reads a public board.
    pub fn public(board: i64) -> Self {
        Self { name: "public".into(), viewer: Viewer::Public(board), grant: None }
    }

    /// The person behind the change.
    pub fn id(&self) -> Option<i64> {
        match self.viewer {
            Viewer::User(id) => Some(id),
            _ => None,
        }
    }
}

impl From<&Actor> for Actor {
    fn from(actor: &Actor) -> Self {
        actor.clone()
    }
}

/// Whose labels and whose calendar days a board uses. The Inbox belongs to a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    User(i64),
    Team(i64),
}

impl Scope {
    /// The values for the columns `owner_id` and `team_id`.
    pub fn columns(self) -> (Option<i64>, Option<i64>) {
        match self {
            Self::User(id) => (Some(id), None),
            Self::Team(id) => (None, Some(id)),
        }
    }

    pub(super) fn of(owner: Option<i64>, team: Option<i64>) -> Result<Self> {
        team.map(Self::Team).or(owner.map(Self::User)).ok_or(Error::NotFound)
    }

    /// A condition for a table with both columns. IDs are numbers, so they can be a part of the SQL.
    pub(super) fn is(self, table: &str) -> String {
        match self {
            Self::User(id) => format!("({table}.owner_id IS {id} AND {table}.team_id IS NULL)"),
            Self::Team(id) => format!("{table}.team_id IS {id}"),
        }
    }
}

/// What the viewer can do on a board.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    role: Role,
    scope: Scope,
}

#[derive(Deserialize)]
struct PlaceRow {
    board_id: i64,
    #[serde(deserialize_with = "role")]
    role: Role,
    owner_id: Option<i64>,
    team_id: Option<i64>,
}

/// The number that the database has for a role.
pub fn role<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Role, D::Error> {
    Ok(Role::of(i64::deserialize(deserializer)?).unwrap_or(Role::Viewer))
}

impl Viewer {
    /// The boards that the viewer sees, as SQL.
    pub(super) fn boards(self) -> String {
        match self {
            Self::System => "(SELECT id FROM board)".into(),
            Self::User(id) => format!("(SELECT board_id FROM board_access WHERE user_id = {id})"),
            Self::Public(board) => format!("({board})"),
        }
    }

    /// A condition for a query with the table `list`: the viewer sees the list and its cards.
    pub(super) fn sees(self) -> String {
        match self {
            Self::System => "true".into(),
            Self::User(id) => format!("(list.owner_id = {id} OR list.board_id IN {})", self.boards()),
            Self::Public(board) => format!("list.board_id = {board}"),
        }
    }

    /// A condition for the column with a list. For each person, list 1 is the own Inbox.
    pub(super) fn is_list(self, column: &str, list: i64) -> String {
        match self {
            Self::User(id) if list == INBOX => format!("{column} = (SELECT id FROM list WHERE owner_id = {id})"),
            _ => format!("{column} = {list}"),
        }
    }

    /// The columns with the author of a comment or a change. Own changes come as `ui`, as in the time when there was
    /// only one person, and those of others with their name.
    pub(super) fn author(self, table: &str) -> String {
        let person = person_json("p");
        let me = match self {
            Self::User(id) => id,
            _ => 0,
        };
        format!(
            "CASE WHEN {table}.actor = 'ui' AND {table}.user_id IS NOT {me}
               THEN coalesce((SELECT '@' || p.name FROM user p WHERE p.id = {table}.user_id), '@Former member') ELSE {table}.actor END AS actor,
             (SELECT {person} FROM user p WHERE p.id = {table}.user_id) AS author"
        )
    }
}

pub(super) fn person_json(table: &str) -> String {
    format!("json_object('id', {table}.id, 'name', {table}.name, 'handle', {table}.handle)")
}

impl Store {
    pub(super) fn viewer(&self) -> Viewer {
        self.actor.viewer
    }

    /// The person for whom the store works.
    pub(super) fn me(&self) -> Result<i64> {
        self.actor.id().ok_or(Error::Forbidden("Only a person can do this"))
    }

    /// The place of a board. All places of a person come with one query, because a change often needs several.
    async fn place(&self, board: i64) -> Result<Place> {
        let known = self.pending().places.clone();
        let places = match known {
            Some(places) => places,
            None => {
                let query = match self.viewer() {
                    Viewer::User(id) => format!(
                        "SELECT a.board_id, a.role, b.owner_id, b.team_id FROM board_access a
                         JOIN board b ON b.id = a.board_id WHERE a.user_id = {id}"
                    ),
                    Viewer::System => "SELECT id AS board_id, 4 AS role, owner_id, team_id FROM board".into(),
                    Viewer::Public(board) => {
                        format!("SELECT id AS board_id, 1 AS role, owner_id, team_id FROM board WHERE id = {board}")
                    }
                };
                let mut places = HashMap::new();
                for PlaceRow { board_id, role, owner_id, team_id } in self.db.all(sql!(query)).await? {
                    places.insert(board_id, Place { role, scope: Scope::of(owner_id, team_id)? });
                }
                let places = Arc::new(places);
                self.pending().places = Some(places.clone());
                places
            }
        };
        places.get(&board).copied().ok_or(Error::NotFound)
    }

    /// Remembers a board that this transaction creates.
    pub(super) async fn add_place(&self, board: i64, scope: Scope) -> Result<()> {
        // The first look loads all other places.
        let _ = self.place(board).await;
        if let Some(places) = &mut self.pending().places {
            Arc::make_mut(places).insert(board, Place { role: Role::Admin, scope });
        }
        Ok(())
    }

    /// Checks the role on a board. None is the own Inbox, because nobody sees another one.
    pub(super) async fn require(&self, board: Option<i64>, role: Role) -> Result<()> {
        let Some(board) = board else { return Ok(()) };
        if self.place(board).await?.role >= role { Ok(()) } else { Err(Error::Forbidden(role.missing())) }
    }

    pub(super) async fn role(&self, board: Option<i64>) -> Result<Role> {
        match board {
            Some(board) => Ok(self.place(board).await?.role),
            None => Ok(Role::Admin),
        }
    }

    pub(super) async fn is_allowed(&self, board: Option<i64>, role: Role) -> Result<bool> {
        match self.require(board, role).await {
            Ok(()) => Ok(true),
            Err(Error::Forbidden(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Whose labels the cards of a board have.
    pub(super) async fn scope(&self, board: Option<i64>) -> Result<Scope> {
        match board {
            Some(board) => Ok(self.place(board).await?.scope),
            None => Ok(Scope::User(self.me()?)),
        }
    }

    /// The team must exist, and the person must be a member.
    pub(super) async fn require_team(&self, team: i64, admin: bool) -> Result<()> {
        #[derive(Deserialize)]
        struct Member {
            #[serde(deserialize_with = "crate::db::flag")]
            admin: bool,
        }
        let query = "SELECT admin FROM team_member WHERE team_id = ? AND user_id = ?";
        let member: Member = self.db.one(sql!(query, team, self.me()?)).await?;
        if admin && !member.admin {
            return Err(Error::Forbidden("Only administrators of the team can do this"));
        }
        Ok(())
    }

    /// Labels, assignees, and watchers of cards that came from another place. Labels of the other person or team
    /// become labels with the same name and color here.
    pub(super) async fn adapt_cards(&self, cards: &[i64], board: Option<i64>, scope: Scope) -> Result<()> {
        let cards = json!(cards).to_string();
        let (owner, team) = scope.columns();
        let (own, known) = (scope.is("l"), scope.is("k"));
        self.write(sql!(
            format!(
                "INSERT INTO label (name, color, owner_id, team_id)
                 SELECT DISTINCT l.name, l.color, ?, ? FROM card_label cl JOIN label l ON l.id = cl.label_id
                 WHERE cl.card_id IN (SELECT value FROM json_each(?)) AND NOT {own}
                 AND NOT EXISTS (SELECT 1 FROM label k WHERE {known} AND k.name = l.name AND k.color = l.color)"
            ),
            owner,
            team,
            cards
        ));
        self.write(sql!(
            format!(
                "INSERT OR IGNORE INTO card_label (card_id, label_id)
                 SELECT cl.card_id, (SELECT min(k.id) FROM label k
                   WHERE {known} AND k.name = l.name AND k.color = l.color)
                 FROM card_label cl JOIN label l ON l.id = cl.label_id
                 WHERE cl.card_id IN (SELECT value FROM json_each(?)) AND NOT {own}"
            ),
            cards
        ));
        self.write(sql!(
            format!(
                "DELETE FROM card_label WHERE card_id IN (SELECT value FROM json_each(?))
                 AND label_id NOT IN (SELECT l.id FROM label l WHERE {own})"
            ),
            cards
        ));
        self.drop_strangers(&cards, board)
    }

    /// Takes people without access off some cards, given as JSON.
    pub(super) fn drop_strangers(&self, cards: &str, board: Option<i64>) -> Result<()> {
        let people = match board {
            Some(board) => format!("SELECT user_id FROM board_access WHERE board_id = {board}"),
            None => format!("SELECT {}", self.me()?),
        };
        for table in ["card_assignee", "card_watch"] {
            self.write(sql!(
                format!(
                    "DELETE FROM {table} WHERE card_id IN (SELECT value FROM json_each(?)) AND user_id NOT IN ({people})"
                ),
                cards
            ));
        }
        Ok(())
    }
}

/// The ID of a list. Each person has an Inbox with an own ID, but everybody knows it as list 1. The database returns
/// the ID of an Inbox with a minus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(transparent)]
#[schemars(inline)]
pub struct ListId(i64);

impl ListId {
    /// The ID in the database.
    pub fn get(self) -> i64 {
        self.0.abs()
    }
}

impl Serialize for ListId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(if self.0 < 0 { INBOX } else { self.0 })
    }
}
