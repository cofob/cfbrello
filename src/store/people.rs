//! People, teams, invitations, and who can see a board.

use super::{notifications::About, *};
use crate::{db::flag, secret};

const INVITATION_SECONDS: i64 = 7 * 24 * 60 * 60;

/// What the identity provider knows about a person.
#[derive(Clone, Debug, Default)]
pub struct Identity {
    pub sub: String,
    pub name: Option<String>,
    pub username: Option<String>,
    /// Only if the provider verified it.
    pub email: Option<String>,
}

impl Identity {
    fn name(&self) -> String {
        let names = [&self.name, &self.username, &self.email];
        let name =
            names.into_iter().flatten().map(|name| name.trim()).find(|name| !name.is_empty()).unwrap_or("Somebody");
        name.chars().filter(|c| !c.is_control()).take(100).collect()
    }

    /// The start of a name for mentions.
    fn handle(&self) -> String {
        let email = self.email.as_deref().and_then(|email| email.split('@').next());
        let names = [self.username.as_deref().and_then(|name| name.split('@').next()), email, self.name.as_deref()];
        names.into_iter().flatten().map(handle).find(|handle| !handle.is_empty()).unwrap_or("user".into())
    }
}

/// Small Latin letters, digits, and `_`, `.`, or `-` between them. The texts of mentions have the same rule.
fn handle(name: &str) -> String {
    let name: String = name.trim().to_lowercase().replace(' ', ".");
    let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "_.-".contains(*c)).take(32).collect();
    name.trim_matches(['_', '.', '-']).to_owned()
}

/// The person who is signed in.
#[derive(Debug, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub handle: String,
    pub email: Option<String>,
    /// Administrators decide who can use the site.
    #[serde(deserialize_with = "flag")]
    pub admin: bool,
    pub time_zone: Option<String>,
}

/// A person for the administrators.
#[derive(Debug, Serialize, Deserialize)]
pub struct Account {
    #[serde(flatten)]
    pub user: User,
    #[serde(deserialize_with = "flag")]
    pub disabled: bool,
    pub created_at: String,
    /// The configuration names this person, so nobody can take the access away.
    #[serde(default)]
    pub fixed: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct AccountPatch {
    pub admin: Option<bool>,
    pub disabled: Option<bool>,
}

/// The choices of the administrators.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Only administrators of the site can invite new people, and not also those of teams.
    pub only_admins_invite: bool,
    pub public_boards: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { only_admins_invite: false, public_boards: true }
    }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Member {
    #[serde(flatten)]
    pub person: Person,
    #[serde(deserialize_with = "flag")]
    pub admin: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Team {
    pub id: i64,
    pub name: String,
    pub color: Color,
    /// The days of lists that take cards by their date.
    pub time_zone: Option<String>,
    /// 0 is Sunday. Null is Monday.
    pub week_start: Option<i64>,
    /// You can change the team and its members.
    #[serde(deserialize_with = "flag")]
    pub admin: bool,
    #[serde(deserialize_with = "json_text")]
    pub members: Vec<Member>,
}

#[derive(Debug, Default, Deserialize)]
pub struct TeamPatch {
    pub name: Option<String>,
    pub color: Option<Color>,
    pub time_zone: Option<String>,
    pub week_start: Option<i64>,
}

/// Somebody on a board.
#[derive(Debug, Serialize, Deserialize)]
pub struct BoardMember {
    #[serde(flatten)]
    pub person: Person,
    #[serde(deserialize_with = "role")]
    pub role: Role,
    /// The role comes from the team and not from this board.
    #[serde(deserialize_with = "flag")]
    pub from_team: bool,
    #[serde(deserialize_with = "flag")]
    pub guest: bool,
}

/// What everybody sees on a public board, next to its lists and cards.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Public {
    /// The secret part of the address. Null if the board is not public.
    pub key: Option<String>,
    #[serde(deserialize_with = "flag")]
    pub files: bool,
    #[serde(deserialize_with = "flag")]
    pub comments: bool,
    /// The names of assignees and authors.
    #[serde(deserialize_with = "flag")]
    pub people: bool,
    #[serde(deserialize_with = "flag")]
    pub history: bool,
}

#[derive(Debug, Serialize)]
pub struct Access {
    /// The role of members of the team without their own role. Null is no access.
    pub team_role: Option<Role>,
    pub members: Vec<BoardMember>,
    pub public: Public,
}

#[derive(Debug, Default, Deserialize)]
pub struct PublicPatch {
    pub on: Option<bool>,
    /// Makes a new address, and the old one ends.
    #[serde(default)]
    pub new_key: bool,
    pub files: Option<bool>,
    pub comments: Option<bool>,
    pub people: Option<bool>,
    pub history: Option<bool>,
}

