package dev.cofob.cfbrello.data

import dev.cofob.design.CfHue
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNamingStrategy

/** The format of the server. */
@OptIn(ExperimentalSerializationApi::class)
val json = Json {
    ignoreUnknownKeys = true
    coerceInputValues = true
    explicitNulls = false
    encodeDefaults = true
    namingStrategy = JsonNamingStrategy.SnakeCase
}

/** The only list without a board. */
const val INBOX = 1L

@Serializable
enum class Tone(val hue: CfHue) {
    @SerialName("gray") Gray(CfHue.Gray),
    @SerialName("red") Red(CfHue.Red),
    @SerialName("orange") Orange(CfHue.Orange),
    @SerialName("yellow") Yellow(CfHue.Yellow),
    @SerialName("green") Green(CfHue.Green),
    @SerialName("teal") Teal(CfHue.Teal),
    @SerialName("blue") Blue(CfHue.Blue),
    @SerialName("purple") Purple(CfHue.Purple),
    @SerialName("pink") Pink(CfHue.Pink),
}

/** How the color of a board fills its background. */
@Serializable
enum class Look {
    @SerialName("soft") Soft,
    @SerialName("plain") Plain,
    @SerialName("vivid") Vivid,
    @SerialName("mesh") Mesh,
    @SerialName("dots") Dots,
    @SerialName("grid") Grid,
    @SerialName("stripes") Stripes,
}

/** What a list does with the state of a card that comes into it. */
@Serializable
enum class Mark {
    @SerialName("keep") Keep,
    @SerialName("done") Done,
    @SerialName("open") Open,
}

/** What a person can do on a board. Each role includes the ones before it. */
@Serializable
enum class Role(val label: String) {
    @SerialName("viewer") Viewer("Viewer"),
    @SerialName("commenter") Commenter("Commenter"),
    @SerialName("editor") Editor("Editor"),
    @SerialName("admin") Admin("Administrator"),
}

/** @property handle the name for mentions, without the `@`. */
@Serializable
data class Person(val id: Long, val name: String, val handle: String = "")

/** The person who is signed in. */
@Serializable
data class User(
    val id: Long,
    val name: String,
    val handle: String = "",
    val email: String? = null,
    /** Administrators of the site decide who can use it. */
    val admin: Boolean = false,
    val timeZone: String? = null,
) {
    val person get() = Person(id, name, handle)
}

@Serializable
data class Member(val id: Long, val name: String, val handle: String = "", val admin: Boolean = false) {
    val person get() = Person(id, name, handle)
}

@Serializable
data class Team(
    val id: Long,
    val name: String,
    val color: Tone = Tone.Blue,
    val timeZone: String? = null,
    val weekStart: Int? = null,
    /** This person can change the team. */
    val admin: Boolean = false,
    val members: List<Member> = emptyList(),
)

/** The people who see a board of a team. */
@Serializable
data class BoardPeople(val boardId: Long, val userIds: List<Long>)

@Serializable
data class Board(
    val id: Long,
    val name: String,
    val color: Tone,
    val starred: Boolean = false,
    val archived: Boolean = false,
    val cards: Int = 0,
    val style: Look = Look.Soft,
    val imageId: Long? = null,
    val dim: Int = 0,
    /** Null for a board of one person. */
    val teamId: Long? = null,
    val team: String? = null,
    /** Older servers have only one person, who can do everything. */
    val role: Role = Role.Admin,
    val public: Boolean = false,
)

/** The order in which a list shows its cards. */
@Serializable
enum class Sort(val label: String) {
    @SerialName("manual") Manual("By hand"),
    @SerialName("oldest") Oldest("Oldest first"),
    @SerialName("newest") Newest("Newest first"),
    @SerialName("due") Due("By due date"),
}

/** Which dated cards of the board a list takes. */
@Serializable
enum class Takes(val label: String) {
    @SerialName("none") None("No"),
    @SerialName("today") Today("Today"),
    @SerialName("week") Week("This week"),
    @SerialName("later") Later("Later"),
}

/** A list with the order of its cards. */
@Serializable
data class CardList(
    val id: Long,
    val boardId: Long? = null,
    val name: String,
    val color: Tone = Tone.Gray,
    val archived: Boolean = false,
    val markCards: Mark = Mark.Keep,
    val addLabelId: Long? = null,
    val collectsDone: Boolean = false,
    val archiveAfterDays: Int? = null,
    val sortCards: Sort = Sort.Manual,
    val takesDue: Takes = Takes.None,
    val cardIds: List<Long> = emptyList(),
)

