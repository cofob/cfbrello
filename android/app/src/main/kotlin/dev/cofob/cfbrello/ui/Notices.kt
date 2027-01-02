package dev.cofob.cfbrello.ui

import android.Manifest
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.cofob.cfbrello.Due
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.Account
import dev.cofob.cfbrello.data.MailChoice
import dev.cofob.cfbrello.data.Notification
import dev.cofob.cfbrello.data.Notifications
import dev.cofob.cfbrello.data.SiteSettings
import dev.cofob.cfbrello.data.Teams
import dev.cofob.cfbrello.system.canNotify
import dev.cofob.cfbrello.system.sentence
import dev.cofob.design.CfAlert
import dev.cofob.design.CfButton
import dev.cofob.design.CfButtonVariant
import dev.cofob.design.CfDropdownMenu
import dev.cofob.design.CfEmptyState
import dev.cofob.design.CfHeading
import dev.cofob.design.CfHeadingSize
import dev.cofob.design.CfMenuItem
import dev.cofob.design.CfRelativeTime
import dev.cofob.design.CfSize
import dev.cofob.design.CfSpinner
import dev.cofob.design.CfSwitch
import dev.cofob.design.CfTone
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme
import java.time.Instant
import java.util.Locale
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** The bell in the header of each page. */
@Composable
fun Bell() {
    val model = LocalModel.current
    val unread = LocalState.current.unread
    Box {
        HeaderButton(R.drawable.ic_bell, if (unread == 0L) "Notifications" else "Notifications ($unread)") { model.nav.notices = true }
        if (unread > 0) Box(Modifier.align(Alignment.TopEnd).padding(9.dp).size(9.dp).background(CofobTheme.colors.danger, CircleShape))
    }
}

/** All notifications. They come from the server, because the device does not keep them. */
@Composable
fun Notices() {
    val model = LocalModel.current
    val revision = LocalData.current.base.revision
    val metrics = CofobTheme.metrics
    var shown by remember { mutableStateOf<Notifications?>(null) }
    LaunchedEffect(revision) { model.online { shown = it.get("/notifications") } }
    BackHandler { model.nav.notices = false }
    fun read(body: JsonObject) = model.online {
        it.post<Unit>("/notifications/read", body)
        model.app.synchronize()
    }
    Column(Modifier.fillMaxSize().background(CofobTheme.colors.canvas).statusBarsPadding()) {
        Row(Modifier.padding(metrics.space2), verticalAlignment = Alignment.CenterVertically) {
            HeaderButton(R.drawable.ic_arrow_left, "Close the notifications") { model.nav.notices = false }
            CfHeading("Notifications", Modifier.weight(1f), 1, CfHeadingSize.Sm)
            if ((shown?.unread ?: 0) > 0) {
                CfButton({ read(JsonObject(emptyMap())) }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) { Text("Mark all as read") }
            }
        }
        val current = shown
        if (current == null) return@Column CfSpinner(Modifier.align(Alignment.CenterHorizontally))
        if (current.notifications.isEmpty()) {
            return@Column CfEmptyState("No notifications", Modifier.align(Alignment.CenterHorizontally), description = "You hear about cards that people give you, mentions, and comments.")
        }
        LazyColumn(contentPadding = PaddingValues(bottom = metrics.space8)) {
            items(current.notifications, { it.id }) { notification ->
                NoticeRow(notification) {
                    if (!notification.read) read(JsonObject(mapOf("ids" to JsonArray(listOf(JsonPrimitive(notification.id))))))
                    model.nav.open(notification.boardId, notification.cardId)
                }
            }
            if (current.more) item {
                CfButton({
                    model.online { api ->
                        val next: Notifications = api.get("/notifications?before=${current.notifications.last().id}")
                        shown = next.copy(notifications = current.notifications + next.notifications)
                    }
                }, Modifier.padding(metrics.space4), CfButtonVariant.Ghost, CfSize.Sm) { Text("Show more") }
            }
        }
    }
}