/// Where an invitation leads. Without both, it is only for the site.
#[derive(Clone, Debug, Deserialize)]
pub struct NewInvitation {
    pub team_id: Option<i64>,
    pub board_id: Option<i64>,
    /// On a board. In a team, `admin` makes an administrator, and all others make a member.
    pub role: Option<Role>,
    pub email: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Invitation {
    pub id: i64,
    pub created_by: i64,
    /// The name of the person who made it.
    pub by: String,
    pub email: Option<String>,
    pub team_id: Option<i64>,
    pub team: Option<String>,
    pub board_id: Option<i64>,
    pub board: Option<String>,
    #[serde(deserialize_with = "role")]
    pub role: Role,
    /// Unix seconds.
    pub expires_at: i64,
}

const INVITATION: &str = "SELECT i.id, i.created_by, u.name AS \"by\", i.email, i.team_id, t.name AS team, i.board_id,
    b.name AS board, i.role, i.expires_at FROM invitation i JOIN user u ON u.id = i.created_by
  LEFT JOIN team t ON t.id = i.team_id LEFT JOIN board b ON b.id = i.board_id
  WHERE i.expires_at > unixepoch() AND u.disabled_at IS NULL";

const USER: &str = "SELECT id, name, handle, email, admin, time_zone, disabled_at IS NOT NULL AS disabled, created_at
  FROM user";

#[derive(Deserialize)]
struct Saved {
    #[serde(deserialize_with = "json_text")]
    data: Settings,
}

/// A name of a time zone, or nothing if the server does not know it.
fn time_zone(name: &str) -> Option<&str> {
    jiff::tz::TimeZone::get(name).ok().map(|_| name)
}

impl Store {
    pub async fn user(&self) -> Result<User> {
        self.db.one(sql!(format!("{USER} WHERE id = ?"), self.me()?)).await
    }

    /// The person with an account of the identity provider, and whether the person can come in.
    pub async fn user_of(&self, sub: &str) -> Result<Option<(i64, bool)>> {
        #[derive(Deserialize)]
        struct Found {
            id: i64,
            #[serde(deserialize_with = "flag")]
            active: bool,
        }
        let query = "SELECT id, disabled_at IS NULL AS active FROM user WHERE sub = ?";
        Ok(self.db.optional::<Found>(sql!(query, sub)).await?.map(|found| (found.id, found.active)))
    }

    /// The name and the address can be different at each sign-in.
    pub async fn update_identity(&self, id: i64, identity: &Identity) -> Result<()> {
        self.db
            .run(sql!(
                "UPDATE user SET name = ?1, email = ?2 WHERE id = ?3 AND (name <> ?1 OR email IS NOT ?2)",
                identity.name(),
                identity.email,
                id
            ))
            .await
    }

    /// Gives everything from the time of one person to the owner, if nobody has it yet.
    pub async fn claim_owner(&self, identity: &Identity) -> Result<i64> {
        let free = self.db.optional::<Id>(sql!("SELECT id FROM user WHERE id = 1 AND sub IS NULL")).await?;
        if free.is_none() {
            return self.add_user(identity, true).await;
        }
        let handle = self.free_handle(identity, Some(1)).await?;
        self.write(sql!(
            "UPDATE user SET sub = ?, name = ?, handle = ?, email = ? WHERE id = 1",
            identity.sub,
            identity.name(),
            handle,
            identity.email
        ));
        Ok(1)
    }

    async fn free_handle(&self, identity: &Identity, own: Option<i64>) -> Result<String> {
        #[derive(Deserialize)]
        struct Handle {
            handle: String,
        }
        let wanted = identity.handle();
        let query = "SELECT handle FROM user WHERE id IS NOT ?1 AND substr(handle, 1, length(?2)) = ?2";
        let taken: Vec<Handle> = self.db.all(sql!(query, own, wanted)).await?;
        let is_free = |name: &str| !taken.iter().any(|taken| taken.handle == name);
        let names = std::iter::once(wanted.clone()).chain((2..).map(|number| format!("{wanted}{number}")));
        Ok(names.into_iter().find(|name| is_free(name)).unwrap_or_default())
    }

    /// Adds a person with an Inbox. Returns the ID.
    async fn add_user(&self, identity: &Identity, admin: bool) -> Result<i64> {
        let handle = self.free_handle(identity, None).await?;
        let id = self.next_id("user").await?;
        self.write(sql!(
            "INSERT INTO user (id, sub, handle, name, email, admin) VALUES (?, ?, ?, ?, ?, ?)",
            id,
            identity.sub,
            handle,
            identity.name(),
            identity.email,
            admin
        ));
        let list = self.next_id("list").await?;
        self.write(sql!("INSERT INTO list (id, owner_id, name, position) VALUES (?, ?, 'Inbox', 0)", list, id));
        self.touch_users([id]);
        self.touch_admins().await?;
        Ok(id)
    }

