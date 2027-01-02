package dev.cofob.cfbrello.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import coil3.compose.rememberAsyncImagePainter
import dev.cofob.cfbrello.Due
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.Activity
import dev.cofob.cfbrello.data.ApiException
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CardPatch
import dev.cofob.cfbrello.data.CheckItem
import dev.cofob.cfbrello.data.Checklist
import dev.cofob.cfbrello.data.ChecklistEdit
import dev.cofob.cfbrello.data.Comment
import dev.cofob.cfbrello.data.CreateChecklist
import dev.cofob.cfbrello.data.CreateComment
import dev.cofob.cfbrello.data.CreateLabel
import dev.cofob.cfbrello.data.DeleteChecklist
import dev.cofob.cfbrello.data.DeleteComment
import dev.cofob.cfbrello.data.DeleteFile
import dev.cofob.cfbrello.data.EditChecklist
import dev.cofob.cfbrello.data.LINKS
import dev.cofob.cfbrello.data.MoveCard
import dev.cofob.cfbrello.data.Person
import dev.cofob.cfbrello.data.Role
import dev.cofob.cfbrello.data.Tone
import dev.cofob.cfbrello.data.UpdateCard
import dev.cofob.cfbrello.data.UpdateComment
import dev.cofob.cfbrello.data.UploadFile
import dev.cofob.cfbrello.data.User
import dev.cofob.cfbrello.data.WatchCard
import dev.cofob.cfbrello.data.mentionedIn
import dev.cofob.cfbrello.data.mentions
import dev.cofob.cfbrello.data.temporaryId
import dev.cofob.cfbrello.withDue
import dev.cofob.cfbrello.withEnd
import dev.cofob.cfbrello.withStart
import dev.cofob.design.CfAlert
import dev.cofob.design.CfAttachment
import dev.cofob.design.CfAttachmentList
import dev.cofob.design.CfButton
import dev.cofob.design.CfButtonVariant
import dev.cofob.design.CfCalendar
import dev.cofob.design.CfCheckbox
import dev.cofob.design.CfDisclosure
import dev.cofob.design.CfDrawer
import dev.cofob.design.CfDropdownMenu
import dev.cofob.design.CfEmptyState
import dev.cofob.design.CfHeading
import dev.cofob.design.CfHeadingSize
import dev.cofob.design.CfIconButton
import dev.cofob.design.CfIconButtonSize
import dev.cofob.design.CfLightbox
import dev.cofob.design.CfLightboxImage
import dev.cofob.design.CfMenuItem
import dev.cofob.design.CfMessageComposer
import dev.cofob.design.CfMessageSuggestion
import dev.cofob.design.CfMessageSuggestions
import dev.cofob.design.CfProgress
import dev.cofob.design.CfRelativeTime
import dev.cofob.design.CfSize
import dev.cofob.design.CfSpinner
import dev.cofob.design.CfTextField
import dev.cofob.design.CfTextarea
import dev.cofob.design.CfTimeField
import dev.cofob.design.CfTimeline
import dev.cofob.design.CfTimelineItem
import dev.cofob.design.CfTone
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme
import dev.cofob.design.cfHueColors
import dev.cofob.design.markdown.CfMarkdown
import dev.cofob.design.markdown.CfMarkdownComponents
import dev.cofob.design.markdown.CfMarkdownMention
import dev.cofob.design.markdown.CfMarkdownMentions
import dev.cofob.design.toggleTextMark
import java.io.IOException
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/** The open card. A card of the archive is not in the saved state, so it comes from the server. */
@Composable
fun CardScreen(id: Long, modifier: Modifier) {
    val model = LocalModel.current
    val state = LocalState.current
    val real = model.repository.resolve(id)
    val saved = state.cards[real]
    var remote by remember(real) { mutableStateOf<Card?>(null) }
    var missing by remember(real) { mutableStateOf(false) }
    // The history, and a card of the archive.
    LaunchedEffect(real, saved?.updatedAt) {
        if (real < 0) return@LaunchedEffect
        try {
            remote = model.api?.get<Card>("/cards/$real")
        } catch (error: ApiException) {
            missing = error.status == 404 || saved == null
        }
    }
    val card = saved ?: remote
    // Who looks at the card knows what is new there.
    LaunchedEffect(real, state.unread) { if (real > 0 && state.unread > 0) model.readNotices(real) }
    Box(modifier.fillMaxSize().background(CofobTheme.colors.surfaceRaised)) {
        when {
            card != null -> CardContent(card, remote?.history.orEmpty(), remote?.mentionedIn.orEmpty())
            missing -> CfEmptyState(
                "The card is not here",
                Modifier.align(Alignment.Center),
                description = "It is deleted, or there is no connection.",
                action = { CfButton({ model.nav.card = null }) { Text("Close") } },
            )
            else -> CfSpinner(Modifier.align(Alignment.Center))
        }
    }
}