@Composable
private fun NoticeRow(notification: Notification, onClick: () -> Unit) {
    val metrics = CofobTheme.metrics
    val colors = CofobTheme.colors
    val dates = LocalDates.current
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(metrics.space4, metrics.space3),
        Arrangement.spacedBy(metrics.space3),
    ) {
        Box(Modifier.padding(top = 7.dp).size(8.dp).background(if (notification.read) colors.canvas else colors.accent, CircleShape))
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            Text(
                sentence(notification) { Due.parse(it)?.let(dates::due) ?: it },
                color = colors.textStrong,
                fontWeight = if (notification.read) FontWeight.Normal else FontWeight.SemiBold,
            )
            notification.text?.let { Text(it, color = colors.textMuted, style = CfTypography.textSm, maxLines = 2, overflow = TextOverflow.Ellipsis) }
            Row(horizontalArrangement = Arrangement.spacedBy(metrics.space2)) {
                notification.board?.let { Text(it, color = colors.textMuted, style = CfTypography.textSm) }
                CfRelativeTime(Instant.parse(notification.createdAt), locale = Locale.ENGLISH)
            }
        }
    }
}

/** Notifications of this device, and mails. */
@Composable
internal fun NoticeSettings() {
    val model = LocalModel.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    val settings by model.app.settings.values.collectAsState()
    val isFast by model.app.push.isActive.collectAsState()
    var mail by remember { mutableStateOf<MailChoice?>(null) }
    LaunchedEffect(Unit) { model.online { mail = it.get("/mail") } }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
        model.app.settings.change { it.copy(notify = allowed) }
        if (!allowed) model.toasts.show("Android does not allow notifications", "Allow them in the settings of the device.", CfTone.Warning)
    }
    Column(verticalArrangement = Arrangement.spacedBy(metrics.space4)) {
        CfSwitch(
            settings.notify && model.app.canNotify(),
            { on ->
                if (on && Build.VERSION.SDK_INT >= 33 && !model.app.canNotify()) permission.launch(Manifest.permission.POST_NOTIFICATIONS)
                else model.app.settings.change { it.copy(notify = on) }
            },
            "Notifications on this device",
            description = if (isFast) "Google only wakes the app. The notifications come from your server."
            else "They can come up to 15 minutes later, or after some hours when the battery is low.",
        )
        CfHeading("Mails", level = 2, size = CfHeadingSize.Sm)
        val choice = mail
        when {
            !state.mail -> CfAlert(tone = CfTone.Info) { Text("This server sends no mails. You still see all notifications here.") }
            state.user?.email == null -> CfAlert(tone = CfTone.Warning) { Text("Your account has no verified email address.") }
            choice != null -> {
                fun set(new: MailChoice) {
                    mail = new
                    model.online { it.send<_, Unit>("PUT", "/mail", new) }
                }
                Text("They go to ${state.user.email}.", color = CofobTheme.colors.textMuted, style = CfTypography.textSm)
                CfSwitch(choice.assigned, { set(choice.copy(assigned = it)) }, "Somebody gives me a card")
                CfSwitch(choice.mentioned, { set(choice.copy(mentioned = it)) }, "Somebody mentions me")
                CfSwitch(choice.commented, { set(choice.copy(commented = it)) }, "New comments on cards that I watch")
                CfSwitch(choice.due, { set(choice.copy(due = it)) }, "My card is due tomorrow")
                CfSwitch(choice.added, { set(choice.copy(added = it)) }, "I come to a team or a board")
            }
        }
    }
}