    async fn touch_admins(&self) -> Result<()> {
        let admins: Vec<Id> = self.db.all(sql!("SELECT id FROM user WHERE admin")).await?;
        self.touch_users(admins.into_iter().map(|row| row.id));
        Ok(())
    }

    pub(super) async fn touch_team(&self, team: i64) -> Result<()> {
        let query = "SELECT user_id AS id FROM team_member WHERE team_id = ?1
            UNION SELECT a.user_id FROM board_access a JOIN board b ON b.id = a.board_id WHERE b.team_id = ?1";
        let people: Vec<Id> = self.db.all(sql!(query, team)).await?;
        self.touch_users(people.into_iter().map(|row| row.id));
        Ok(())
    }

    /// Saves the time zone of the browser, for the days of the own lists.
    pub async fn set_time_zone(&self, name: &str) -> Result<()> {
        if let Some(name) = time_zone(name) {
            self.write(sql!("UPDATE user SET time_zone = ? WHERE id = ?", name, self.me()?));
        }
        Ok(())
    }

    /// People whom the viewer meets in teams and on boards, and the viewer.
    pub async fn people(&self) -> Result<Vec<Person>> {
        let me = self.me()?;
        let query = "SELECT id, name, handle FROM user WHERE disabled_at IS NULL AND (id = ?1
            OR id IN (SELECT o.user_id FROM team_member m JOIN team_member o ON o.team_id = m.team_id WHERE m.user_id = ?1)
            OR id IN (SELECT o.user_id FROM board_access a JOIN board_access o ON o.board_id = a.board_id
              WHERE a.user_id = ?1)) ORDER BY name, id";
        self.db.all(sql!(query, me)).await
    }

    /// An active person by the name for mentions.
    pub async fn person_by_handle(&self, name: &str) -> Result<Person> {
        let name = name.trim().trim_start_matches('@').to_lowercase();
        let query = "SELECT id, name, handle FROM user WHERE handle = ? AND disabled_at IS NULL";
        match self.db.optional(sql!(query, name)).await? {
            Some(person) => Ok(person),
            None => bad(format!("There is no person @{name} here. Send an invitation.")),
        }
    }

    pub(super) async fn person(&self, id: i64) -> Result<Person> {
        self.db.one(sql!("SELECT id, name, handle FROM user WHERE id = ?", id)).await
    }

    // ---- The site

    pub async fn settings(&self) -> Result<Settings> {
        let saved: Option<Saved> = self.db.optional(sql!("SELECT data FROM setting")).await?;
        Ok(saved.map(|saved| saved.data).unwrap_or_default())
    }

    async fn require_site_admin(&self) -> Result<()> {
        if self.user().await?.admin {
            Ok(())
        } else {
            Err(Error::Forbidden("Only administrators of the site can do this"))
        }
    }

    pub async fn set_settings(&self, settings: &Settings) -> Result<()> {
        self.require_site_admin().await?;
        self.write(sql!(
            "INSERT INTO setting (id, data) VALUES (1, ?) ON CONFLICT DO UPDATE SET data = excluded.data",
            serde_json::to_string(settings)?
        ));
        let everybody: Vec<Id> = self.db.all(sql!("SELECT id FROM user")).await?;
        self.touch_users(everybody.into_iter().map(|row| row.id));
        Ok(())
    }

    pub async fn accounts(&self, owner_sub: Option<&str>) -> Result<Vec<Account>> {
        self.require_site_admin().await?;
        let fixed = self.fixed(owner_sub).await?;
        let mut accounts: Vec<Account> = self.db.all(sql!(format!("{USER} ORDER BY name, id"))).await?;
        for account in &mut accounts {
            account.fixed = Some(account.user.id) == fixed;
        }
        Ok(accounts)
    }

    /// The account that the configuration names.
    async fn fixed(&self, owner_sub: Option<&str>) -> Result<Option<i64>> {
        match owner_sub {
            Some(sub) => Ok(self.user_of(sub).await?.map(|(id, _)| id)),
            None => Ok(None),
        }
    }