@Serializable
data class Label(val id: Long, val name: String, val color: Tone, val teamId: Long? = null)

@Serializable
data class Card(
    val id: Long,
    val listId: Long,
    val title: String,
    /** Local date, or local date and time. */
    val due: String? = null,
    val done: Boolean = false,
    val archived: Boolean = false,
    val labels: List<Label> = emptyList(),
    val cover: Long? = null,
    val description: String = "",
    val createdAt: String = "",
    val updatedAt: String = "",
    val checklists: List<Checklist> = emptyList(),
    val files: List<Attachment> = emptyList(),
    val discussion: List<Comment> = emptyList(),
    /** Only the answer for one card has it. */
    val history: List<Activity> = emptyList(),
    /** Only the answer for one card has it. It also has cards of the archive. */
    val mentionedIn: List<Card> = emptyList(),
    /** Only cards of the archive have the names of their places. */
    val list: String = "",
    val boardId: Long? = null,
    val board: String? = null,
    /** When the work starts, in the format of [due]. */
    val start: String? = null,
    /** The event in Google Calendar that decides about the title and the dates. */
    val eventUrl: String? = null,
    val repeats: Boolean = false,
    /** An event from the calendar of any person decides about the title and the dates. */
    val fromEvent: Boolean = false,
    val assignees: List<Person> = emptyList(),
    /** This person gets a notification about each new comment. */
    val watching: Boolean = false,
    /** Only the answer for one card has it. */
    val role: Role? = null,
) {
    val isLocked get() = fromEvent || eventUrl != null
}

@Serializable
data class Checklist(val id: Long, val name: String, val items: List<ChecklistItem> = emptyList())

@Serializable
data class ChecklistItem(val id: Long? = null, val text: String, val done: Boolean = false)

@Serializable
data class Attachment(
    val id: Long,
    val cardId: Long,
    val name: String,
    val mime: String,
    val size: Long,
    val createdAt: String = "",
    /** The comment with this file. Null for a file of the card itself. */
    val commentId: Long? = null,
) {
    val isPicture get() = mime in PICTURES
}

private val PICTURES = setOf("image/png", "image/jpeg", "image/gif", "image/webp", "image/avif")

@Serializable
data class Comment(
    val id: Long,
    val body: String,
    val actor: String = "ui",
    val createdAt: String,
    val editedAt: String? = null,
    /** The person, also if an agent wrote it. */
    val author: Person? = null,
)

@Serializable
data class Activity(
    val id: Long,
    val actor: String,
    val kind: String,
    val data: Map<String, String?> = emptyMap(),
    val createdAt: String,
    val author: Person? = null,
)

@Serializable
enum class Density { @SerialName("compact") Compact, @SerialName("comfortable") Comfortable, @SerialName("dense") Dense }

@Serializable
enum class Corners { @SerialName("normal") Normal, @SerialName("square") Square, @SerialName("round") Round }

@Serializable
enum class ListWidth(val dp: Int) { @SerialName("normal") Normal(288), @SerialName("narrow") Narrow(240), @SerialName("wide") Wide(368) }

@Serializable
enum class ListSurface { @SerialName("solid") Solid, @SerialName("glass") Glass }

@Serializable
enum class Clock { @SerialName("auto") Auto, @SerialName("h12") H12, @SerialName("h24") H24 }

@Serializable
enum class StartPage { @SerialName("boards") Boards, @SerialName("last") Last, @SerialName("inbox") Inbox, @SerialName("planner") Planner }

@Serializable
data class Preferences(
    val accent: Tone? = null,
    val density: Density = Density.Compact,
    val corners: Corners = Corners.Normal,
    val listWidth: ListWidth = ListWidth.Normal,
    val listSurface: ListSurface = ListSurface.Solid,
    val hideCovers: Boolean = false,
    val hideDone: Boolean = false,
    val still: Boolean = false,
    /** 0 is Sunday. Null follows the region of the device. */
    val weekStart: Int? = null,
    val clock: Clock = Clock.Auto,
    val startPage: StartPage = StartPage.Boards,
)

