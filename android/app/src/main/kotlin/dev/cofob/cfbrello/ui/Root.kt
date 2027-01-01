package dev.cofob.cfbrello.ui

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.cofob.cfbrello.App
import dev.cofob.cfbrello.Dates
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.ApiException
import dev.cofob.cfbrello.data.StartPage
import dev.cofob.design.CfConfirmHost
import dev.cofob.design.CfConfirmState
import dev.cofob.design.CfNavAction
import dev.cofob.design.CfNavItem
import dev.cofob.design.CfNavScaffold
import dev.cofob.design.CfSpinner
import dev.cofob.design.CfToastHost
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme
import dev.cofob.design.rememberCfToastState
import kotlin.math.roundToInt

/**
 * @param answer of the browser after a sign-in.
 * @param target what a notification opens.
 */
@Composable
fun Root(app: App, answer: Uri?, onAnswered: () -> Unit, target: Target? = null, onOpened: () -> Unit = {}) {
    val account by app.session.account.collectAsStateWithLifecycle()
    val shared by app.repository.data.collectAsStateWithLifecycle()
    val settings by app.settings.values.collectAsStateWithLifecycle()
    val data = remember(shared, settings.appearance) { shared.withAppearance(settings.appearance) }
    val preferences = data.shown.preferences
    val context = LocalContext.current
    var error by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(answer) {
        if (answer == null) return@LaunchedEffect
        error = try {
            app.session.finish(answer::getQueryParameter)
            null
        } catch (exception: ApiException) {
            exception.message
        }
        onAnswered()
    }
    val dates = remember(preferences.clock, preferences.weekStart, LocalConfiguration.current) { Dates(context, preferences) }
    AppTheme(preferences, settings.colorMode) {
        CompositionLocalProvider(LocalData provides data, LocalState provides data.shown, LocalDates provides dates) {
            Box(Modifier.fillMaxSize().background(CofobTheme.colors.canvas)) {
                Crossfade(if (!data.loaded) null else account != null, animationSpec = CofobTheme.motion.effects(), label = "account") { signedIn ->
                    when (signedIn) {
                        null -> Unit
                        false -> SignIn(app.session, error)
                        true -> if (data.base.revision == null) Loading(app) else Workspace(app, target, onOpened)
                    }
                }
            }
        }
    }
}