@Composable
private fun CardContent(card: Card, history: List<Activity>, mentionedIn: List<Card>) {
    val metrics = CofobTheme.metrics
    val model = LocalModel.current
    val role = LocalState.current.roleOf(card)
    val editable = role >= Role.Editor
    Column(Modifier.fillMaxSize()) {
        CardBar(card, role)
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = metrics.space4).navigationBarsPadding(),
            Arrangement.spacedBy(metrics.space5),
        ) {
            Row(Modifier.padding(top = metrics.space2), Arrangement.spacedBy(metrics.space3)) {
                DoneButton(card.done, { model.update(card, CardPatch(done = it)) }, "Done", Modifier.padding(top = 5.dp), editable)
                val style = CfTypography.textXl.copy(
                    color = if (card.done) CofobTheme.colors.textMuted else CofobTheme.colors.textStrong,
                    fontWeight = FontWeight.SemiBold,
                )
                // Only Google changes the title of an event.
                if (card.isLocked || !editable) Text(card.title, Modifier.weight(1f), style = style)
                else EditableText(card.title, { model.update(card, CardPatch(title = it)) }, "Title", style, Modifier.weight(1f))
            }
            if (editable) Tools(card) else Facts(card)
            if (editable || card.description.isNotEmpty()) Description(card, editable)
            card.checklists.forEach { key(it.id) { ChecklistSection(card, it, editable) } }
            Attachments(card, editable)
            MentionedIn(card, mentionedIn)
            Comments(card, role)
            if (history.isNotEmpty()) History(history)
            Box(Modifier.height(metrics.space8))
        }
    }
}

@Composable
private fun CardBar(card: Card, role: Role) {
    val model = LocalModel.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    var moving by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(metrics.space1), verticalAlignment = Alignment.CenterVertically) {
        HeaderButton(R.drawable.ic_x, "Close") { model.nav.card = null }
        Box(Modifier.weight(1f)) {
            CfButton(
                { moving = true },
                variant = CfButtonVariant.Ghost,
                size = CfSize.Sm,
                enabled = !card.archived && role >= Role.Editor,
                trailing = { Glyph(R.drawable.ic_chevron_down, 14.dp) },
            ) { Text(state.placeOf(card), maxLines = 1, overflow = TextOverflow.Ellipsis) }
            CfDropdownMenu(
                moving,
                { moving = false },
                state.lists.filter { it.id != card.listId && state.canEdit(it) }.map { list ->
                    CfMenuItem("${list.id}", listOfNotNull(list.boardId?.let(state::board)?.name, list.name).joinToString(" / "))
                },
                { model.perform(MoveCard(card.id, it.id.toLong(), null)) },
            )
        }
        if (state.peopleOf(state.boardOf(card)).isNotEmpty() && !card.archived) {
            val label = if (card.watching) "Stop the notifications about this card" else "Notify me about new comments"
            HeaderButton(if (card.watching) R.drawable.ic_bell else R.drawable.ic_bell_off, label) { model.perform(WatchCard(card.id, !card.watching)) }
        }
        if (role < Role.Editor) return@Row
        if (card.archived) {
            HeaderButton(R.drawable.ic_archive_restore, "Restore") {
                model.restore(card)
                model.toasts.show("The card is back", state.placeOf(card), CfTone.Success)
            }
            if (role == Role.Admin) HeaderButton(R.drawable.ic_trash_2, "Delete") {
                model.ask("Delete the card forever?", "Its comments and attachments are also deleted. This cannot be undone.", "Delete") {
                    model.online {
                        it.delete("/cards/${card.id}")
                        model.nav.card = null
                    }
                }
            }
        } else {
            HeaderButton(R.drawable.ic_archive, "Archive") { model.archive(card) }
        }
    }
}

@Composable
private fun Tool(icon: Int, label: String, onClick: () -> Unit) =
    CfButton(onClick, variant = CfButtonVariant.Secondary, size = CfSize.Sm, leading = { Glyph(icon, 15.dp) }) { Text(label) }