    pub async fn update_account(&self, id: i64, patch: &AccountPatch, owner_sub: Option<&str>) -> Result<()> {
        self.require_site_admin().await?;
        self.person(id).await?;
        let weaker = patch.admin == Some(false) || patch.disabled == Some(true);
        if weaker && (Some(id) == self.fixed(owner_sub).await? || Some(id) == self.actor.id()) {
            return bad("You cannot take the access away from yourself or from the owner of the site");
        }
        if let Some(admin) = patch.admin {
            self.write(sql!("UPDATE user SET admin = ? WHERE id = ?", admin, id));
        }
        if let Some(disabled) = patch.disabled {
            let time = if disabled { NOW } else { "NULL" };
            self.write(sql!(format!("UPDATE user SET disabled_at = {time} WHERE id = ?"), id));
            if disabled {
                for table in ["session", "oauth_grant", "ticket", "invitation"] {
                    let column = if table == "invitation" { "created_by" } else { "user_id" };
                    self.write(sql!(format!("DELETE FROM {table} WHERE {column} = ?"), id));
                }
            }
        }
        self.touch_users([id]);
        self.touch_admins().await
    }

    /// Deletes a person with the Inbox and the own boards. Boards of teams stay.
    pub async fn delete_account(&self, id: i64) -> Result<()> {
        self.require_site_admin().await?;
        let account: Account = self.db.one(sql!(format!("{USER} WHERE id = ?"), id)).await?;
        if !account.disabled {
            return bad("Disable the account first");
        }
        self.write(sql!("DELETE FROM user WHERE id = ?", id));
        self.touch_admins().await
    }

    /// Teams in which no active person is an administrator. An administrator of the site can name a new one.
    pub async fn lost_teams(&self) -> Result<Vec<Team>> {
        self.require_site_admin().await?;
        self.select_teams(&format!("NOT EXISTS ({ACTIVE_ADMIN})")).await
    }

    // ---- Teams

    async fn select_teams(&self, condition: &str) -> Result<Vec<Team>> {
        let me = self.me()?;
        let query = format!(
            "SELECT t.id, t.name, t.color, t.time_zone, t.week_start,
               EXISTS (SELECT 1 FROM team_member WHERE team_id = t.id AND user_id = {me} AND admin) AS admin,
               (SELECT json_group_array(json_object('id', u.id, 'name', u.name, 'handle', u.handle, 'admin', m.admin)
                  ORDER BY u.name, u.id)
                FROM team_member m JOIN user u ON u.id = m.user_id WHERE m.team_id = t.id) AS members
             FROM team t WHERE {condition} ORDER BY t.name, t.id"
        );
        self.db.all(sql!(query)).await
    }

    /// The teams of this person.
    pub async fn teams(&self) -> Result<Vec<Team>> {
        let me = self.me()?;
        self.select_teams(&format!("t.id IN (SELECT team_id FROM team_member WHERE user_id = {me})")).await
    }

    pub async fn team(&self, id: i64) -> Result<Team> {
        self.teams().await?.into_iter().find(|team| team.id == id).ok_or(Error::NotFound)
    }

    pub async fn create_team(&self, name: &str, color: Color, zone: Option<&str>) -> Result<i64> {
        let name = super::name(name)?;
        let id = self.next_id("team").await?;
        self.write(sql!(
            "INSERT INTO team (id, name, color, time_zone) VALUES (?, ?, ?, ?)",
            id,
            name,
            color,
            zone.and_then(time_zone)
        ));
        self.write(sql!("INSERT INTO team_member (team_id, user_id, admin) VALUES (?, ?, 1)", id, self.me()?));
        self.touch_board(None);
        Ok(id)
    }

    pub async fn update_team(&self, id: i64, patch: &TeamPatch) -> Result<()> {
        self.require_team(id, true).await?;
        if let Some(name) = &patch.name {
            self.write(sql!("UPDATE team SET name = ? WHERE id = ?", super::name(name)?, id));
        }
        if let Some(color) = patch.color {
            self.write(sql!("UPDATE team SET color = ? WHERE id = ?", color, id));
        }
        if let Some(name) = &patch.time_zone {
            let Some(name) = time_zone(name) else { return bad("There is no such time zone") };
            self.write(sql!("UPDATE team SET time_zone = ? WHERE id = ?", name, id));
        }
        if let Some(day) = patch.week_start {
            if !(0..=6).contains(&day) {
                return bad("The first day of the week is a number from 0 to 6");
            }
            self.write(sql!("UPDATE team SET week_start = ? WHERE id = ?", day, id));
        }
        self.touch_team(id).await
    }

    /// Deletes a team without boards.
    pub async fn delete_team(&self, id: i64) -> Result<()> {
        self.require_team(id, true).await?;
        if self.db.optional::<Id>(sql!("SELECT id FROM board WHERE team_id = ? LIMIT 1", id)).await?.is_some() {
            return bad("The team still has boards, perhaps in the archive. Move or delete them first.");
        }
        self.touch_team(id).await?;
        self.write(sql!("DELETE FROM team WHERE id = ?", id));
        Ok(())
    }

