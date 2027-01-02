package dev.cofob.cfbrello.ui

import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import dev.cofob.cfbrello.BuildConfig
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.Archive
import dev.cofob.cfbrello.data.CalendarImport
import dev.cofob.cfbrello.data.CalendarImports
import dev.cofob.cfbrello.data.Clock
import dev.cofob.cfbrello.data.Connection
import dev.cofob.cfbrello.data.Corners
import dev.cofob.cfbrello.data.CreateCard
import dev.cofob.cfbrello.data.CreateComment
import dev.cofob.cfbrello.data.CreateLabel
import dev.cofob.cfbrello.data.DeleteLabel
import dev.cofob.cfbrello.data.Density
import dev.cofob.cfbrello.data.GoogleStatus
import dev.cofob.cfbrello.data.Label
import dev.cofob.cfbrello.data.ListSurface
import dev.cofob.cfbrello.data.ListWidth
import dev.cofob.cfbrello.data.Op
import dev.cofob.cfbrello.data.Pending
import dev.cofob.cfbrello.data.Role
import dev.cofob.cfbrello.data.SetPreferences
import dev.cofob.cfbrello.data.StartPage
import dev.cofob.cfbrello.data.Tone
import dev.cofob.cfbrello.data.UpdateLabel
import dev.cofob.cfbrello.data.UploadFile
import dev.cofob.cfbrello.data.json
import dev.cofob.cfbrello.data.temporaryId
import dev.cofob.design.CfAlert
import dev.cofob.design.CfButton
import dev.cofob.design.CfButtonVariant
import dev.cofob.design.CfColorMode
import dev.cofob.design.CfCopyButton
import dev.cofob.design.CfDialog
import dev.cofob.design.CfHeading
import dev.cofob.design.CfHeadingSize
import dev.cofob.design.CfIconButton
import dev.cofob.design.CfIconButtonSize
import dev.cofob.design.CfOption
import dev.cofob.design.CfSegmentedControl
import dev.cofob.design.CfSelect
import dev.cofob.design.CfSize
import dev.cofob.design.CfSwitch
import dev.cofob.design.CfTab
import dev.cofob.design.CfTabs
import dev.cofob.design.CfTextField
import dev.cofob.design.CfTone
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.encodeToJsonElement

@Composable
fun SettingsPage() {
    var tab by rememberSaveable { mutableStateOf("appearance") }
    val metrics = CofobTheme.metrics
    Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        PageHeader("Settings")
        Column(Modifier.widthIn(max = 736.dp).fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = metrics.space4).padding(bottom = metrics.space10)) {
            CfTabs(
                listOfNotNull(
                    CfTab("appearance", "Appearance") { Appearance() },
                    CfTab("labels", "Labels") { LabelEditor(null) },
                    CfTab("notifications", "Notifications") { NoticeSettings() },
                    CfTab("connections", "Connections") { Connections() },
                    CfTab("archive", "Archive") { ArchiveList() },
                    if (LocalState.current.user?.admin == true) CfTab("people", "People") { Accounts() } else null,
                    CfTab("account", "Account") { AccountInfo() },
                ),
                tab,
                { tab = it },
                label = "Settings",
            )
        }
    }
}

@Composable
private fun Sections(content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(CofobTheme.metrics.space5), content = content)