@Composable
private fun Tools(card: Card) {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    val context = LocalContext.current
    var labeling by remember { mutableStateOf(false) }
    var dating by remember { mutableStateOf(false) }
    var assigning by remember { mutableStateOf(false) }
    val state = LocalState.current
    val isShared = state.peopleOf(state.boardOf(card)).isNotEmpty()
    val uris = LocalUriHandler.current
    // Only Google changes the dates of an event.
    fun openDates() = if (card.eventUrl != null) uris.openUri(card.eventUrl) else dating = true
    val limit = LocalState.current.maxUpload
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        model.scope.launch {
            for (uri in uris) try {
                model.perform(prepareUpload(context, card.id, uri, limit))
            } catch (error: IOException) {
                model.toasts.show(error.message ?: "The file cannot be read", tone = CfTone.Danger)
            }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(metrics.space2)) {
        val due = Due.parse(card.due)
        if (card.labels.isNotEmpty() || due != null || card.assignees.isNotEmpty()) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(metrics.space1),
                verticalArrangement = Arrangement.spacedBy(metrics.space1),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                card.labels.forEach { LabelChip(it, Modifier.clickable { labeling = true }) }
                if (due != null) DueBadge(card, Modifier.clickable(enabled = !card.isLocked || !card.eventUrl.isNullOrEmpty()) { openDates() }.padding(4.dp))
                if (card.assignees.isNotEmpty()) People(card.assignees, Modifier.clickable { assigning = true })
            }
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(metrics.space2)) {
            if (isShared) Tool(R.drawable.ic_user_plus, "People") { assigning = true }
            Tool(R.drawable.ic_tag, "Labels") { labeling = true }
            if (!card.isLocked) Tool(R.drawable.ic_calendar_clock, "Due date") { dating = true }
            else if (!card.eventUrl.isNullOrEmpty()) Tool(R.drawable.ic_external_link, "Event") { openDates() }
            Tool(R.drawable.ic_list_plus, "Checklist") {
                val name = if (card.checklists.isEmpty()) "Checklist" else "Checklist ${card.checklists.size + 1}"
                model.perform(CreateChecklist(temporaryId(), card.id, name))
            }
            Tool(R.drawable.ic_paperclip, "Attach") { picker.launch(arrayOf("*/*")) }
        }
    }
    if (assigning) AssigneeDrawer(card) { assigning = false }
    if (labeling) LabelDrawer(card) { labeling = false }
    if (dating) DueDrawer(card) { dating = false }
}

/** The labels, the dates, and the people of a card that this person cannot change. */
@Composable
private fun Facts(card: Card) {
    val metrics = CofobTheme.metrics
    if (card.labels.isEmpty() && card.due == null && card.assignees.isEmpty()) return
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(metrics.space2),
        verticalArrangement = Arrangement.spacedBy(metrics.space1),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        card.labels.forEach { LabelChip(it) }
        DueBadge(card)
        if (card.assignees.isNotEmpty()) {
            People(card.assignees)
            Text(card.assignees.joinToString { it.name }, color = CofobTheme.colors.textMuted, style = CfTypography.textSm)
        }
    }
}

@Composable
private fun LabelDrawer(card: Card, onDismiss: () -> Unit) {
    val model = LocalModel.current
    val state = LocalState.current
    val board = state.boardOf(card)
    val labels = state.labelsFor(board)
    val metrics = CofobTheme.metrics
    val name = rememberTextFieldState()
    var color by remember { mutableStateOf(Tone.Blue) }
    var creating by remember { mutableStateOf(labels.isEmpty()) }
    CfDrawer(onDismiss, "Labels") {
        Column(verticalArrangement = Arrangement.spacedBy(metrics.space1)) {
            labels.forEach { label ->
                val on = card.labels.any { it.id == label.id }
                CfCheckbox(on, { cardAction(model, card, "label:${label.id}") }, Modifier.fillMaxWidth()) { LabelChip(label) }
            }
            if (!state.canMakeLabels(board)) return@Column
            if (!creating) {
                CfButton({ creating = true }, variant = CfButtonVariant.Ghost, size = CfSize.Sm, leading = { Glyph(R.drawable.ic_plus, 16.dp) }) { Text("New label") }
            } else {
                CfTextField(name, Modifier.fillMaxWidth(), label = "Name", maxLength = 100)
                ColorPicker(color, { color = it })
                CfButton({
                    val text = name.text.trim().toString()
                    if (text.isNotEmpty()) {
                        val id = temporaryId()
                        model.perform(CreateLabel(id, text, color, board?.let(state::board)?.teamId))
                        model.update(card, CardPatch(labelIds = card.labels.map { it.id } + id))
                        onDismiss()
                    }
                }, size = CfSize.Sm) { Text("Add") }
            }
        }
    }
}