    /// Adds a person to a team, or changes what a member can do.
    pub async fn set_member(&self, team: i64, user: i64, admin: bool) -> Result<()> {
        if let Err(error) = self.require_team(team, true).await {
            // A team without an administrator gets one from the administrator of the site.
            let lost = self.user().await?.admin && self.lost_teams().await?.iter().any(|lost| lost.id == team);
            if !lost || !admin {
                return Err(error);
            }
        }
        let query = "SELECT id FROM user WHERE id = ? AND disabled_at IS NULL";
        self.db.one::<Id>(sql!(query, user)).await?;
        if !admin {
            self.check_last_admin(team, user).await?;
        }
        self.write(sql!(
            "INSERT INTO team_member (team_id, user_id, admin) VALUES (?, ?, ?)
             ON CONFLICT DO UPDATE SET admin = excluded.admin",
            team,
            user,
            admin
        ));
        self.touch_users([user]);
        if self.is_new_member(team, user).await? {
            self.notify(vec![user], Notice::Added, About { team: Some(team), ..About::default() }, json!({}));
        }
        self.touch_team(team).await
    }

    async fn is_new_member(&self, team: i64, user: i64) -> Result<bool> {
        let query = "SELECT 1 AS id FROM team_member WHERE team_id = ? AND user_id = ?";
        Ok(self.db.optional::<Id>(sql!(query, team, user)).await?.is_none())
    }

    async fn check_last_admin(&self, team: i64, user: i64) -> Result<()> {
        let others =
            format!("SELECT 1 AS id FROM team t WHERE t.id = ? AND EXISTS ({ACTIVE_ADMIN} AND m.user_id <> ?)");
        let mine = "SELECT 1 AS id FROM team_member WHERE team_id = ? AND user_id = ? AND admin";
        if self.db.optional::<Id>(sql!(mine, team, user)).await?.is_some()
            && self.db.optional::<Id>(sql!(others, team, user)).await?.is_none()
        {
            return bad("This is the last administrator of the team. Name another one first.");
        }
        Ok(())
    }

    /// Takes a person out of a team. Everybody can leave a team.
    pub async fn remove_member(&self, team: i64, user: i64) -> Result<()> {
        self.require_team(team, self.actor.id() != Some(user)).await?;
        self.check_last_admin(team, user).await?;
        self.touch_team(team).await?;
        self.write(sql!("DELETE FROM team_member WHERE team_id = ? AND user_id = ?", team, user));
        // Otherwise the person would become a guest on boards with an own role.
        self.write(sql!(
            "DELETE FROM board_member WHERE user_id = ? AND board_id IN (SELECT id FROM board WHERE team_id = ?)",
            user,
            team
        ));
        self.forget_cards(Some(user));
        Ok(())
    }

