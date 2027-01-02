package dev.cofob.cfbrello.ui

import android.content.Context
import android.content.Intent
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.Access
import dev.cofob.cfbrello.data.Api
import dev.cofob.cfbrello.data.Board
import dev.cofob.cfbrello.data.BoardMember
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CardPatch
import dev.cofob.cfbrello.data.Invitation
import dev.cofob.cfbrello.data.Member
import dev.cofob.cfbrello.data.Person
import dev.cofob.cfbrello.data.Role
import dev.cofob.cfbrello.data.Team
import dev.cofob.cfbrello.data.Tone
import dev.cofob.cfbrello.data.json
import dev.cofob.design.CfAlert
import dev.cofob.design.CfAvatar
import dev.cofob.design.CfButton
import dev.cofob.design.CfButtonVariant
import dev.cofob.design.CfCheckbox
import dev.cofob.design.CfCopyButton
import dev.cofob.design.CfDialog
import dev.cofob.design.CfDrawer
import dev.cofob.design.CfHeading
import dev.cofob.design.CfHeadingSize
import dev.cofob.design.CfIconButton
import dev.cofob.design.CfIconButtonSize
import dev.cofob.design.CfOption
import dev.cofob.design.CfSelect
import dev.cofob.design.CfSize
import dev.cofob.design.CfSpinner
import dev.cofob.design.CfSwitch
import dev.cofob.design.CfTextField
import dev.cofob.design.CfTone
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme
import java.time.DayOfWeek
import java.time.ZoneId
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.encodeToJsonElement

/** The people of a card or a board, as small pictures with their first letters. */
@Composable
fun People(people: List<Person>, modifier: Modifier = Modifier, max: Int = 3) {
    val names = people.joinToString { it.name }
    Row(
        modifier.clearAndSetSemantics { contentDescription = names },
        Arrangement.spacedBy((-4).dp),
        Alignment.CenterVertically,
    ) {
        people.take(max).forEach { person ->
            CfAvatar(person.name, Modifier.border(1.5.dp, CofobTheme.colors.surfaceRaised, CircleShape), contentDescription = null, size = CfSize.Sm)
        }
        if (people.size > max) Text("+${people.size - max}", Modifier.padding(start = 8.dp), CofobTheme.colors.textMuted, style = CfTypography.textXs)
    }
}

/** A person in a list, and what one can do with them. */
@Composable
fun PersonRow(person: Person, note: String? = null, actions: @Composable RowScope.() -> Unit = {}) {
    val me = LocalState.current.user?.id == person.id
    val metrics = CofobTheme.metrics
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(metrics.space2), Alignment.CenterVertically) {
        CfAvatar(person.name, contentDescription = null, size = CfSize.Sm)
        Column(Modifier.weight(1f)) {
            Text(if (me) "${person.name} (you)" else person.name, color = CofobTheme.colors.textStrong, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(listOfNotNull("@${person.handle}", note).joinToString(), color = CofobTheme.colors.textMuted, style = CfTypography.textSm)
        }
        actions()
    }
}

@Composable
fun AssigneeDrawer(card: Card, onDismiss: () -> Unit) {
    val model = LocalModel.current
    val state = LocalState.current
    val chosen = card.assignees.map { it.id }
    CfDrawer(onDismiss, "People", footer = { CfButton(onDismiss) { Text("Done") } }) {
        Column(verticalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space2)) {
            state.peopleOf(state.boardOf(card)).forEach { person ->
                val on = person.id in chosen
                CfCheckbox(
                    on,
                    { model.update(card, CardPatch(assigneeIds = if (on) chosen - person.id else chosen + person.id)) },
                    if (person.id == state.user?.id) "${person.name} (you)" else person.name,
                    Modifier.fillMaxWidth(),
                    description = "@${person.handle}",
                )
            }
        }
    }
}

private val ROLES = Role.entries.map { CfOption(it, it.label) }

internal fun share(context: Context, url: String) {
    val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
    context.startActivity(Intent.createChooser(intent, null))
}

/** A secret address, which other apps can get. */
@Composable
private fun Address(url: String) {
    val context = LocalContext.current
    Column(verticalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space2)) {
        SelectionContainer { Text(url, style = LocalTextStyle.current.merge(CfTypography.code)) }
        Row(horizontalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space2)) {
            CfCopyButton(url, size = CfSize.Sm, copyLabel = "Copy the link")
            CfButton({ share(context, url) }, variant = CfButtonVariant.Secondary, size = CfSize.Sm, leading = { Glyph(R.drawable.ic_share_2, 15.dp) }) { Text("Share") }
        }
    }
}