/** The answer of `/api/sync`. */
@Serializable
data class SyncAnswer(
    val revision: Long,
    val full: Boolean,
    val maxUpload: Long,
    val mcpUrl: String,
    val preferences: Preferences,
    val boards: List<Board>,
    val lists: List<CardList>,
    val labels: List<Label>,
    val cards: List<Card>,
    /** Null on a server from the time of one person. */
    val user: User? = null,
    val teams: List<Team> = emptyList(),
    val people: List<Person> = emptyList(),
    val members: List<BoardPeople> = emptyList(),
    val unread: Long = 0,
    val mail: Boolean = false,
    val publicBoards: Boolean = true,
)

@Serializable
data class BoardMember(
    val id: Long,
    val name: String,
    val handle: String = "",
    val role: Role,
    /** The role comes from the team and not from the board. */
    val fromTeam: Boolean = false,
    val guest: Boolean = false,
) {
    val person get() = Person(id, name, handle)
}

/** @property key the secret part of the address. Empty if the board is public, but this person cannot change it. */
@Serializable
data class PublicAccess(
    val key: String? = null,
    val files: Boolean = true,
    val comments: Boolean = false,
    val people: Boolean = false,
    val history: Boolean = false,
)

/** @property teamRole null is no access for members of the team without their own role. */
@Serializable
data class Access(val teamRole: Role? = null, val members: List<BoardMember> = emptyList(), val public: PublicAccess = PublicAccess())

/** @property url only the answer to a new invitation has it. */
@Serializable
data class Invitation(
    val id: Long,
    val by: String = "",
    val email: String? = null,
    val role: Role = Role.Editor,
    val expiresAt: Long = 0,
    val url: String = "",
    val mailed: Boolean = false,
)

/** A person for the administrators of the site. */
@Serializable
data class Account(
    val id: Long,
    val name: String,
    val handle: String = "",
    val email: String? = null,
    val admin: Boolean = false,
    val disabled: Boolean = false,
    /** The owner of the site. Nobody can take the access away. */
    val fixed: Boolean = false,
) {
    val person get() = Person(id, name, handle)
}

@Serializable
data class SiteSettings(val onlyAdminsInvite: Boolean = false, val publicBoards: Boolean = true)

/** Which notifications also come as a mail. */
@Serializable
data class MailChoice(
    val assigned: Boolean = true,
    val mentioned: Boolean = true,
    val commented: Boolean = true,
    val due: Boolean = true,
    val added: Boolean = true,
)

@Serializable
enum class Notice {
    @SerialName("assigned") Assigned,
    @SerialName("mentioned") Mentioned,
    @SerialName("commented") Commented,
    @SerialName("due") Due,
    @SerialName("added") Added,
}

@Serializable
data class Notification(
    val id: Long,
    val kind: Notice,
    val actor: String,
    val author: Person? = null,
    val cardId: Long? = null,
    val card: String? = null,
    val boardId: Long? = null,
    val board: String? = null,
    val teamId: Long? = null,
    val team: String? = null,
    val text: String? = null,
    val due: String? = null,
    val createdAt: String,
    val read: Boolean = false,
)

@Serializable
data class Notifications(val notifications: List<Notification> = emptyList(), val unread: Long = 0, val more: Boolean = false)

@Serializable
data class Teams(val teams: List<Team> = emptyList(), val lost: List<Team> = emptyList())

@Serializable
data class Archive(val boards: List<Board> = emptyList(), val lists: List<CardList> = emptyList(), val cards: List<Card> = emptyList())

@Serializable
data class Connection(
    val id: Long,
    val client: String,
    val write: Boolean = false,
    val app: Boolean = false,
    val createdAt: Long,
    val lastUsedAt: Long? = null,
)

@Serializable
data class GoogleStatus(
    val available: Boolean = false,
    val connected: Boolean = false,
    val calendars: List<GoogleCalendar> = emptyList(),
    val syncedAt: Long = 0,
    val error: String? = null,
)

@Serializable
data class GoogleCalendar(
    val id: String,
    val name: String,
    val shown: Boolean,
    /** The board on which the events become cards. */
    val boardId: Long? = null,
    val labelId: Long? = null,
)

/** The choice of the calendars whose events become cards. */
@Serializable
data class CalendarImports(val imports: List<CalendarImport>)

@Serializable
data class CalendarImport(val id: String, val boardId: Long, val labelId: Long?)

@Serializable
data class GoogleEvent(val id: String, val title: String, val start: String, val lastDay: String, val url: String = "")

@Serializable
data class Picture(val id: Long, val name: String, val size: Long = 0)