    /// People without access do not work on cards and do not watch them.
    fn forget_cards(&self, user: Option<i64>) {
        for table in ["card_assignee", "card_watch"] {
            self.write(sql!(
                format!(
                    "DELETE FROM {table} WHERE (?1 IS NULL OR user_id = ?1) AND NOT EXISTS (
                       SELECT 1 FROM card c JOIN list ON list.id = c.list_id WHERE c.id = {table}.card_id
                       AND (list.owner_id = {table}.user_id OR EXISTS (SELECT 1 FROM board_access a
                         WHERE a.board_id = list.board_id AND a.user_id = {table}.user_id)))"
                ),
                user
            ));
        }
    }

    // ---- Boards

    /// The people who see a board.
    pub async fn board_people(&self, board: i64) -> Result<Vec<BoardMember>> {
        self.require(Some(board), Role::Viewer).await?;
        let query = "SELECT u.id, u.name, u.handle, a.role,
              o.user_id IS NULL OR coalesce(m.admin, 0) AS from_team,
              b.team_id IS NOT NULL AND m.user_id IS NULL AS guest
            FROM board_access a JOIN board b ON b.id = a.board_id JOIN user u ON u.id = a.user_id
            LEFT JOIN board_member o ON o.board_id = b.id AND o.user_id = u.id
            LEFT JOIN team_member m ON m.team_id = b.team_id AND m.user_id = u.id
            WHERE b.id = ? AND u.disabled_at IS NULL ORDER BY u.name, u.id";
        self.db.all(sql!(query, board)).await
    }

    pub async fn public(&self, board: i64) -> Result<Public> {
        let query = "SELECT public_key AS key, public_files AS files, public_comments AS comments,
            public_people AS people, public_history AS history FROM board WHERE id = ?";
        self.db.one(sql!(query, board)).await
    }

    /// The public board behind an address.
    pub async fn public_board(&self, key: &str) -> Result<i64> {
        if !self.settings().await?.public_boards {
            return Err(Error::NotFound);
        }
        let query = "SELECT id FROM board WHERE public_key = ? AND archived_at IS NULL";
        Ok(self.db.one::<Id>(sql!(query, key)).await?.id)
    }

    pub async fn access(&self, board: i64) -> Result<Access> {
        #[derive(Deserialize)]
        struct Default {
            team_role: i64,
        }
        let members = self.board_people(board).await?;
        let mut public = self.public(board).await?;
        // The address is a secret, so only those who can also change it see it, and others know it if they got it.
        if !self.is_allowed(Some(board), Role::Admin).await? {
            public.key = public.key.map(|_| String::new());
        }
        let found: Default = self.db.one(sql!("SELECT team_role FROM board WHERE id = ?", board)).await?;
        Ok(Access { team_role: Role::of(found.team_role), members, public })
    }

    async fn require_team_board(&self, board: i64) -> Result<i64> {
        self.require(Some(board), Role::Admin).await?;
        match self.scope(Some(board)).await? {
            Scope::Team(team) => Ok(team),
            Scope::User(_) => bad("This board belongs to one person. Move it to a team first."),
        }
    }

    /// The role of members of the team without their own role. None is no access.
    pub async fn set_team_role(&self, board: i64, role: Option<Role>) -> Result<()> {
        self.require_team_board(board).await?;
        if role == Some(Role::Admin) {
            return bad("Name the administrators of a board one by one");
        }
        self.touch_users(self.people_of(board).await?);
        self.write(sql!("UPDATE board SET team_role = ? WHERE id = ?", role.map_or(0, |role| role as i64), board));
        self.forget_cards(None);
        self.log_board(Some(board), "access_changed", json!({ "team_role": role }));
        self.touch_scope(board).await
    }

    async fn touch_scope(&self, board: i64) -> Result<()> {
        match self.scope(Some(board)).await? {
            Scope::Team(team) => self.touch_team(team).await,
            Scope::User(user) => {
                self.touch_users([user]);
                Ok(())
            }
        }
    }

    /// Gives a person an own role on a board of a team. The person can be a guest.
    pub async fn set_board_member(&self, board: i64, user: i64, role: Role) -> Result<()> {
        self.require_team_board(board).await?;
        let query = "SELECT id FROM user WHERE id = ? AND disabled_at IS NULL";
        self.db.one::<Id>(sql!(query, user)).await?;
        let person = self.person(user).await?;
        self.write(sql!(
            "INSERT INTO board_member (board_id, user_id, role) VALUES (?, ?, ?)
             ON CONFLICT DO UPDATE SET role = excluded.role",
            board,
            user,
            role as i64
        ));
        self.touch_users([user]);
        if !self.people_of(board).await?.contains(&user) {
            self.notify(vec![user], Notice::Added, About { board: Some(board), ..About::default() }, json!({}));
        }
        self.log_board(Some(board), "member_changed", json!({ "name": person.name, "role": role }));
        Ok(())
    }

    /// Takes the own role of a person away. Members of the team then have the usual one. Guests can also leave.
    pub async fn remove_board_member(&self, board: i64, user: i64) -> Result<()> {
        if self.actor.id() != Some(user) {
            self.require_team_board(board).await?;
        }
        self.require(Some(board), Role::Viewer).await?;
        let person = self.person(user).await?;
        self.write(sql!("DELETE FROM board_member WHERE board_id = ? AND user_id = ?", board, user));
        self.forget_cards(Some(user));
        self.touch_users([user]);
        self.log_board(Some(board), "member_removed", json!({ "name": person.name }));
        Ok(())
    }

    pub async fn set_public(&self, board: i64, patch: &PublicPatch) -> Result<()> {
        self.require(Some(board), Role::Admin).await?;
        let old = self.public(board).await?;
        let on = patch.on.unwrap_or(old.key.is_some());
        if on && old.key.is_none() && !self.settings().await?.public_boards {
            return Err(Error::Forbidden("The administrators of the site do not allow public boards"));
        }
        let key = match old.key {
            _ if !on => None,
            Some(key) if !patch.new_key => Some(key),
            _ => Some(secret::random()),
        };
        if on != self.public(board).await?.key.is_some() {
            self.log_board(Some(board), if on { "published" } else { "unpublished" }, json!({}));
        }
        self.write(sql!(
            "UPDATE board SET public_key = ?, public_files = ?, public_comments = ?, public_people = ?,
             public_history = ? WHERE id = ?",
            key,
            patch.files.unwrap_or(old.files),
            patch.comments.unwrap_or(old.comments),
            patch.people.unwrap_or(old.people),
            patch.history.unwrap_or(old.history),
            board
        ));
        self.touch_board(Some(board));
        Ok(())
    }

    /// Moves a board to a team, or to the own boards without one. Its labels go with it.
    pub async fn give_board(&self, board: i64, team: Option<i64>) -> Result<()> {
        self.require(Some(board), Role::Admin).await?;
        let me = self.me()?;
        // An administrator of only this board cannot take it away from the team.
        if let Scope::Team(old) = self.scope(Some(board)).await? {
            self.require_team(old, true).await?;
        }
        let scope = match team {
            Some(team) => {
                self.require_team(team, false).await?;
                Scope::Team(team)
            }
            None => Scope::User(me),
        };
        if scope == self.scope(Some(board)).await? {
            return Ok(());
        }
        self.touch_users(self.people_of(board).await?);
        let (owner, team) = scope.columns();
        self.write(sql!("UPDATE board SET owner_id = ?, team_id = ?, team_role = 3 WHERE id = ?", owner, team, board));
        self.write(sql!("DELETE FROM board_member WHERE board_id = ?", board));
        if let Some(team) = team {
            self.write(sql!(
                "INSERT INTO board_member (board_id, user_id, role) SELECT ?, user_id, 4 FROM team_member
                 WHERE team_id = ? AND user_id = ? AND NOT admin",
                board,
                team,
                me
            ));
            self.touch_team(team).await?;
        }
        let query = "SELECT c.id FROM card c JOIN list ON list.id = c.list_id WHERE list.board_id = ?";
        let cards: Vec<i64> = self.db.all::<Id>(sql!(query, board)).await?.into_iter().map(|row| row.id).collect();
        self.adapt_cards(&cards, Some(board), scope).await?;
        self.adapt_rules(board, scope);
        self.pending().change.cards.extend(cards);
        self.touch_board(None);
        self.log_board(Some(board), "board_moved", json!({}));
        Ok(())
    }

    // ---- Invitations

    async fn require_inviter(&self, team: Option<i64>, board: Option<i64>) -> Result<()> {
        match (team, board) {
            (Some(_), Some(_)) => bad("An invitation leads to a team or to a board, not to both"),
            (Some(team), None) => self.require_team(team, true).await,
            (None, Some(board)) => self.require_team_board(board).await.map(drop),
            (None, None) => self.require_site_admin().await,
        }
    }

    /// Returns the ID of the invitation. The caller makes the secret, because this can run several times.
    pub async fn create_invitation(&self, new: &NewInvitation, token: &str) -> Result<i64> {
        self.require_inviter(new.team_id, new.board_id).await?;
        if let Some(email) = &new.email
            && !is_address(email)
        {
            return bad("This is not an email address");
        }
        // The mails go to strangers.
        let recent = "SELECT count(*) AS id FROM invitation WHERE created_by = ? AND email IS NOT NULL
            AND created_at > unixepoch() - 86400";
        if new.email.is_some() && self.db.one::<Id>(sql!(recent, self.me()?)).await?.id >= 50 {
            return bad(
                "You sent 50 invitations today. Make one without an email address, and send the link yourself.",
            );
        }
        let id = self.next_id("invitation").await?;
        self.write(sql!(
            "INSERT INTO invitation (id, hash, created_by, email, team_id, board_id, role, expires_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, unixepoch() + ?)",
            id,
            secret::hash(token),
            self.me()?,
            new.email,
            new.team_id,
            new.board_id,
            new.role.unwrap_or(Role::Editor) as i64,
            INVITATION_SECONDS
        ));
        self.touch_board(None);
        Ok(id)
    }

    /// The invitations to a team, to a board, or to the site.
    pub async fn invitations(&self, team: Option<i64>, board: Option<i64>) -> Result<Vec<Invitation>> {
        self.require_inviter(team, board).await?;
        let query = format!("{INVITATION} AND i.team_id IS ? AND i.board_id IS ? ORDER BY i.id DESC");
        self.db.all(sql!(query, team, board)).await
    }

    pub async fn invitation(&self, id: i64) -> Result<Invitation> {
        let found: Invitation = self.db.one(sql!(format!("{INVITATION} AND i.id = ?"), id)).await?;
        match self.require_inviter(found.team_id, found.board_id).await {
            Ok(()) => Ok(found),
            Err(Error::Internal(error)) => Err(Error::Internal(error)),
            Err(_) => Err(Error::NotFound),
        }
    }

    /// Makes a new link for an invitation, and the old one ends.
    pub async fn renew_invitation(&self, id: i64, token: &str) -> Result<()> {
        self.invitation(id).await?;
        let update = "UPDATE invitation SET hash = ?, expires_at = unixepoch() + ? WHERE id = ?";
        self.write(sql!(update, secret::hash(token), INVITATION_SECONDS, id));
        self.touch_board(None);
        Ok(())
    }

    pub async fn delete_invitation(&self, id: i64) -> Result<()> {
        self.invitation(id).await?;
        self.end_invitation(id);
        self.touch_board(None);
        Ok(())
    }

    /// The invitation of a link, if the person who made it can still invite people there.
    pub async fn open_invitation(&self, hash: &str) -> Result<Invitation> {
        let found: Invitation = self.db.one(sql!(format!("{INVITATION} AND i.hash = ?"), hash)).await?;
        let inviter = Store::new(self.db.clone(), Actor::user(found.created_by));
        match inviter.require_inviter(found.team_id, found.board_id).await {
            Ok(()) => Ok(found),
            Err(Error::Internal(error)) => Err(Error::Internal(error)),
            Err(_) => Err(Error::NotFound),
        }
    }

    /// Creates the account of a new person with an invitation.
    pub async fn join(&self, identity: &Identity, hash: &str) -> Result<i64> {
        let invitation = self.open_invitation(hash).await?;
        if self.settings().await?.only_admins_invite {
            let inviter = Store::new(self.db.clone(), Actor::user(invitation.created_by));
            if !inviter.user().await?.admin {
                return Err(Error::Forbidden("Only administrators of the site can invite new people"));
            }
        }
        let id = self.add_user(identity, false).await?;
        self.use_invitation(&invitation, id).await?;
        Ok(id)
    }

    /// Takes an invitation for the person who is signed in.
    pub async fn accept(&self, hash: &str) -> Result<Invitation> {
        let invitation = self.open_invitation(hash).await?;
        self.use_invitation(&invitation, self.me()?).await?;
        Ok(invitation)
    }

    /// An invitation never makes a role weaker.
    async fn use_invitation(&self, invitation: &Invitation, user: i64) -> Result<()> {
        let &Invitation { id, team_id, board_id, role, created_by, .. } = invitation;
        if let Some(team) = team_id {
            self.write(sql!(
                "INSERT INTO team_member (team_id, user_id, admin) VALUES (?, ?, ?)
                 ON CONFLICT DO UPDATE SET admin = max(admin, excluded.admin)",
                team,
                user,
                role == Role::Admin
            ));
            self.touch_team(team).await?;
        }
        if let Some(board) = board_id {
            self.write(sql!(
                "INSERT INTO board_member (board_id, user_id, role) SELECT ?1, ?2, ?3
                 WHERE NOT EXISTS (SELECT 1 FROM board_access WHERE board_id = ?1 AND user_id = ?2 AND role >= ?3)
                 ON CONFLICT DO UPDATE SET role = excluded.role",
                board,
                user,
                role as i64
            ));
            self.pending().change.boards.insert(board);
        }
        self.end_invitation(id);
        self.touch_users([user, created_by]);
        Ok(())
    }

    /// The row stays for one day, because the number of invitations has a limit.
    fn end_invitation(&self, id: i64) {
        self.write(sql!("UPDATE invitation SET expires_at = 0 WHERE id = ?", id));
    }
}