/** Makes a link to a team, a board, or the site. The link always shows here, so it works without a mail. */
@Composable
fun InviteForm(team: Long? = null, board: Long? = null) {
    val model = LocalModel.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    val email = rememberTextFieldState()
    var role by remember { mutableStateOf(Role.Editor) }
    var made by remember { mutableStateOf<Invitation?>(null) }
    var waiting by remember { mutableStateOf(emptyList<Invitation>()) }
    val place = team?.let { "?team=$it" } ?: board?.let { "?board=$it" }.orEmpty()
    fun load() = model.online { waiting = it.get("/invitations$place") }
    LaunchedEffect(place) { load() }
    Column(verticalArrangement = Arrangement.spacedBy(metrics.space3)) {
        if (state.mail) CfTextField(email, Modifier.fillMaxWidth(), label = "Email (not required)", placeholder = "anna@example.com")
        if (team != null) {
            CfSelect(listOf(CfOption(Role.Editor, "Member"), CfOption(Role.Admin, "Administrator")), role, { role = it }, Modifier.fillMaxWidth(), label = "Role")
        } else if (board != null) {
            CfSelect(ROLES, role, { role = it }, Modifier.fillMaxWidth(), label = "Role")
        }
        CfButton({
            val address = email.text.trim().toString()
            val body = buildJsonObject {
                put("team_id", team?.let { JsonPrimitive(it) } ?: JsonNull)
                put("board_id", board?.let { JsonPrimitive(it) } ?: JsonNull)
                put("role", json.encodeToJsonElement(role))
                if (address.isNotEmpty()) put("email", JsonPrimitive(address))
            }
            model.online {
                made = it.post("/invitations", body)
                email.clearText()
                load()
            }
        }, variant = CfButtonVariant.Secondary) { Text(if (email.text.isBlank()) "Make a link" else "Send an invitation") }
        made?.let { invitation ->
            val title = when {
                invitation.mailed -> "The mail to ${invitation.email} is on its way"
                invitation.email != null -> "The mail did not go out, but the link works"
                else -> "Send this link"
            }
            CfAlert(title = title, tone = CfTone.Success) {
                Address(invitation.url)
                Text("It works one time, for 7 days. You see it only now.", style = CfTypography.textSm)
            }
        }
        waiting.forEach { invitation ->
            key(invitation.id) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(invitation.email ?: "A link", color = CofobTheme.colors.textStrong)
                        Text("From ${invitation.by}, until ${day(invitation.expiresAt)}", color = CofobTheme.colors.textMuted, style = CfTypography.textSm)
                    }
                    CfButton({
                        model.online { made = it.post("/invitations/${invitation.id}/link", JsonObject(emptyMap())) }
                    }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) { Text("New link") }
                    Trash("Delete the invitation") {
                        model.online {
                            it.delete("/invitations/${invitation.id}")
                            if (made?.id == invitation.id) made = null
                            load()
                        }
                    }
                }
            }
        }
    }
}

/** A field for the name of somebody with an account. */
@Composable
private fun AddPerson(label: String, onAdd: (String) -> Unit) {
    val name = rememberTextFieldState()
    Row(horizontalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space2), verticalAlignment = Alignment.Bottom) {
        CfTextField(name, Modifier.weight(1f), label = label, placeholder = "@name")
        CfButton({
            val text = name.text.trim().toString()
            if (text.isNotEmpty()) onAdd(text)
            name.clearText()
        }, variant = CfButtonVariant.Secondary) { Text("Add") }
    }
}

@Composable
private fun Part(title: String, content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(CofobTheme.metrics.space3)) {
        CfHeading(title, level = 2, size = CfHeadingSize.Sm)
        content()
    }

@Composable
private fun Muted(text: String) = Text(text, color = CofobTheme.colors.textMuted, style = CfTypography.textSm)