@Composable
private fun Loading(app: App) {
    val online by app.online.collectAsState()
    Column(Modifier.fillMaxSize(), Arrangement.spacedBy(CofobTheme.metrics.space3, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        CfSpinner()
        AnimatedVisibility(!online) { Text("No connection to the server", color = CofobTheme.colors.textMuted) }
    }
}

@Composable
internal fun Workspace(app: App, target: Target? = null, onOpened: () -> Unit = {}) {
    val state = LocalState.current
    val nav = rememberSaveable(saver = Nav.Saver) {
        val last = app.settings.values.value.lastBoard?.takeIf { state.board(it) != null }
        when (state.preferences.startPage) {
            StartPage.Boards -> Nav()
            StartPage.Last -> Nav(board = last)
            StartPage.Inbox -> Nav(Page.Inbox)
            StartPage.Planner -> Nav(Page.Planner)
        }
    }
    val toasts = rememberCfToastState()
    val confirm = remember { CfConfirmState() }
    val scope = rememberCoroutineScope()
    val model = remember { AppModel(app, nav, toasts, confirm, scope) }
    LaunchedEffect(nav.board) { nav.board?.let { board -> if (board > 0) app.settings.change { it.copy(lastBoard = board) } } }
    LaunchedEffect(target) {
        if (target == null) return@LaunchedEffect
        nav.open(target.board, target.card)
        onOpened()
    }
    CompositionLocalProvider(LocalModel provides model) {
        BackHandler(nav.page != Page.Boards && nav.card == null) { nav.page = Page.Boards }
        BoxWithConstraints(Modifier.fillMaxSize()) {
            // The same borders as in the browser: a phone shows one thing at a time.
            val phone = maxWidth < 640.dp
            CfNavScaffold(
                navItems(nav),
                action = CfNavAction("New card", { Glyph(R.drawable.ic_plus, 24.dp) }) { nav.draft = Draft() },
            ) { padding ->
                Column(Modifier.padding(padding).consumeWindowInsets(padding).imePadding()) {
                    Offline(app)
                    Row(Modifier.weight(1f)) {
                        Pages(nav, Modifier.weight(1f))
                        if (!phone) CardPane(nav)
                    }
                }
            }
            if (phone) {
                val swipe = rememberSwipeToClose(Orientation.Vertical) { nav.card = null }
                Morph(nav.card, { model.boundsOf("card-$it") }, nav::back, swipe = swipe) { CardScreen(it, Modifier.statusBarsPadding().imePadding()) }
            }
            if (nav.search) Search()
            if (nav.notices) Notices()
            nav.draft?.let { QuickAdd(it) }
            CfToastHost(toasts, Modifier.align(Alignment.BottomCenter).imePadding().padding(bottom = 72.dp))
            CfConfirmHost(confirm)
        }
    }
}

private fun navItems(nav: Nav) = listOf(
    Triple(Page.Inbox, "Inbox", R.drawable.ic_inbox),
    Triple(Page.Boards, "Boards", R.drawable.ic_kanban),
    Triple(Page.Planner, "Planner", R.drawable.ic_calendar_days),
    Triple(Page.Settings, "Settings", R.drawable.ic_settings),
).map { (page, label, icon) ->
    CfNavItem(label, nav.page == page, { Glyph(icon, 22.dp) }) {
        // A second tap on the boards goes back to all of them.
        if (page == Page.Boards && nav.page == page) nav.board = null
        nav.page = page
    }
}

@Composable
private fun Offline(app: App) {
    val online by app.online.collectAsState()
    val waiting = LocalData.current.queue.count { it.error == null }
    AnimatedVisibility(!online, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
        Text(
            if (waiting == 0) "No connection" else "No connection. Changes that wait: $waiting",
            Modifier.fillMaxWidth().background(CofobTheme.colors.warningSurface).padding(vertical = 4.dp),
            CofobTheme.colors.warning,
            textAlign = TextAlign.Center,
            style = CfTypography.textSm,
        )
    }
}

@Composable
private fun Pages(nav: Nav, modifier: Modifier) {
    val motion = CofobTheme.motion
    AnimatedContent(
        nav.page,
        modifier.fillMaxHeight(),
        transitionSpec = {
            val direction = if (targetState > initialState) 1 else -1
            (slideInHorizontally(motion.spatialLarge()) { direction * it / 16 } + fadeIn(motion.effects())) togetherWith fadeOut(motion.effects())
        },
        label = "page",
    ) { page ->
        when (page) {
            Page.Inbox -> InboxPage()
            Page.Boards -> BoardsPage()
            Page.Planner -> PlannerPage()
            Page.Settings -> SettingsPage()
        }
    }
}

/** On a large screen, the card is next to the page. On an open foldable, each one has its half. */
@Composable
private fun CardPane(nav: Nav) {
    val motion = CofobTheme.motion
    var last by remember { mutableStateOf(nav.card) }
    if (nav.card != null) last = nav.card
    val window = LocalWindowInfo.current.containerDpSize.width
    val width = if (window < 1024.dp) window / 2 else (window * 0.36f).coerceIn(352.dp, 544.dp)
    BackHandler(nav.card != null, nav::back)
    val swipe = rememberSwipeToClose(Orientation.Horizontal) { nav.card = null }
    LaunchedEffect(nav.card != null) { if (nav.card != null) swipe.offset = 0f }
    AnimatedVisibility(
        nav.card != null,
        enter = expandHorizontally(motion.spatialLarge(), Alignment.Start) + fadeIn(motion.effects()),
        exit = shrinkHorizontally(motion.spatialLarge(), Alignment.Start) + slideOutHorizontally(motion.spatialLarge()) { it / 8 } + fadeOut(motion.effects()),
    ) {
        // The board gets the space that the finger takes from the card.
        Row(
            Modifier
                .clipToBounds()
                .layout { measurable, constraints ->
                    val full = width.roundToPx()
                    val placeable = measurable.measure(constraints.copy(minWidth = full, maxWidth = full))
                    layout((full - swipe.offset.roundToInt()).coerceAtLeast(0), placeable.height) { placeable.place(0, 0) }
                }
                .closesWith(swipe, Orientation.Horizontal),
        ) {
            VerticalDivider(color = CofobTheme.colors.border)
            // Another card replaces the open one without a new pane.
            Crossfade(last, Modifier.requiredWidth(width - 1.dp), motion.effects(), "card") { card -> if (card != null) CardScreen(card, Modifier) }
        }
    }
}