/// For a query with the team `t`.
const ACTIVE_ADMIN: &str = "SELECT 1 FROM team_member m JOIN user u ON u.id = m.user_id
  WHERE m.team_id = t.id AND m.admin AND u.disabled_at IS NULL";

/// Good enough to refuse mistakes. Only a mail shows whether an address works.
pub fn is_address(text: &str) -> bool {
    let Some((name, domain)) = text.split_once('@') else { return false };
    let plain = |part: &str| {
        !part.is_empty() && !part.contains(|c: char| c.is_whitespace() || c.is_control() || "<>,;\"@".contains(c))
    };
    text.len() <= 254 && plain(name) && plain(domain) && domain.contains('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_are_simple() {
        let of = |username: &str, name: &str| {
            Identity { username: Some(username.into()), name: Some(name.into()), ..Default::default() }.handle()
        };
        assert_eq!(of("Anna.K", ""), "anna.k");
        assert_eq!(of("anna@example.com", ""), "anna");
        assert_eq!(of("-a_b-", ""), "a_b");
        assert_eq!(of("Егор", "Egor T"), "egor.t");
        assert_eq!(of("Егор", "Егор"), "user");
    }

    #[test]
    fn addresses_cannot_contain_other_headers() {
        assert!(is_address("a.b+c@example.com"));
        for wrong in ["a", "a@b", "a@b.c\nBcc: d@e.f", "a@b@c.d", "<a@b.c>", "a b@c.d"] {
            assert!(!is_address(wrong), "{wrong}");
        }
    }
}