@Composable
private fun Appearance() {
    val model = LocalModel.current
    val preferences = LocalState.current.preferences
    val settings by model.app.settings.values.collectAsState()
    fun set(name: String, value: JsonElement) {
        val change = SetPreferences(JsonObject(mapOf(name to value)))
        val own = settings.appearance
        if (own == null) model.perform(change) else model.app.settings.change { it.copy(appearance = change.applyTo(own)) }
    }
    Sections {
        CfSwitch(
            settings.appearance == null,
            // This device starts with what it shows now.
            { shared -> model.app.settings.change { it.copy(appearance = if (shared) null else preferences) } },
            "Same appearance on all devices",
            description = "When this is off, the changes on this tab stay on this device.",
        )
        Segments("Theme", listOf(CfColorMode.System to "System", CfColorMode.Light to "Light", CfColorMode.Dark to "Dark"), settings.colorMode) { mode ->
            model.app.settings.change { it.copy(colorMode = mode) }
        }
        Column {
            Text("Accent color", style = CfTypography.textSm)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    Modifier
                        .size(44.dp)
                        .clickable { set("accent", JsonNull) }
                        .semantics { contentDescription = "Default" }
                        .padding(6.dp)
                        .border(2.dp, if (preferences.accent == null) CofobTheme.colors.accent else CofobTheme.colors.border, CircleShape)
                        .padding(5.dp)
                        .background(CofobTheme.colors.surfaceMuted, CircleShape),
                )
                ColorPicker(preferences.accent, { set("accent", json.encodeToJsonElement(it)) })
            }
        }
        Segments("Density", listOf(Density.Dense to "Dense", Density.Compact to "Compact", Density.Comfortable to "Comfortable"), preferences.density) {
            set("density", json.encodeToJsonElement(it))
        }
        Segments("Corners", listOf(Corners.Square to "Square", Corners.Normal to "Normal", Corners.Round to "Round"), preferences.corners) {
            set("corners", json.encodeToJsonElement(it))
        }
        Segments("Width of lists", listOf(ListWidth.Narrow to "Narrow", ListWidth.Normal to "Normal", ListWidth.Wide to "Wide"), preferences.listWidth) {
            set("list_width", json.encodeToJsonElement(it))
        }
        Segments("Surface of lists", listOf(ListSurface.Solid to "Solid", ListSurface.Glass to "Glass"), preferences.listSurface) {
            set("list_surface", json.encodeToJsonElement(it))
        }
        CfSwitch(!preferences.hideCovers, { set("hide_covers", JsonPrimitive(!it)) }, "Show covers on cards")
        CfSwitch(!preferences.hideDone, { set("hide_done", JsonPrimitive(!it)) }, "Show done cards on boards")
        CfSwitch(!preferences.still, { set("still", JsonPrimitive(!it)) }, "Animations")
        CfSelect(
            listOf(CfOption(StartPage.Boards, "Boards"), CfOption(StartPage.Last, "Last board"), CfOption(StartPage.Inbox, "Inbox"), CfOption(StartPage.Planner, "Planner")),
            preferences.startPage,
            { set("start_page", json.encodeToJsonElement(it)) },
            Modifier.fillMaxWidth(),
            label = "First page",
        )
        CfSelect(
            listOf(CfOption(-1, "From the region"), CfOption(1, "Monday"), CfOption(6, "Saturday"), CfOption(0, "Sunday")),
            preferences.weekStart ?: -1,
            { set("week_start", if (it < 0) JsonNull else JsonPrimitive(it)) },
            Modifier.fillMaxWidth(),
            label = "First day of the week",
        )
        CfSelect(
            listOf(CfOption(Clock.Auto, "From the region"), CfOption(Clock.H24, "24 hours"), CfOption(Clock.H12, "12 hours")),
            preferences.clock,
            { set("clock", json.encodeToJsonElement(it)) },
            Modifier.fillMaxWidth(),
            label = "Time",
        )
    }
}

@Composable
private fun <T : Any> Segments(label: String, options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit) =
    CfSegmentedControl(options.map { (value, name) -> CfOption(value, name) }, selected, onSelect, label, Modifier.fillMaxWidth(), fullWidth = true)

/** The labels of a team, or without one those of this person. */
@Composable
internal fun LabelEditor(team: Long?) {
    val model = LocalModel.current
    val labels = LocalState.current.labels.filter { it.teamId == team }
    var editing by remember { mutableStateOf<Label?>(null) }
    Column(verticalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space1)) {
        labels.forEach { label ->
            key(label.id) {
                Entry({ LabelChip(label) }) {
                    CfButton({ editing = label }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) { Text("Edit") }
                    Trash("Delete ${label.name}") {
                        model.ask("Delete the label \"${label.name}\"?", "It goes away from all cards.", "Delete") { model.perform(DeleteLabel(label.id)) }
                    }
                }
            }
        }
        CfButton({ editing = Label(0, "", Tone.Blue) }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text("New label") }
    }
    editing?.let { label ->
        val name = rememberTextFieldState(label.name)
        var color by remember { mutableStateOf(label.color) }
        CfDialog({ editing = null }, if (label.id == 0L) "New label" else "Edit the label", size = CfSize.Sm, footer = {
            CfButton({ editing = null }, variant = CfButtonVariant.Secondary) { Text("Cancel") }
            CfButton({
                val text = name.text.trim().toString()
                if (text.isNotEmpty()) {
                    model.perform(if (label.id == 0L) CreateLabel(temporaryId(), text, color, team) else UpdateLabel(label.id, text, color))
                    editing = null
                }
            }) { Text("Save") }
        }) {
            Column(verticalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space4)) {
                CfTextField(name, Modifier.fillMaxWidth(), label = "Name", maxLength = 100)
                ColorPicker(color, { color = it })
            }
        }
    }
}

@Composable
internal fun Trash(label: String, onClick: () -> Unit) =
    CfIconButton(onClick, label, variant = CfButtonVariant.Ghost, size = CfIconButtonSize.Sm) { Glyph(R.drawable.ic_trash_2, 16.dp) }