@Composable
private fun DueDrawer(card: Card, onDismiss: () -> Unit) {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    val dates = LocalDates.current
    val due = Due.parse(card.due)
    val today = LocalDate.now()
    fun set(new: Due?) = model.update(card, card.withDue(new))
    CfDrawer(onDismiss, "Due date", footer = {
        if (due != null) CfButton({ set(null); onDismiss() }, variant = CfButtonVariant.Ghost) { Text("Remove the due date") }
        CfButton(onDismiss) { Text("Done") }
    }) {
        Column(verticalArrangement = Arrangement.spacedBy(metrics.space3)) {
            Row(horizontalArrangement = Arrangement.spacedBy(metrics.space2)) {
                for ((label, days) in listOf("Today" to 0L, "Tomorrow" to 1L, "In a week" to 7L)) {
                    CfButton({ set(Due(today.plusDays(days), due?.time)) }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text(label) }
                }
            }
            CfCalendar(due?.date, { set(Due(it, due?.time)) }, today = today, locale = Locale.ENGLISH, firstDayOfWeek = dates.firstDay)
            Row(horizontalArrangement = Arrangement.spacedBy(metrics.space2)) {
                CfTimeField(Due.parse(card.start)?.time, { model.update(card, card.withStart(it)) }, Modifier.weight(1f), label = "From", enabled = due?.time != null, clearable = true)
                CfTimeField(due?.time, { model.update(card, card.withEnd(it)) }, Modifier.weight(1f), label = "Until", enabled = due != null, clearable = true)
            }
        }
    }
}

/** Shows Markdown. A tap opens the text, and the text saves itself. */
@OptIn(FlowPreview::class)
@Composable
private fun Description(card: Card, editable: Boolean) {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    var editing by remember { mutableStateOf(false) }
    val conflict = LocalData.current.queue.find { it.otherText != null && (it.op as? UpdateCard)?.id == card.id }
    Column(Modifier.animateContentSize(CofobTheme.motion.spatialLarge()), Arrangement.spacedBy(metrics.space2)) {
        CfHeading("Description", level = 2, size = CfHeadingSize.Sm)
        if (conflict != null) {
            CfAlert(title = "Another device changed this text too", tone = CfTone.Warning) {
                Text("The other text:")
                Text(conflict.otherText.orEmpty().ifEmpty { "(empty)" }, Modifier.heightIn(max = 200.dp).verticalScroll(rememberScrollState()), style = CfTypography.textSm)
                Row(Modifier.padding(top = metrics.space2), Arrangement.spacedBy(metrics.space2)) {
                    CfButton({ model.repository.resolveText(conflict.seq, keepOwn = true) }, size = CfSize.Sm) { Text("Keep mine") }
                    CfButton({ model.repository.resolveText(conflict.seq, keepOwn = false) }, variant = CfButtonVariant.Secondary, size = CfSize.Sm) { Text("Use the other") }
                }
            }
        }
        when {
            conflict != null || !editing && card.description.isNotEmpty() -> {
                MarkdownText(card, card.description, Modifier.fillMaxWidth().clickable(null, null, enabled = editable && conflict == null) { editing = true })
            }
            !editing -> Box(
                Modifier
                    .fillMaxWidth()
                    .height(56.dp)
                    .clip(RoundedCornerShape(metrics.radiusMd))
                    .border(1.dp, CofobTheme.colors.border, RoundedCornerShape(metrics.radiusMd))
                    .clickable { editing = true },
                Alignment.Center,
            ) { Text("Add a description", color = CofobTheme.colors.textMuted, style = CfTypography.textSm) }
            else -> {
                val text = rememberTextFieldState(card.description)
                val requester = remember { FocusRequester() }
                val current by rememberUpdatedState(card)
                fun save() {
                    val new = text.text.toString()
                    if (new != current.description) model.update(current, CardPatch(description = new))
                }
                LaunchedEffect(Unit) {
                    requester.requestFocus()
                    snapshotFlow { text.text.toString() }.drop(1).debounce(800).collect { save() }
                }
                DisposableEffect(Unit) { onDispose { save() } }
                CfTextarea(text, Modifier.fillMaxWidth().focusRequester(requester), placeholder = "Notes and links, with Markdown", rows = 6, maxRows = 16)
                Row(horizontalArrangement = Arrangement.spacedBy(metrics.space1), verticalAlignment = Alignment.CenterVertically) {
                    for ((icon, label, mark) in listOf(
                        Triple(R.drawable.ic_bold, "Bold", "**"),
                        Triple(R.drawable.ic_italic, "Italic", "*"),
                        Triple(R.drawable.ic_code, "Code", "`"),
                    )) HeaderButton(icon, label) { text.toggleTextMark(mark) }
                    Box(Modifier.weight(1f))
                    CfButton({ save(); editing = false }, size = CfSize.Sm) { Text("Done") }
                }
            }
        }
    }
}