/** Who sees a board: the team, single people, and with a link everybody. It works only with a connection. */
@Composable
fun ShareDialog(board: Board, onDismiss: () -> Unit) {
    val model = LocalModel.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    var access by remember { mutableStateOf<Access?>(null) }
    /** Runs a change and then shows the newest state. */
    fun change(request: suspend (Api) -> Unit) = model.online {
        try {
            request(it)
        } finally {
            access = it.get("/boards/${board.id}/access")
            model.app.synchronize()
        }
    }
    LaunchedEffect(board.id, board.teamId) { model.online { access = it.get("/boards/${board.id}/access") } }
    CfDialog(onDismiss, "Share \"${board.name}\"", fullScreenOnPhone = true, footer = { CfButton(onDismiss) { Text("Done") } }) {
        val current = access
        if (board.id < 0) {
            Muted("The server does not have this board yet.")
        } else if (current == null) {
            CfSpinner()
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(metrics.space6)) {
                if (board.teamId == null) MoveToTeam(board, ::change)
                else BoardPeople(board, current, ::change, onDismiss)
                PublicLink(board, current, ::change)
                if (board.teamId != null && state.teams.any { it.id == board.teamId && it.admin }) {
                    CfButton({
                        model.ask("Make it your own board?", "Nobody else in the team will see it, and its cards lose their assignees.", "Take it out of the team") {
                            change { it.send<JsonObject, JsonObject>("PUT", "/boards/${board.id}/team", JsonObject(mapOf("team_id" to JsonNull))) }
                        }
                    }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) { Text("Take the board out of the team") }
                }
            }
        }
    }
}

@Composable
private fun MoveToTeam(board: Board, change: (suspend (Api) -> Unit) -> Unit) {
    val state = LocalState.current
    var target by remember { mutableStateOf<Long?>(null) }
    val name = rememberTextFieldState()
    Part("Work together") {
        Muted("Only you can see this board. Move it to a team to share it. Its labels go with it.")
        CfSelect(
            state.teams.map { CfOption(it.id, it.name) } + CfOption(NEW_TEAM, "A new team"),
            target,
            { target = it },
            Modifier.fillMaxWidth(),
            label = "Team",
            placeholder = "Choose a team",
        )
        if (target == NEW_TEAM) CfTextField(name, Modifier.fillMaxWidth(), label = "Name of the team", maxLength = 500)
        CfButton({
            val text = name.text.trim().toString()
            val chosen = target
            if (chosen != null) change { api ->
                val team = if (chosen == NEW_TEAM) api.createTeam(text, board.color) else chosen
                api.send<JsonObject, JsonObject>("PUT", "/boards/${board.id}/team", JsonObject(mapOf("team_id" to JsonPrimitive(team))))
            }
        }, enabled = target != null && (target != NEW_TEAM || name.text.isNotBlank())) { Text("Move the board") }
    }
}

private const val NEW_TEAM = 0L

/** Returns the ID. */
suspend fun Api.createTeam(name: String, color: Tone): Long {
    val body = buildJsonObject {
        put("name", JsonPrimitive(name))
        put("color", json.encodeToJsonElement(color))
        put("time_zone", JsonPrimitive(ZoneId.systemDefault().id))
    }
    return post<Team>("/teams", body).id
}

@Composable
private fun BoardPeople(board: Board, access: Access, change: (suspend (Api) -> Unit) -> Unit, onLeave: () -> Unit) {
    val state = LocalState.current
    val isAdmin = board.role == Role.Admin
    val team = state.teams.find { it.id == board.teamId }
    Part("People") {
        if (isAdmin) {
            CfSelect(
                listOf(CfOption("none", "No access")) + Role.entries.filter { it != Role.Admin }.map { CfOption(it.name.lowercase(), it.label) },
                access.teamRole?.name?.lowercase() ?: "none",
                { role -> change { it.send<_, JsonObject>("PATCH", "/boards/${board.id}/access", mapOf("team_role" to role)) } },
                Modifier.fillMaxWidth(),
                label = "Everybody in \"${board.team}\"",
            )
        }
        access.members.sortedByDescending { it.id == state.user?.id }.forEach { member ->
            key(member.id) { BoardPerson(board, member, access.teamRole, team, isAdmin, change, onLeave) }
        }
    }
    if (isAdmin) Part("Add a guest") {
        Muted("A guest sees only this board and not the team. Add somebody with an account, or invite a new person with a link.")
        AddPerson("Somebody with an account") { handle ->
            change { it.post<Unit>("/boards/${board.id}/members", JsonObject(mapOf("handle" to JsonPrimitive(handle), "role" to json.encodeToJsonElement(Role.Editor)))) }
        }
        InviteForm(board = board.id)
    }
}

