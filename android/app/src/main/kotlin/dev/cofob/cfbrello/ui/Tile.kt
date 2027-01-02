package dev.cofob.cfbrello.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import dev.cofob.cfbrello.Due
import dev.cofob.cfbrello.DueState
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CardPatch
import dev.cofob.cfbrello.data.Role as BoardRole
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme

/** The circle that marks a card as done. Its target is larger than the circle. */
@Composable
fun DoneButton(done: Boolean, onChange: (Boolean) -> Unit, label: String, modifier: Modifier = Modifier, enabled: Boolean = true) {
    val colors = CofobTheme.colors
    val motion = CofobTheme.motion
    val haptic = LocalHapticFeedback.current
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) 0.8f else 1f, motion.spatialFast(), label = "scale")
    val fill by animateColorAsState(if (done) colors.success else colors.surfaceRaised, motion.effects(), "fill")
    val border by animateColorAsState(if (done) colors.success else colors.borderStrong, motion.effects(), "border")
    val mark by animateFloatAsState(if (done) 1f else 0f, motion.effectsSlow(), label = "mark")
    Box(
        modifier
            .size(18.dp)
            .wrapContentSize(unbounded = true)
            .size(40.dp)
            .toggleable(done, interactionSource, null, enabled, Role.Checkbox) {
                haptic.performHapticFeedback(if (it) HapticFeedbackType.ToggleOn else HapticFeedbackType.ToggleOff)
                onChange(it)
            }
            .semantics { contentDescription = label },
        Alignment.Center,
    ) {
        Box(
            Modifier
                .size(18.dp)
                .graphicsLayer {
                    scaleX = scale
                    scaleY = scale
                }
                .background(fill, CircleShape)
                .border(1.5.dp, border, CircleShape)
                .drawBehind {
                    if (mark == 0f) return@drawBehind
                    val unit = size.width / 18
                    val path = Path().apply {
                        moveTo(5.2f * unit, 9.3f * unit)
                        lineTo(8 * unit, 12 * unit)
                        lineTo(13 * unit, 6.4f * unit)
                    }
                    val part = Path()
                    PathMeasure().apply { setPath(path, false) }.let { it.getSegment(0f, it.length * mark, part) }
                    drawPath(part, colors.surfaceRaised, style = Stroke(2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
                },
        )
    }
}

/** Text with a line that grows through it when the card is done. */
@Composable
fun DoneText(text: String, done: Boolean, modifier: Modifier = Modifier, style: TextStyle = CfTypography.textMd) {
    val colors = CofobTheme.colors
    val motion = CofobTheme.motion
    val progress by animateFloatAsState(if (done) 1f else 0f, motion.effectsSlow(), label = "line")
    val color by animateColorAsState(if (done) colors.textMuted else colors.textStrong, motion.effectsSlow(), "color")
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    Text(
        text,
        modifier.drawWithContent {
            drawContent()
            val lines = layout ?: return@drawWithContent
            if (progress == 0f) return@drawWithContent
            for (line in 0 until lines.lineCount) {
                val (left, right) = lines.getLineLeft(line) to lines.getLineRight(line)
                val y = (lines.getLineTop(line) + lines.getLineBottom(line)) / 2
                drawLine(color, Offset(left, y), Offset(left + (right - left) * progress, y), 1.dp.toPx())
            }
        },
        color,
        style = style,
        fontWeight = FontWeight.Medium,
        onTextLayout = { layout = it },
    )
}

@Composable
fun DueBadge(card: Card, modifier: Modifier = Modifier) {
    val due = Due.parse(card.due) ?: return
    val colors = CofobTheme.colors
    val (surface, color) = when (due.state(card.done)) {
        DueState.Done -> null to colors.success
        DueState.Overdue -> colors.dangerSurface to colors.danger
        DueState.Today -> colors.warningSurface to colors.warning
        DueState.Later -> null to colors.textMuted
    }
    val shape = if (surface == null) Modifier else Modifier.background(surface, RoundedCornerShape(CofobTheme.metrics.radiusSm)).padding(horizontal = 4.dp)
    Fact(if (card.repeats) R.drawable.ic_repeat else R.drawable.ic_calendar_clock, LocalDates.current.period(Due.parse(card.start), due), color, modifier.then(shape))
}

@Composable
fun Cover(card: Card, modifier: Modifier = Modifier) {
    val url = LocalModel.current.api?.url("/attachments/${card.cover}/cover")?.toString()
    AsyncImage(url, null, modifier.fillMaxWidth().heightIn(max = 176.dp), contentScale = ContentScale.Crop)
}

/** What a card shows on a board. */
@Composable
fun CardTile(card: Card, modifier: Modifier = Modifier) {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    Column(modifier.fillMaxWidth().onPlaced { model.place("card-${card.id}", it) }, Arrangement.spacedBy(metrics.space1_5)) {
        if (card.labels.isNotEmpty()) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(metrics.space1), verticalArrangement = Arrangement.spacedBy(metrics.space1)) {
                card.labels.forEach { LabelChip(it) }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(metrics.space2)) {
            DoneButton(card.done, { model.update(card, CardPatch(done = it)) }, "Done: ${card.title}", Modifier.padding(top = 2.dp), LocalState.current.let { it.can(it.boardOf(card), BoardRole.Editor) })
            DoneText(card.title, card.done, Modifier.weight(1f))
            // Without a connection, a new card has a temporary ID, which is negative.
            if (card.id > 0) Text("#${card.id}", color = CofobTheme.colors.textMuted, style = CfTypography.textXs)
        }
        CardFacts(card)
    }
}

@Composable
private fun CardFacts(card: Card) {
    val metrics = CofobTheme.metrics
    val due = Due.parse(card.due)
    val items = card.checklists.flatMap { it.items }
    val files = card.files.count { it.commentId == null }
    if (due == null && card.description.isEmpty() && items.isEmpty() && card.discussion.isEmpty() && files == 0 && card.assignees.isEmpty()) return
    FlowRow(horizontalArrangement = Arrangement.spacedBy(metrics.space3), verticalArrangement = Arrangement.spacedBy(metrics.space1)) {
        if (due != null) DueBadge(card)
        if (card.description.isNotEmpty()) Fact(R.drawable.ic_text_align_start, null, modifier = Modifier.semantics { contentDescription = "Has a description" })
        if (items.isNotEmpty()) {
            val done = items.count { it.done }
            Fact(
                R.drawable.ic_list_checks,
                "$done/${items.size}",
                if (done == items.size) CofobTheme.colors.success else CofobTheme.colors.textMuted,
                Modifier.semantics { contentDescription = "Checklist" },
            )
        }
        if (card.discussion.isNotEmpty()) {
            Fact(R.drawable.ic_message_square, "${card.discussion.size}", modifier = Modifier.semantics { contentDescription = "Comments" })
        }
        if (files > 0) {
            Fact(R.drawable.ic_paperclip, "$files", modifier = Modifier.semantics { contentDescription = "Attachments" })
        }
        if (card.assignees.isNotEmpty()) People(card.assignees)
    }
}
