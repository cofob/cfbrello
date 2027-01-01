package dev.cofob.cfbrello.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.cofob.cfbrello.Due
import dev.cofob.cfbrello.DueState
import dev.cofob.cfbrello.data.ApiException
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.GoogleEvent
import dev.cofob.cfbrello.firstDay
import dev.cofob.cfbrello.isOn
import dev.cofob.design.CfButton
import dev.cofob.design.CfButtonVariant
import dev.cofob.design.CfCalendar
import dev.cofob.design.CfContextMenu
import dev.cofob.design.CfHeading
import dev.cofob.design.CfHeadingSize
import dev.cofob.design.CfSize
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.YearMonth
import java.util.Locale
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject

private fun GoogleEvent.isOn(day: LocalDate) = start.take(10) <= day.toString() && lastDay >= day.toString()

@Composable
fun PlannerPage() {
    val model = LocalModel.current
    val state = LocalState.current
    val dates = LocalDates.current
    val metrics = CofobTheme.metrics
    val today = LocalDate.now()
    var day by rememberSaveable { mutableStateOf(today) }
    var month by rememberSaveable { mutableStateOf(YearMonth.from(today)) }
    var events by remember { mutableStateOf(emptyList<GoogleEvent>()) }
    // Google can be slow or not connected, so the cards do not wait for it.
    LaunchedEffect(month) {
        try {
            val api = model.api ?: return@LaunchedEffect
            events = api.get("/google/events?from=${month.atDay(1).minusDays(7)}&to=${month.atEndOfMonth().plusDays(14)}")
            api.post<JsonObject>("/google/sync", buildJsonObject {})
        } catch (_: ApiException) {
            // The calendar also works without Google.
        }
    }
    val settings by model.app.settings.values.collectAsState()
    val me = state.user?.id
    // Cards of the Inbox and of own boards, and those of teams that this person works on.
    fun isOwn(card: Card) = state.boardOf(card)?.let(state::board)?.teamId == null || card.assignees.any { it.id == me }
    val cards = remember(state.cards, state.boards, settings.ownPlanner) { state.cards.values.filter { !settings.ownPlanner || isOwn(it) }.mapNotNull { card -> Due.parse(card.due)?.let { it to card } }.sortedBy { (due) -> due.toString() } }
    val byDay = remember(cards) {
        val days = cards.flatMap { (due, card) ->
            generateSequence(card.firstDay) { it.plusDays(1) }.takeWhile { it <= due.date }.take(MAX_DAYS).map { it to card }
        }
        days.groupBy({ it.first }, { it.second })
    }
    val now = LocalDateTime.now()
    val overdue = cards.filter { (due, card) -> due.state(card.done, now) == DueState.Overdue && !card.isOn(day) }.map { it.second }
    val calendar: @Composable (Modifier, Boolean) -> Unit = { modifier, narrow ->
        CfCalendar(
            day,
            { day = it },
            month,
            { month = it },
            modifier,
            today = today,
            locale = Locale.ENGLISH,
            firstDayOfWeek = dates.firstDay,
            renderDay = { date ->
                val due = byDay[date].orEmpty()
                val own = events.filter { it.isOn(date) }
                if (due.isEmpty() && own.isEmpty()) null else ({ Marks(due, own, narrow) })
            },
        )
    }
    val agenda: @Composable () -> Unit = {
        Column(Modifier.animateContentSize(CofobTheme.motion.spatialLarge()), Arrangement.spacedBy(metrics.space3)) {
            CfHeading(dates.longDay(day), level = 2, size = CfHeadingSize.Sm)
            events.filter { it.isOn(day) }.forEach { key(it.id) { EventRow(it) } }
            val own = byDay[day].orEmpty()
            if (own.isEmpty()) Text("Nothing is due on this day.", color = CofobTheme.colors.textMuted)
            own.forEach { key(it.id) { PlannedCard(it) } }
            if (overdue.isNotEmpty()) {
                CfHeading("Overdue", Modifier.padding(top = metrics.space3), level = 2, size = CfHeadingSize.Sm)
                overdue.forEach { key(it.id) { PlannedCard(it) } }
            }
        }
    }
    Column(Modifier.fillMaxSize()) {
        PageHeader("Planner") {
            if (state.boards.any { it.teamId != null }) {
                CfButton({ model.app.settings.change { it.copy(ownPlanner = !it.ownPlanner) } }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) {
                    Text(if (settings.ownPlanner) "Only mine" else "Everybody")
                }
            }
            CfButton({ day = today; month = YearMonth.from(today) }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text("Today") }
        }
        BoxWithConstraints(Modifier.fillMaxSize()) {
            if (maxWidth < 720.dp) {
                Column(
                    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = metrics.space4).padding(bottom = metrics.space8),
                    Arrangement.spacedBy(metrics.space5),
                ) {
                    calendar(Modifier.fillMaxWidth(), true)
                    agenda()
                }
            } else {
                Row(Modifier.fillMaxSize().padding(horizontal = metrics.space4), Arrangement.spacedBy(metrics.space5)) {
                    Column(Modifier.weight(1.5f).verticalScroll(rememberScrollState())) { calendar(Modifier.fillMaxWidth(), false) }
                    Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(bottom = metrics.space8)) { agenda() }
                }
            }
        }
    }
}