@Composable
private fun BoardPerson(
    board: Board,
    member: BoardMember,
    teamRole: Role?,
    team: Team?,
    isAdmin: Boolean,
    change: (suspend (Api) -> Unit) -> Unit,
    onLeave: () -> Unit,
) {
    val model = LocalModel.current
    val me = member.id == LocalState.current.user?.id
    val teamAdmin = team?.members?.any { it.id == member.id && it.admin } == true
    val path = "/boards/${board.id}/members/${member.id}"
    PersonRow(member.person, if (member.guest) "Guest" else if (teamAdmin) "Administrator of the team" else null) {
        if (isAdmin && !teamAdmin && !me) {
            CfSelect(
                (if (member.guest) emptyList() else listOf(CfOption("team", "As the team (${teamRole?.label ?: "No access"})"))) + Role.entries.map { CfOption(it.name.lowercase(), it.label) },
                if (member.fromTeam) "team" else member.role.name.lowercase(),
                { role -> change { if (role == "team") it.delete(path) else it.send<_, Unit>("PUT", path, mapOf("role" to role)) } },
                Modifier.widthIn(max = 180.dp),
                size = CfSize.Sm,
            )
        } else {
            Muted(member.role.label)
        }
        if (member.guest && (isAdmin || me)) {
            CfIconButton({
                val title = if (me) "Leave \"${board.name}\"?" else "Remove ${member.name} from the board?"
                model.ask(title, if (me) "You need a new invitation to come back." else null, if (me) "Leave" else "Remove") {
                    if (me) {
                        onLeave()
                        model.nav.board = null
                        model.online { it.delete(path); model.app.synchronize() }
                    } else change { it.delete(path) }
                }
            }, if (me) "Leave the board" else "Remove ${member.name}", variant = CfButtonVariant.Ghost, size = CfIconButtonSize.Sm) {
                Glyph(if (me) R.drawable.ic_log_out else R.drawable.ic_x, 16.dp)
            }
        }
    }
}

@Composable
private fun PublicLink(board: Board, access: Access, change: (suspend (Api) -> Unit) -> Unit) {
    val model = LocalModel.current
    val state = LocalState.current
    val uris = LocalUriHandler.current
    val public = access.public
    val server = model.app.session.account.collectAsState().value?.server
    fun publish(field: String, value: Boolean) = change {
        it.send<_, JsonObject>("PATCH", "/boards/${board.id}/access", mapOf("public" to mapOf(field to value)))
    }
    Part("Public link") {
        if (board.role != Role.Admin) {
            Muted(if (public.key != null) "This board is public. Everybody with the link can read it." else "The board is not public.")
            return@Part
        }
        CfSwitch(
            public.key != null,
            { publish("on", it) },
            "Everybody with the link can read",
            enabled = state.publicBoards || public.key != null,
            description = if (state.publicBoards) "Without an account. Nobody can change anything there." else "The administrators of the site do not allow public boards.",
        )
        if (public.key.isNullOrEmpty() || server == null) return@Part
        val url = server.newBuilder().addPathSegment("p").addPathSegment(public.key).build().toString()
        Address(url)
        Row(horizontalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space2)) {
            CfButton({ uris.openUri(url) }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text("Open") }
            CfButton({
                model.ask("Make a new address?", "The old link stops to work for everybody.", "New address") { publish("new_key", true) }
            }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) { Text("New address") }
        }
        Muted("Lists, cards, descriptions, and checklists always show. Also show:")
        CfSwitch(public.files, { publish("files", it) }, "Attachments")
        CfSwitch(public.comments, { publish("comments", it) }, "Comments")
        CfSwitch(public.people, { publish("people", it) }, "Names of people")
        CfSwitch(public.history, { publish("history", it) }, "History")
    }
}

/** The members and the settings of a team. It works only with a connection. */
@Composable
fun TeamDialog(id: Long, onDismiss: () -> Unit) {
    val model = LocalModel.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    val team = state.teams.find { it.id == id }
    fun change(request: suspend (Api) -> Unit) = model.online {
        request(it)
        model.app.synchronize()
    }
    CfDialog(onDismiss, team?.name ?: "Team", fullScreenOnPhone = true, footer = { CfButton(onDismiss) { Text("Done") } }) {
        if (team == null) return@CfDialog Muted("You are not a member, or the team is deleted.")
        Column(verticalArrangement = Arrangement.spacedBy(metrics.space6)) {
            Part("Members") {
                team.members.sortedByDescending { it.id == state.user?.id }.forEach { key(it.id) { TeamMember(team, it, ::change, onDismiss) } }
            }
            if (team.admin) Part("Add people") {
                AddPerson("Somebody with an account") { handle ->
                    change { it.post<Unit>("/teams/$id/members", JsonObject(mapOf("handle" to JsonPrimitive(handle)))) }
                }
                InviteForm(team = id)
            }
            Part("Labels") {
                Muted("All boards of the team share them.")
                LabelEditor(id)
            }
            if (team.admin) TeamSettings(team, ::change, onDismiss)
        }
    }
}