@Composable
private fun Entry(content: @Composable () -> Unit, actions: @Composable () -> Unit) =
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { content() }
        actions()
    }

@Composable
private fun TwoLines(title: String, description: String) = Column {
    Text(title, color = CofobTheme.colors.textStrong)
    Text(description, color = CofobTheme.colors.textMuted, style = CfTypography.textSm)
}

private val DAY = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(Locale.ENGLISH)

internal fun day(seconds: Long) = DAY.format(Instant.ofEpochSecond(seconds).atZone(ZoneId.systemDefault()))

@Composable
private fun Connections() {
    val model = LocalModel.current
    val context = LocalContext.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    var connections by remember { mutableStateOf(emptyList<Connection>()) }
    var google by remember { mutableStateOf<GoogleStatus?>(null) }
    fun load() = model.online {
        connections = it.get("/connections")
        google = it.get("/google")
    }
    LaunchedEffect(Unit) { load() }
    Sections {
        Column(verticalArrangement = Arrangement.spacedBy(metrics.space2)) {
            CfHeading("Connect an assistant", level = 2, size = CfHeadingSize.Sm)
            Text("Add this address as an MCP server, for example as a custom connector in Claude. Then approve it in the browser. It gets your rights, and it cannot invite people or make boards public.")
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(metrics.space2)) {
                Text(state.mcpUrl, Modifier.weight(1f), style = LocalTextStyle.current.merge(CfTypography.code))
                CfCopyButton(state.mcpUrl, size = CfSize.Sm, iconOnly = true, copyLabel = "Copy the address")
            }
        }
        connections.forEach { connection ->
            key(connection.id) {
                val rights = if (connection.app) "Full access" else if (connection.write) "Reads and changes" else "Only reads"
                val used = connection.lastUsedAt?.let { "last used ${day(it)}" } ?: "never used"
                Entry({ TwoLines(connection.client, "$rights. Connected ${day(connection.createdAt)}, $used.") }) {
                    CfButton({
                        model.ask("Disconnect ${connection.client}?", null, "Disconnect") {
                            model.online { it.delete("/connections/${connection.id}"); load() }
                        }
                    }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text("Disconnect") }
                }
            }
        }
        google?.takeIf { it.available }?.let { status ->
            Column(verticalArrangement = Arrangement.spacedBy(metrics.space2)) {
                CfHeading("Google Calendar and Google Tasks", level = 2, size = CfHeadingSize.Sm)
                status.error?.let { CfAlert(tone = CfTone.Warning) { Text(it) } }
                Text(if (status.connected) "The planner can show your calendars, and their events can be cards on a board." else "Cards with a date go to your calendar and your tasks.")
                status.calendars.forEach { calendar ->
                    CfSwitch(calendar.shown, { show ->
                        val shown = status.calendars.filter { if (it.id == calendar.id) show else it.shown }.map { it.id }
                        google = status.copy(calendars = status.calendars.map { if (it.id == calendar.id) it.copy(shown = show) else it })
                        model.online { it.send<_, Unit>("PATCH", "/google", mapOf("calendars" to shown)) }
                    }, calendar.name)
                    fun choose(board: Long, label: Long) {
                        val calendars = status.calendars.map {
                            if (it.id == calendar.id) it.copy(boardId = board.takeIf { it != 0L }, labelId = label.takeIf { it != 0L && board != 0L }) else it
                        }
                        google = status.copy(calendars = calendars)
                        val imports = calendars.mapNotNull { own -> own.boardId?.let { CalendarImport(own.id, it, own.labelId) } }
                        model.online {
                            it.send<_, Unit>("PATCH", "/google", CalendarImports(imports))
                            it.post<JsonObject>("/google/sync", JsonObject(emptyMap()))
                        }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(metrics.space2)) {
                        CfSelect(
                            listOf(CfOption(0L, "No board")) + state.boards.filter { it.role >= Role.Editor }.map { CfOption(it.id, it.name) },
                            calendar.boardId ?: 0L,
                            { board ->
                                // Another team has other labels.
                                if (board != 0L || calendar.boardId == null) choose(board, calendar.labelId?.takeIf { label -> state.labelsFor(board).any { it.id == label } } ?: 0L)
                                else model.ask("Remove the cards of ${calendar.name}?", "The open cards of this calendar go to the archive. The events stay in Google.", "Remove") { choose(0L, 0L) }
                            },
                            Modifier.weight(1f),
                            label = "Cards on a board",
                        )
                        CfSelect(
                            listOf(CfOption(0L, "No label")) + state.labelsFor(calendar.boardId).map { CfOption(it.id, it.name) },
                            calendar.labelId ?: 0L,
                            { choose(calendar.boardId ?: 0L, it) },
                            Modifier.weight(1f),
                            label = "Label",
                            enabled = calendar.boardId != null,
                        )
                    }
                }
                // Google sends its answer to the browser, which has its own session.
                CfButton({
                    val page = model.app.session.account.value?.server?.resolve("/settings?tab=connections") ?: return@CfButton
                    CustomTabsIntent.Builder().build().launchUrl(context, page.toString().toUri())
                }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text(if (status.connected) "Change in the browser" else "Connect in the browser") }
            }
        }
    }
}