/** What is on a day of the month. A narrow day has only colored lines. */
@Composable
private fun Marks(cards: List<Card>, events: List<GoogleEvent>, narrow: Boolean) {
    val colors = CofobTheme.colors
    val shape = RoundedCornerShape(3.dp)
    val marks = cards.map { card ->
        val color = when (Due.parse(card.due)?.state(card.done)) {
            DueState.Done -> colors.success
            DueState.Overdue -> colors.danger
            DueState.Today -> colors.warning
            else -> colors.accent
        }
        card.title to color
    } + events.map { it.title to colors.textSubtle }
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(2.dp)) {
        marks.take(MAX_MARKS).forEach { (title, color) ->
            if (narrow) Box(Modifier.fillMaxWidth().height(4.dp).background(color, shape))
            else Mark(title, color, shape)
        }
        if (marks.size > MAX_MARKS) Text("+${marks.size - MAX_MARKS}", style = CfTypography.textXs, color = colors.textMuted)
    }
}

@Composable
private fun Mark(title: String, color: Color, shape: RoundedCornerShape) = Text(
    title,
    Modifier.fillMaxWidth().background(color.copy(alpha = 0.16f), shape).padding(horizontal = 3.dp),
    CofobTheme.colors.text,
    maxLines = 1,
    overflow = TextOverflow.Ellipsis,
    style = CfTypography.textXs,
)

@Composable
private fun EventRow(event: GoogleEvent) {
    val uris = LocalUriHandler.current
    val time = if ('T' in event.start) LocalDates.current.time(LocalTime.parse(event.start.substringAfter('T'))) else "All day"
    Row(
        Modifier.fillMaxWidth().clickable(enabled = event.url.isNotEmpty()) { uris.openUri(event.url) }.padding(vertical = 4.dp),
        Arrangement.spacedBy(CofobTheme.metrics.space3),
        Alignment.CenterVertically,
    ) {
        Text(time, Modifier.widthIn(min = 56.dp), CofobTheme.colors.textMuted, style = CfTypography.textSm)
        Text(event.title)
    }
}

/** A card outside a board, with its place. */
@Composable
fun PlannedCard(card: Card, onClick: (() -> Unit)? = null, note: String? = null) {
    val model = LocalModel.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    val shape = RoundedCornerShape(metrics.radiusLg)
    CfContextMenu(cardMenu(state, card), { cardAction(model, card, it.id) }, "Actions for ${card.title}") {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(shape)
                .background(CofobTheme.colors.surfaceRaised)
                .border(1.dp, CofobTheme.colors.border, shape)
                .clickable { if (onClick == null) model.nav.card = card.id else onClick() }
                .padding(metrics.space3),
            Arrangement.spacedBy(metrics.space1),
        ) {
            CardTile(card)
            Text(note ?: state.placeOf(card), color = CofobTheme.colors.textMuted, style = CfTypography.textSm, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

private const val MAX_MARKS = 4

/** The planner shows no more days of one card. */
private const val MAX_DAYS = 366