/** Pictures come only from the own server: a text that a model wrote cannot send data to another one. */
@Composable
private fun MarkdownText(card: Card, source: String, modifier: Modifier = Modifier) {
    val model = LocalModel.current
    val state = LocalState.current
    val server = model.app.session.account.collectAsState().value?.server
    val uris = LocalUriHandler.current
    val ids = remember(source) { mentions(source).mapTo(LinkedHashSet()) { it.id } }
    val handles = remember(state.people) { state.people.mapTo(HashSet()) { it.handle } }
    val missing = ids.filter { it !in state.cards }
    LaunchedEffect(missing) { model.loadMentioned(missing) }
    // Only the titles of the mentioned cards change the text.
    val known = ids.mapNotNull { id -> (state.cards[id] ?: model.archived[id])?.let { id to (it.title to it.done) } }.toMap()
    val links = remember(known, handles) {
        if (known.isEmpty() && handles.isEmpty()) null else CfMarkdownMentions(LINKS) { match ->
            val person = match.groupValues[2]
            if (person.isNotEmpty()) return@CfMarkdownMentions if (person.lowercase() in handles) CfMarkdownMention("$PERSON_LINK$person", match.value) else null
            val id = match.groupValues[1].toLong()
            known[id]?.let { (title, done) -> CfMarkdownMention("/?card=$id", match.value, title, done) }
        }
    }
    CfMarkdown(
        source,
        modifier,
        headingOffset = 2,
        breaks = true,
        components = CfMarkdownComponents(image = { image ->
            if (server != null && image.url.startsWith(server.toString())) {
                AsyncImage(image.url, image.alt, Modifier.fillMaxWidth().clip(RoundedCornerShape(CofobTheme.metrics.radiusMd)), contentScale = ContentScale.FillWidth)
            } else {
                Text(image.alt.ifEmpty { "Image" }, Modifier.clickable { uris.openUri(image.url) }, CofobTheme.colors.accent)
            }
        }),
        mentions = links,
        onLinkClick = { url ->
            // A name only shows that the person heard about the text.
            if (PERSON_LINK in url) return@CfMarkdown
            val other = CARD_LINK.find(url.removePrefix(server?.toString()?.removeSuffix("/").orEmpty()))?.groupValues?.get(1)?.toLongOrNull()
            if (other != null) model.nav.follow(other) else if ("://" in url || url.startsWith("mailto:")) uris.openUri(url)
        },
        transformLinkUrl = { if (it.startsWith("/")) server?.resolve(it)?.toString() ?: it else it },
        transformImageUrl = { if (it.startsWith("/")) server?.resolve(it)?.toString() else it },
    )
}