/** @property restorer the role that can bring it back. */
private data class Archived(val path: String, val title: String, val place: String, val role: Role, val restorer: Role)

@Composable
private fun ArchiveList() {
    val model = LocalModel.current
    val revision = LocalData.current.base.revision
    var archive by remember { mutableStateOf(Archive()) }
    LaunchedEffect(revision) { model.online { archive = it.get("/archive") } }
    val state = LocalState.current
    fun roleOf(board: Long?) = if (board == null) Role.Admin else (state.boards + archive.boards).find { it.id == board }?.role ?: Role.Viewer
    val entries = archive.boards.map { Archived("boards/${it.id}", it.name, "Board", it.role, Role.Admin) } +
        archive.lists.map { Archived("lists/${it.id}", it.name, "List", roleOf(it.boardId), Role.Editor) } +
        archive.cards.map { Archived("cards/${it.id}", it.title, "Card in ${listOfNotNull(it.board, it.list).joinToString(" / ")}", roleOf(it.boardId), Role.Editor) }
    Column(verticalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space3)) {
        if (entries.isEmpty()) Text("The archive is empty", color = CofobTheme.colors.textMuted)
        entries.forEach { (path, title, place, role, restorer) ->
            key(path) {
                Entry({
                    Box(Modifier.clickable(enabled = path.startsWith("cards/")) { model.nav.card = path.substringAfter('/').toLong() }) { TwoLines(title, place) }
                }) {
                    if (role >= restorer) CfButton({
                        model.online { it.send<_, Unit>("PATCH", "/$path", mapOf("archived" to false)); model.app.synchronize() }
                    }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text("Restore") }
                    if (role == Role.Admin) Trash("Delete $title") {
                        model.ask("Delete \"$title\" forever?", "All cards, comments, and attachments in it are also deleted. This cannot be undone.", "Delete") {
                            model.online { it.delete("/$path"); model.app.synchronize() }
                        }
                    }
                }
            }
        }
    }
}

private fun nameOf(op: Op): String = when (op) {
    is CreateCard -> "New card \"${op.title}\""
    is CreateComment -> "Comment \"${op.body.take(40)}\""
    is UploadFile -> "Upload of ${op.name}"
    else -> "A change (${op::class.simpleName.orEmpty().replace(Regex("(?<=[a-z])(?=[A-Z])"), " ").lowercase()})"
}

@Composable
private fun AccountInfo() {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    val account by model.app.session.account.collectAsState()
    val queue = LocalData.current.queue
    val problems = queue.filter { it.error != null }
    Sections {
        LocalState.current.user?.let { PersonRow(it.person, it.email) }
        TwoLines(account?.server?.host.orEmpty(), "Version ${BuildConfig.VERSION_NAME}")
        if (problems.isNotEmpty()) {
            Column(verticalArrangement = Arrangement.spacedBy(metrics.space2)) {
                CfHeading("Sync problems", level = 2, size = CfHeadingSize.Sm)
                problems.forEach { key(it.seq) { Problem(it) } }
            }
        }
        val waiting = queue.size - problems.size
        if (waiting > 0) Text("Changes that wait for the server: $waiting", color = CofobTheme.colors.textMuted)
        CfButton({
            val lost = queue.size
            val leave = { model.scope.launch { model.app.signOut() }; Unit }
            if (lost == 0) leave() else model.ask("Sign out?", "Changes that the server does not have get lost: $lost.", "Sign out", leave)
        }, variant = CfButtonVariant.Secondary, leading = { Glyph(R.drawable.ic_log_out, 16.dp) }) { Text("Sign out") }
    }
}

@Composable
private fun Problem(pending: Pending) {
    val model = LocalModel.current
    Entry({ TwoLines(nameOf(pending.op), pending.error.orEmpty()) }) {
        CfButton({ model.repository.retry(pending.seq) }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text("Try again") }
        CfIconButton({ model.repository.discard(pending.seq) }, "Discard", variant = CfButtonVariant.Ghost, size = CfIconButtonSize.Sm) { Glyph(R.drawable.ic_x, 16.dp) }
    }
}