/** For administrators of the site: who can use it. */
@Composable
internal fun Accounts() {
    val model = LocalModel.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    var accounts by remember { mutableStateOf(emptyList<Account>()) }
    var rules by remember { mutableStateOf<SiteSettings?>(null) }
    var teams by remember { mutableStateOf(Teams()) }
    fun load() = model.online {
        accounts = it.get("/accounts")
        rules = it.get("/settings")
        teams = it.get("/teams")
    }
    LaunchedEffect(Unit) { load() }
    fun patch(account: Account, field: String, value: Boolean) = model.online {
        it.send<_, Unit>("PATCH", "/accounts/${account.id}", mapOf(field to value))
        load()
    }
    Column(verticalArrangement = Arrangement.spacedBy(metrics.space5)) {
        Column(verticalArrangement = Arrangement.spacedBy(metrics.space3)) {
            CfHeading("Invite somebody", level = 2, size = CfHeadingSize.Sm)
            Text("The link makes an account here. The person also needs an account at the sign-in page.")
            InviteForm()
        }
        Column(verticalArrangement = Arrangement.spacedBy(metrics.space3)) {
            CfHeading("People", level = 2, size = CfHeadingSize.Sm)
            accounts.forEach { account ->
                val notes = listOfNotNull(
                    account.email,
                    if (account.fixed) "Owner of the site" else if (account.admin) "Administrator" else null,
                    if (account.disabled) "Disabled" else null,
                )
                PersonRow(account.person, notes.joinToString().ifEmpty { null }) {
                    if (!account.fixed && account.id != state.user?.id) AccountMenu(account, ::patch, ::load)
                }
            }
        }
        if (teams.lost.isNotEmpty()) Column(verticalArrangement = Arrangement.spacedBy(metrics.space3)) {
            CfHeading("Teams without an administrator", level = 2, size = CfHeadingSize.Sm)
            teams.lost.forEach { team ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(team.name, Modifier.weight(1f))
                    CfButton({
                        model.online {
                            it.send<_, Unit>("PUT", "/teams/${team.id}/members/${state.user?.id}", mapOf("admin" to true))
                            load()
                            model.app.synchronize()
                        }
                    }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text("Become its administrator") }
                }
            }
        }
        rules?.let { current ->
            fun set(new: SiteSettings) {
                rules = new
                model.online { it.send<_, Unit>("PUT", "/settings", new) }
            }
            CfSwitch(
                current.onlyAdminsInvite,
                { set(current.copy(onlyAdminsInvite = it)) },
                "Only administrators of the site invite new people",
                description = "Administrators of teams can then add only people who have an account.",
            )
            CfSwitch(current.publicBoards, { set(current.copy(publicBoards = it)) }, "Allow public boards", description = "Without this, all public links stop to work.")
        }
    }
}

@Composable
private fun AccountMenu(account: Account, patch: (Account, String, Boolean) -> Unit, reload: () -> Unit) {
    val model = LocalModel.current
    var open by remember { mutableStateOf(false) }
    Box {
        HeaderButton(R.drawable.ic_ellipsis, "Actions for ${account.name}") { open = true }
        val items = listOfNotNull(
            CfMenuItem("admin", if (account.admin) "Take the administration away" else "Make an administrator", enabled = !account.disabled),
            CfMenuItem("disable", if (account.disabled) "Enable" else "Disable", destructive = !account.disabled),
            if (account.disabled) CfMenuItem("delete", "Delete forever", destructive = true) else null,
        )
        CfDropdownMenu(open, { open = false }, items, { item ->
            when (item.id) {
                "admin" -> patch(account, "admin", !account.admin)
                "disable" -> if (account.disabled) patch(account, "disabled", false) else model.ask(
                    "Disable ${account.name}?",
                    "The person is signed out everywhere at once, also in apps and assistants. Nothing is deleted.",
                    "Disable",
                ) { patch(account, "disabled", true) }
                "delete" -> model.ask(
                    "Delete ${account.name} forever?",
                    "The Inbox and the own boards of this person are also deleted. Boards of teams stay. This cannot be undone.",
                    "Delete",
                ) {
                    model.online {
                        it.delete("/accounts/${account.id}")
                        reload()
                    }
                }
            }
        })
    }
}