@Composable
private fun ChecklistSection(card: Card, list: Checklist, editable: Boolean) {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    val motion = CofobTheme.motion
    val done = list.items.count { it.done }
    val progress by animateFloatAsState(if (list.items.isEmpty()) 0f else done.toFloat() / list.items.size, motion.spatialLarge(), label = "progress")
    Column(Modifier.animateContentSize(motion.spatialLarge()), Arrangement.spacedBy(metrics.space1)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            EditableText(
                list.name,
                { model.perform(EditChecklist(card.id, list.id, ChecklistEdit.Rename(it))) },
                "Name of the checklist",
                CfTypography.textLg.copy(color = CofobTheme.colors.textStrong, fontWeight = FontWeight.Medium),
                Modifier.weight(1f),
                enabled = editable,
            )
            Text("$done/${list.items.size}", color = CofobTheme.colors.textMuted, style = CfTypography.textSm)
            if (editable) CfIconButton(
                {
                    val delete = { model.perform(DeleteChecklist(card.id, list.id)) }
                    if (list.items.isEmpty()) delete() else model.ask("Delete \"${list.name}\"?", null, "Delete", delete)
                },
                "Delete ${list.name}",
                variant = CfButtonVariant.Ghost,
                size = CfIconButtonSize.Sm,
            ) { Glyph(R.drawable.ic_trash_2, 16.dp) }
        }
        CfProgress(progress, Modifier.fillMaxWidth(), showValue = false)
        list.items.forEach { item ->
            val id = item.id ?: return@forEach
            key(id) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(metrics.space2)) {
                    CfCheckbox(item.done, { model.perform(CheckItem(card.id, id, it)) }, item.text, enabled = editable, labelHidden = true)
                    EditableText(
                        item.text,
                        { model.perform(EditChecklist(card.id, list.id, ChecklistEdit.Text(id, it))) },
                        "Item",
                        CfTypography.textMd.copy(color = if (item.done) CofobTheme.colors.textMuted else CofobTheme.colors.text),
                        Modifier.weight(1f),
                        canBeEmpty = true,
                        enabled = editable,
                    )
                    if (editable) CfIconButton(
                        { model.perform(EditChecklist(card.id, list.id, ChecklistEdit.Text(id, ""))) },
                        "Delete ${item.text}",
                        variant = CfButtonVariant.Ghost,
                        size = CfIconButtonSize.Sm,
                    ) { Glyph(R.drawable.ic_x, 14.dp, CofobTheme.colors.textMuted) }
                }
            }
        }
        if (editable) AddText("Add an item", "What is the next step?") {
            model.perform(EditChecklist(card.id, list.id, ChecklistEdit.Add(temporaryId(), it)))
        }
    }
}

@Composable
private fun Attachments(card: Card, editable: Boolean, comment: Long? = null) {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    val context = LocalContext.current
    val progress by model.repository.progress.collectAsState()
    val uploads = LocalData.current.queue.filter { (it.op as? UploadFile)?.let { op -> op.cardId == card.id && op.commentId == comment } == true }
    val files = card.files.filter { it.commentId == comment }
    if (files.isEmpty() && uploads.isEmpty()) return
    val pictures = files.filter { it.isPicture }
    var open by remember { mutableStateOf<Int?>(null) }
    fun url(id: Long) = model.api?.url("/attachments/$id/file")?.toString()
    Column(verticalArrangement = Arrangement.spacedBy(metrics.space2)) {
        if (comment == null) CfHeading("Attachments", level = 2, size = CfHeadingSize.Sm)
        if (pictures.isNotEmpty()) {
            Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(metrics.space2)) {
                pictures.forEachIndexed { index, picture ->
                    Column(Modifier.width(132.dp)) {
                        AsyncImage(
                            url(picture.id),
                            picture.name,
                            Modifier.fillMaxWidth().height(96.dp).clip(RoundedCornerShape(metrics.radiusMd)).background(CofobTheme.colors.surfaceMuted).clickable { open = index },
                            contentScale = ContentScale.Crop,
                        )
                        if (editable && comment == null) CfButton(
                            { model.update(card, CardPatch(cover = if (card.cover == picture.id) 0 else picture.id)) },
                            variant = CfButtonVariant.Ghost,
                            size = CfSize.Sm,
                        ) { Text(if (card.cover == picture.id) "Remove cover" else "Use as cover") }
                    }
                }
            }
            CfLightbox(pictures.map { CfLightboxImage(it.name, it.name) { rememberAsyncImagePainter(url(it.id)) } }, open, { open = it })
        }
        CfAttachmentList(
            uploads.map { pending ->
                val op = pending.op as UploadFile
                CfAttachment("upload-${pending.seq}", op.name, op.size, progress = (progress[op.id] ?: 0f).takeIf { pending.error == null }, error = pending.error)
            } + files.map { CfAttachment("${it.id}", it.name, it.size) },
            onClick = { id -> files.find { "${it.id}" == id }?.let { file -> model.online { openFile(context, it, file) } } },
            onRemove = if (!editable) null else ({ id ->
                val file = files.find { "${it.id}" == id }
                if (file == null) model.repository.discard(id.substringAfter('-').toLong())
                else model.ask("Delete ${file.name}?", "This cannot be undone.", "Delete") { model.perform(DeleteFile(card.id, file.id)) }
            }),
            onRetry = { model.repository.retry(it.substringAfter('-').toLong()) },
        )
    }
}

/** The address of a card on this server, as in the browser. */
private val CARD_LINK = Regex("""^/[^?#]*\?(?:.*&)?card=(\d+)""")