@Composable
private fun TeamMember(team: Team, member: Member, change: (suspend (Api) -> Unit) -> Unit, onLeave: () -> Unit) {
    val model = LocalModel.current
    val me = member.id == LocalState.current.user?.id
    val path = "/teams/${team.id}/members/${member.id}"
    PersonRow(member.person) {
        if (team.admin) {
            CfSelect(
                listOf(CfOption(false, "Member"), CfOption(true, "Administrator")),
                member.admin,
                { admin -> change { it.send<_, Unit>("PUT", path, mapOf("admin" to admin)) } },
                Modifier.widthIn(max = 168.dp),
                size = CfSize.Sm,
            )
        } else {
            Muted(if (member.admin) "Administrator" else "Member")
        }
        if (team.admin || me) {
            CfIconButton({
                val title = if (me) "Leave \"${team.name}\"?" else "Remove ${member.name} from the team?"
                model.ask(title, "The boards of the team go away for this person, and their cards lose them as an assignee.", if (me) "Leave" else "Remove") {
                    change {
                        it.delete(path)
                        if (me) onLeave()
                    }
                }
            }, if (me) "Leave the team" else "Remove ${member.name}", variant = CfButtonVariant.Ghost, size = CfIconButtonSize.Sm) {
                Glyph(if (me) R.drawable.ic_log_out else R.drawable.ic_x, 16.dp)
            }
        }
    }
}

@Composable
private fun TeamSettings(team: Team, change: (suspend (Api) -> Unit) -> Unit, onDelete: () -> Unit) {
    val model = LocalModel.current
    var renaming by remember { mutableStateOf(false) }
    fun patch(body: JsonObject) = change { it.send<JsonObject, JsonObject>("PATCH", "/teams/${team.id}", body) }
    val zone = ZoneId.systemDefault().id
    Part("Settings") {
        CfButton({ renaming = true }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text("Rename the team") }
        ColorPicker(team.color, { patch(JsonObject(mapOf("color" to json.encodeToJsonElement(it)))) })
        CfSelect(
            listOfNotNull(team.timeZone ?: "UTC", zone, "UTC").distinct().map { CfOption(it, it) },
            team.timeZone ?: "UTC",
            { patch(JsonObject(mapOf("time_zone" to JsonPrimitive(it)))) },
            Modifier.fillMaxWidth(),
            label = "Time zone",
            hint = "For lists that take cards by their date. The browser has all zones.",
        )
        CfSelect(
            DayOfWeek.entries.map { CfOption(it.value % 7, it.name.lowercase().replaceFirstChar(Char::uppercase)) },
            team.weekStart ?: 1,
            { patch(JsonObject(mapOf("week_start" to JsonPrimitive(it)))) },
            Modifier.fillMaxWidth(),
            label = "The week starts on",
        )
        CfButton({
            model.ask("Delete the team \"${team.name}\"?", "Its labels are also deleted.", "Delete") {
                change {
                    it.delete("/teams/${team.id}")
                    onDelete()
                }
            }
        }, variant = CfButtonVariant.Danger, size = CfSize.Sm) { Text("Delete the team") }
    }
    if (renaming) NameDialog("Rename the team", team.name, { renaming = false }) { patch(JsonObject(mapOf("name" to JsonPrimitive(it)))) }
}

/** A heading above the boards of a team, which opens the team. */
@Composable
fun TeamHeading(team: Team, onNewBoard: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    val metrics = CofobTheme.metrics
    Row(Modifier.fillMaxWidth().padding(top = metrics.space2), Arrangement.spacedBy(metrics.space2), Alignment.CenterVertically) {
        Box(Modifier.weight(1f).clickable { open = true }.padding(vertical = metrics.space2)) { CfHeading(team.name, level = 2, size = CfHeadingSize.Sm, maxLines = 1) }
        CfButton({ open = true }, variant = CfButtonVariant.Ghost, size = CfSize.Sm, leading = { Glyph(R.drawable.ic_users, 16.dp) }) { Text("${team.members.size}") }
        CfIconButton(onNewBoard, "New board for ${team.name}", variant = CfButtonVariant.Ghost, size = CfIconButtonSize.Sm) { Glyph(R.drawable.ic_plus, 16.dp) }
    }
    if (open) TeamDialog(team.id) { open = false }
}