/** Cards with a link to this one. The device has the newest state, and only the server has the cards of the archive. */
@Composable
private fun MentionedIn(card: Card, remote: List<Card>) {
    val model = LocalModel.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    val own = remember(state.cards, card.id) { state.mentionedIn(card.id) }
    val cards = own + remote.filter { it.archived && it.id !in state.cards }
    if (cards.isEmpty()) return
    Column(verticalArrangement = Arrangement.spacedBy(metrics.space1)) {
        CfHeading("Mentioned in", level = 2, size = CfHeadingSize.Sm)
        cards.forEach { other ->
            key(other.id) {
                Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(metrics.radiusMd)).clickable { model.nav.follow(other.id) }.padding(vertical = metrics.space2)) {
                    DoneText(other.title, other.done)
                    Text(
                        "#${other.id}, ${state.placeOf(other)}${if (other.archived) ", archived" else ""}",
                        color = CofobTheme.colors.textMuted,
                        style = CfTypography.textSm,
                    )
                }
            }
        }
    }
}

/** The address behind the name of a person in a text. It leads nowhere. */
private const val PERSON_LINK = "/@"

/** Cards for the text after a `#` in a comment, and people for an `@`. */
@Composable
private fun rememberCardSuggestions(card: Card): List<CfMessageSuggestions> {
    val state by rememberUpdatedState(LocalState.current)
    return remember(card.id) {
        listOf(
            CfMessageSuggestions("#", "Cards") { query ->
                val found = if (query.isBlank()) state.cards.values.sortedByDescending { it.updatedAt } else search(state, query).map { it.card }
                found.filter { it.id != card.id && it.id > 0 }.take(8).map {
                    CfMessageSuggestion("${it.id}", it.title, "#${it.id}, ${state.placeOf(it)}", "#${it.id}")
                }
            },
            CfMessageSuggestions("@", "People") { query ->
                val text = query.lowercase()
                state.peopleOf(state.boardOf(card)).filter { text in it.name.lowercase() || it.handle.startsWith(text) }.take(8).map {
                    CfMessageSuggestion("${it.id}", it.name, "@${it.handle}", "@${it.handle}")
                }
            },
        )
    }
}

/** A person, or a program that works for a person. */
internal fun nameOf(actor: String, author: Person?, me: User?): String {
    val person = author?.takeIf { it.id != me?.id }?.name
    val program = when {
        actor == "auto" -> return "Automation"
        actor == "google" -> "Google"
        actor.startsWith("mcp:") -> actor.removePrefix("mcp:")
        else -> return person ?: if (actor == "ui") "You" else actor.removePrefix("@")
    }
    return if (person == null) program else "$program for $person"
}

@Composable
private fun Comments(card: Card, role: Role) {
    val model = LocalModel.current
    val context = LocalContext.current
    val limit = LocalState.current.maxUpload
    // Files for the next comment. They go out after its text.
    var chosen by rememberSaveable(card.id) { mutableStateOf(emptyList<Uri>()) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { chosen = (chosen + it).distinct() }
    val metrics = CofobTheme.metrics
    Column(Modifier.animateContentSize(CofobTheme.motion.spatialLarge()), Arrangement.spacedBy(metrics.space3)) {
        CfHeading("Comments", level = 2, size = CfHeadingSize.Sm)
        card.discussion.forEach { key(it.id) { CommentRow(card, it, role) } }
        if (role < Role.Commenter) {
            if (card.discussion.isEmpty()) Text("No comments", color = CofobTheme.colors.textMuted, style = CfTypography.textSm)
        } else CfMessageComposer(
            { body ->
                val id = temporaryId()
                try {
                    val uploads = chosen.map { prepareUpload(context, card.id, it, limit, id) }
                    model.perform(CreateComment(id, card.id, body, now(), uploads.isNotEmpty()))
                    uploads.forEach(model::perform)
                    chosen = emptyList()
                    true
                } catch (error: IOException) {
                    model.toasts.show(error.message ?: "The file cannot be read", tone = CfTone.Danger)
                    false
                }
            },
            Modifier.fillMaxWidth(),
            label = "New comment",
            placeholder = "Write a comment",
            sendLabel = "Add comment",
            allowEmpty = chosen.isNotEmpty(),
            header = if (chosen.isEmpty()) null else ({
                CfAttachmentList(
                    chosen.map { CfAttachment("$it", context.contentResolver.nameOf(it)) },
                    onRemove = { id -> chosen = chosen.filter { "$it" != id } },
                )
            }),
            actions = {
                CfIconButton({ picker.launch(arrayOf("*/*")) }, "Add files to the comment", variant = CfButtonVariant.Ghost, size = CfIconButtonSize.Sm) {
                    Glyph(R.drawable.ic_paperclip, 16.dp)
                }
            },
            onFiles = { chosen = (chosen + it).distinct() },
            suggestions = rememberCardSuggestions(card),
        )
    }
}

@Composable
private fun CommentRow(card: Card, comment: Comment, role: Role) {
    val model = LocalModel.current
    val state = LocalState.current
    val mine = state.isMine(comment) && role >= Role.Commenter
    val metrics = CofobTheme.metrics
    val muted = CofobTheme.colors.textMuted
    var editing by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(metrics.space1)) {
        Row(horizontalArrangement = Arrangement.spacedBy(metrics.space2)) {
            Text(nameOf(comment.actor, comment.author, state.user), color = CofobTheme.colors.textStrong, fontWeight = FontWeight.SemiBold, style = CfTypography.textSm)
            CfRelativeTime(Instant.parse(comment.createdAt), locale = Locale.ENGLISH)
            if (comment.editedAt != null) Text("edited", color = muted, style = CfTypography.textSm)
        }
        AnimatedContent(editing, label = "comment") { isEditing ->
            if (isEditing) {
                Column {
                    CfMessageComposer(
                        { body ->
                            if (body != comment.body) model.perform(UpdateComment(card.id, comment.id, body, now()))
                            editing = false
                            true
                        },
                        Modifier.fillMaxWidth(),
                        rememberTextFieldState(comment.body),
                        "Comment",
                        sendLabel = "Save",
                        allowEmpty = card.files.any { it.commentId == comment.id },
                        suggestions = rememberCardSuggestions(card),
                    )
                    CfButton({ editing = false }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) { Text("Cancel") }
                }
            } else {
                Column {
                    if (comment.body.isNotEmpty()) MarkdownText(card, comment.body)
                    Attachments(card, mine || role == Role.Admin, comment.id)
                    Row {
                        if (mine) CfButton({ editing = true }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) { Text("Edit") }
                        if (mine || role == Role.Admin) CfButton({
                            model.ask("Delete the comment?", null, "Delete") { model.perform(DeleteComment(card.id, comment.id)) }
                        }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) { Text("Delete") }
                    }
                }
            }
        }
    }
}

@Composable
private fun History(history: List<Activity>) {
    val me = LocalState.current.user
    val dates = LocalDates.current
    val day = remember { DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(Locale.ENGLISH) }
    CfDisclosure("History (${history.size})") {
        CfTimeline(
            history.map { entry ->
                val time = Instant.parse(entry.createdAt).atZone(ZoneId.systemDefault())
                CfTimelineItem(
                    { Text("${nameOf(entry.actor, entry.author, me)} ${describe(entry) { Due.parse(it)?.let(dates::due) ?: it }}") },
                    { Text("${day.format(time)}, ${dates.time(time.toLocalTime())}") },
                )
            },
        )
    }
}

/** What a change did, after the name of the person or the program. */
internal fun describe(activity: Activity, due: (String) -> String): String {
    val data = activity.data
    val text = when (activity.kind) {
        "created" -> "added the card to ${data["list"]}"
        "renamed" -> "renamed the card from \"${data["from"]}\""
        "described" -> "changed the description"
        "due_changed" -> data["to"]?.let { "set the due date to ${due(it)}" } ?: "removed the due date"
        "labels_changed" -> data["to"]?.ifEmpty { null }?.let { "set the labels to $it" } ?: "removed the labels"
        "assigned" -> data["to"]?.ifEmpty { null }?.let { "gave the card to $it" } ?: "took the card from ${data["from"]}"
        "moved" -> "moved the card from ${data["from"]} to ${data["to"]}"
        "done" -> "marked the card as done"
        "reopened" -> "opened the card again"
        "archived" -> "archived the card"
        "restored" -> "restored the card"
        "checklist_added" -> "added the checklist ${data["name"]}"
        "checklist_deleted" -> "deleted the checklist ${data["name"]}"
        "item_checked" -> "completed ${data["text"]}"
        "item_unchecked" -> "opened ${data["text"]} again"
        "attachment_added" -> "attached ${data["name"]}"
        "attachment_deleted" -> "deleted the file ${data["name"]}"
        else -> activity.kind.replace('_', ' ')
    }
    return text + data["rule"]?.let { " (automation of $it)" }.orEmpty()
}
