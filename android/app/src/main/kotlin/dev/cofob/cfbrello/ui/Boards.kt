package dev.cofob.cfbrello.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.AppState
import dev.cofob.cfbrello.data.Board
import dev.cofob.cfbrello.data.BoardPatch
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CardList
import dev.cofob.cfbrello.data.CreateCard
import dev.cofob.cfbrello.data.CreateList
import dev.cofob.cfbrello.data.INBOX
import dev.cofob.cfbrello.data.ListPatch
import dev.cofob.cfbrello.data.ListSurface
import dev.cofob.cfbrello.data.Look
import dev.cofob.cfbrello.data.Mark
import dev.cofob.cfbrello.data.MoveList
import dev.cofob.cfbrello.data.Picture
import dev.cofob.cfbrello.data.Role
import dev.cofob.cfbrello.data.Sort
import dev.cofob.cfbrello.data.Takes
import dev.cofob.cfbrello.data.Tone
import dev.cofob.cfbrello.data.UpdateList
import dev.cofob.cfbrello.data.temporaryId
import dev.cofob.design.CfBoardArea
import dev.cofob.design.CfBoardColumn
import dev.cofob.design.CfBoardItem
import dev.cofob.design.CfButton
import dev.cofob.design.CfButtonVariant
import dev.cofob.design.CfCheckbox
import dev.cofob.design.CfContextMenu
import dev.cofob.design.CfDialog
import dev.cofob.design.CfDrawer
import dev.cofob.design.CfDropdownMenu
import dev.cofob.design.CfEmptyState
import dev.cofob.design.CfHeading
import dev.cofob.design.CfHeadingSize
import dev.cofob.design.CfIconButton
import dev.cofob.design.CfIconButtonSize
import dev.cofob.design.CfMenuEntry
import dev.cofob.design.CfMenuItem
import dev.cofob.design.CfMenuItemType
import dev.cofob.design.CfNumberField
import dev.cofob.design.CfOption
import dev.cofob.design.CfSelect
import dev.cofob.design.CfSize
import dev.cofob.design.CfSlider
import dev.cofob.design.CfToastAction
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme
import dev.cofob.design.cfHueColors
import kotlin.math.roundToInt

/** An icon in the header of a page. */
@Composable
fun HeaderButton(icon: Int, label: String, modifier: Modifier = Modifier, onClick: () -> Unit) =
    CfIconButton(onClick, label, modifier, CfButtonVariant.Ghost, size = CfIconButtonSize.Md) { Glyph(icon, 20.dp) }

@Composable
fun PageHeader(title: String, actions: @Composable RowScope.() -> Unit = {}) {
    val metrics = CofobTheme.metrics
    val nav = LocalModel.current.nav
    Row(
        Modifier.fillMaxWidth().padding(metrics.space4, metrics.space3, metrics.space2, metrics.space3),
        Arrangement.spacedBy(metrics.space1),
        Alignment.CenterVertically,
    ) {
        CfHeading(title, Modifier.weight(1f), 1, CfHeadingSize.Lg)
        actions()
        Bell()
        HeaderButton(R.drawable.ic_search, "Search") { nav.search = true }
    }
}

@Composable
fun BoardsPage() {
    val model = LocalModel.current
    val nav = model.nav
    Box(Modifier.fillMaxSize()) {
        AllBoards()
        Morph(nav.board, { model.boundsOf("board-$it") }, { nav.board = null }, canGoBack = nav.card == null && !nav.search) { BoardPage(it) }
    }
}

@Composable
private fun AllBoards() {
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    val motion = CofobTheme.motion
    /** The team for the new board, or null for a board of only this person. */
    var creating by remember { mutableStateOf<NewBoard?>(null) }
    val guest = state.boards.filter { board -> board.teamId != null && state.teams.none { it.id == board.teamId } }
    val own = state.boards.filter { it.teamId == null }
    Column(Modifier.fillMaxSize()) {
        PageHeader("Boards") {
            if (state.boards.isNotEmpty()) HeaderButton(R.drawable.ic_plus, "New board") { creating = NewBoard(null) }
        }
        if (state.boards.isEmpty() && state.teams.isEmpty()) {
            Box(Modifier.fillMaxSize(), Alignment.Center) {
                CfEmptyState("No boards", description = "A board has lists, and a list has cards.", action = {
                    CfButton({ creating = NewBoard(null) }) { Text("Create a board") }
                })
            }
        }
        LazyVerticalGrid(
            GridCells.Adaptive(200.dp),
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(metrics.space4, 0.dp, metrics.space4, metrics.space8),
            horizontalArrangement = Arrangement.spacedBy(metrics.space3),
            verticalArrangement = Arrangement.spacedBy(metrics.space3),
        ) {
            fun tiles(boards: List<Board>) = items(boards, { it.id }) { board ->
                BoardTile(board, Modifier.animateItem(motion.effects(), motion.spatial(), motion.effects()))
            }
            tiles(own)
            state.teams.forEach { team ->
                item("team-${team.id}", { GridItemSpan(maxLineSpan) }) { TeamHeading(team) { creating = NewBoard(team.id) } }
                tiles(state.boards.filter { it.teamId == team.id })
            }
            if (guest.isNotEmpty()) {
                item("guest", { GridItemSpan(maxLineSpan) }) { CfHeading("Shared with you", Modifier.padding(top = metrics.space2), 2, CfHeadingSize.Sm) }
                tiles(guest)
            }
        }
    }
    creating?.let { BoardDialog(null, it.team) { creating = null } }
}

private data class NewBoard(val team: Long?)

@Composable
private fun BoardTile(board: Board, modifier: Modifier) {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    val colors = CofobTheme.colors
    val shape = RoundedCornerShape(metrics.radiusXl)
    var renaming by remember { mutableStateOf(false) }
    var sharing by remember { mutableStateOf(false) }
    CfContextMenu(boardMenu(board), { boardAction(model, board, it.id, { renaming = true }, { sharing = true }) }, "Actions for ${board.name}", modifier) {
        Box(
            Modifier
                .fillMaxWidth()
                .height(112.dp)
                .onPlaced { model.place("board-${board.id}", it) }
                .clip(shape)
                .border(1.dp, cfHueColors(board.color.hue).solid.copy(alpha = 0.35f), shape)
                .clickable { model.nav.board = board.id },
        ) {
            Backdrop(board, Modifier.fillMaxSize())
            Column(Modifier.fillMaxSize().padding(metrics.space4, metrics.space4, metrics.space2, metrics.space2)) {
                Text(
                    board.name,
                    Modifier.quiet(board),
                    colors.textStrong,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    style = CfTypography.textLg,
                )
                Row(Modifier.weight(1f).fillMaxWidth(), verticalAlignment = Alignment.Bottom) {
                    Text(
                        if (board.cards == 1) "1 card" else "${board.cards} cards",
                        Modifier.padding(bottom = metrics.space2).quiet(board),
                        if (board.isStrong) colors.textStrong else colors.textMuted,
                        style = CfTypography.textSm,
                    )
                    if (board.public) Glyph(R.drawable.ic_globe, 14.dp, colors.textMuted, Modifier.padding(metrics.space2).semantics { contentDescription = "Public" })
                    Box(Modifier.weight(1f))
                    StarButton(board)
                }
            }
        }
    }
    if (renaming) BoardDialog(board) { renaming = false }
    if (sharing) ShareDialog(board) { sharing = false }
}

/** Text on a strong background needs a quiet surface. */
@Composable
private fun Modifier.quiet(board: Board): Modifier {
    if (!board.isStrong) return this
    val metrics = CofobTheme.metrics
    return background(CofobTheme.colors.surfaceRaised.copy(alpha = 0.82f), RoundedCornerShape(metrics.radiusMd)).padding(horizontal = metrics.space2)
}

@Composable
private fun StarButton(board: Board) {
    val model = LocalModel.current
    CfIconButton(
        { model.update(board, BoardPatch(starred = !board.starred)) },
        if (board.starred) "Remove the star from ${board.name}" else "Star ${board.name}",
        variant = CfButtonVariant.Ghost,
        size = CfIconButtonSize.Sm,
    ) {
        Glyph(if (board.starred) R.drawable.ic_star_filled else R.drawable.ic_star, 18.dp, if (board.starred) CofobTheme.colors.warning else CofobTheme.colors.textMuted)
    }
}

private fun colorMenu(selected: Tone) = CfMenuItem(
    "color",
    "Color",
    submenu = Tone.entries.map { CfMenuItem("color:${it.name}", it.name, type = CfMenuItemType.Radio, checked = it == selected) },
)

private fun colorOf(id: String) = Tone.entries.find { "color:${it.name}" == id }

private fun boardMenu(board: Board): List<CfMenuEntry> {
    val (star, share) = CfMenuItem("star", if (board.starred) "Remove the star" else "Star") to CfMenuItem("share", "Share")
    if (board.role != Role.Admin) return listOf(star, share)
    return listOf(star, share, CfMenuItem("rename", "Rename"), colorMenu(board.color), CfMenuItem("archive", "Archive", destructive = true))
}

private fun boardAction(model: AppModel, board: Board, id: String, rename: () -> Unit, share: () -> Unit) {
    when (id) {
        "star" -> model.update(board, BoardPatch(starred = !board.starred))
        "rename" -> rename()
        "share" -> share()
        "archive" -> model.archive(board)
        else -> colorOf(id)?.let { model.update(board, BoardPatch(color = it)) }
    }
}

private fun sortMenu(selected: Sort) = CfMenuItem(
    "sort",
    "Sort cards",
    submenu = Sort.entries.map { CfMenuItem("sort:${it.name}", it.label, type = CfMenuItemType.Radio, checked = it == selected) },
)

private fun sortOf(id: String) = Sort.entries.find { "sort:${it.name}" == id }

/** The button of the filter in the header of a page. */
@Composable
private fun FilterButton(filter: CardFilter) {
    var open by remember { mutableStateOf(false) }
    val count = filter.count
    CfIconButton(
        { open = true },
        if (count == 0) "Filter cards" else "Filter cards ($count)",
        variant = if (count == 0) CfButtonVariant.Ghost else CfButtonVariant.Primary,
    ) { Glyph(R.drawable.ic_funnel, 20.dp) }
    if (open) FilterDrawer(filter) { open = false }
}

@Composable
private fun FilterDrawer(filter: CardFilter, onDismiss: () -> Unit) {
    val nav = LocalModel.current.nav
    val state = LocalState.current
    val chosen = filter.labels
    val people = state.peopleOf(filter.board)
    fun toggle(id: Long) {
        nav.filter = filter.copy(labels = if (id in chosen) chosen - id else chosen + id)
    }
    fun togglePerson(id: Long) {
        nav.filter = filter.copy(people = if (id in filter.people) filter.people - id else filter.people + id)
    }
    CfDrawer(onDismiss, "Filter cards", footer = {
        if (filter.count > 0) CfButton({ nav.filter = null }, variant = CfButtonVariant.Ghost) { Text("Show all cards") }
        CfButton(onDismiss) { Text("Done") }
    }) {
        Column(verticalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space1)) {
            if (people.size > 1) {
                CfHeading("People", level = 2, size = CfHeadingSize.Sm)
                people.forEach { person -> CfCheckbox(person.id in filter.people, { togglePerson(person.id) }, if (person.id == state.user?.id) "${person.name} (you)" else person.name) }
                CfCheckbox(NONE in filter.people, { togglePerson(NONE) }, "Nobody")
                CfHeading("Labels", Modifier.padding(top = CofobTheme.metrics.space3), 2, CfHeadingSize.Sm)
            }
            state.labelsFor(filter.board).forEach { label ->
                CfCheckbox(label.id in chosen, { toggle(label.id) }, Modifier.fillMaxWidth()) { LabelChip(label) }
            }
            CfCheckbox(NONE in chosen, { toggle(NONE) }, "No labels")
        }
    }
}

/** The columns of lists. Their IDs stay when the server gives the real ones, so that nothing jumps. */
@Composable
private fun rememberColumns(lists: List<CardList>, filter: CardFilter): Pair<List<CfBoardColumn>, (String) -> Long> {
    val model = LocalModel.current
    val data = LocalData.current
    val state = data.shown
    val names = remember(data.aliases) { data.aliases.entries.associate { (old, new) -> new to old } }
    fun key(id: Long) = (names[id] ?: id).toString()
    val columns = remember(state.cards, lists, filter, names, state.labels, state.boards, state.members, state.preferences.hideDone, state.preferences.hideCovers) {
        lists.map { list ->
            val cards = state.visibleCards(list, filter)
            CfBoardColumn(
                key(list.id),
                list.name,
                cards.map { card ->
                    CfBoardItem(
                        key(card.id),
                        card.title,
                        onClick = { model.nav.card = card.id },
                        menu = if (state.canEdit(list)) ({ cardMenu(state, card) }) else null,
                        onMenuSelect = { cardAction(model, card, it.id) },
                        media = if (card.cover == null || state.preferences.hideCovers) null else ({ Cover(card) }),
                        showLabel = false,
                        content = { CardTile(card) },
                    )
                },
                list.color.hue,
            )
        }
    }
    return columns to { model.repository.resolve(it.toLong()) }
}

/** The Inbox next to a board shows all its cards, so that they can go there. */
private fun AppState.visibleCards(list: CardList, filter: CardFilter?): List<Card> {
    val own = filter?.takeIf { it.board == list.boardId }
    return cardsOf(list).filter { (!preferences.hideDone || !it.done) && own?.passes(it) != false }
}

@Composable
fun InboxPage() {
    val state = LocalState.current
    val model = LocalModel.current
    val inbox = state.inbox ?: return
    val filter = model.nav.filterOf(null, state)
    val (columns, resolve) = rememberColumns(listOf(inbox), filter)
    CfBoardArea(columns, { move -> model.move(resolve(move.id), resolve(move.column), move.before?.let(resolve)) }, Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize(), Alignment.TopCenter) {
            Column(
                INBOX.toString(),
                Modifier.widthIn(max = 576.dp).padding(CofobTheme.metrics.space3),
                emptyLabel = if (filter.count == 0) "Nothing here" else "No cards for this filter",
                header = { ListHeader(inbox, filter) },
                footer = { NewCard(inbox, filter) },
            )
        }
    }
}

@Composable
private fun BoardPage(id: Long) {
    val model = LocalModel.current
    val state = LocalState.current
    val board = state.board(model.repository.resolve(id))
    if (board == null) {
        Box(Modifier.fillMaxSize(), Alignment.Center) {
            CfEmptyState("No such board", description = "It is archived or deleted, or you have no access.", action = { CfButton({ model.nav.board = null }) { Text("All boards") } })
        }
        return
    }
    val lists = state.listsOf(board.id)
    val filter = model.nav.filterOf(board.id, state)
    val (columns, resolve) = rememberColumns(listOfNotNull(state.inbox) + lists, filter)
    val settings by model.app.settings.values.collectAsState()
    val motion = CofobTheme.motion
    // The Inbox is next to the board if there is space for both. An open card needs its place. This does not use the width
    // of the board, which changes during the animation of the card.
    val inbox = state.inbox.takeIf { LocalWindowInfo.current.containerDpSize.width >= if (model.nav.card == null) 880.dp else 1200.dp }
    val alpha = if (state.preferences.listSurface == ListSurface.Glass) 0.62f else 1f
    Box(Modifier.fillMaxSize()) {
        Backdrop(board, Modifier.fillMaxSize())
        CfBoardArea(
            columns,
            { move -> model.move(resolve(move.id), resolve(move.column), move.before?.let(resolve)) },
            Modifier.fillMaxSize(),
            // Viewers cannot pick up a list.
            if (state.can(board.id, Role.Editor)) ({ move -> model.perform(MoveList(resolve(move.id), move.before?.let(resolve))) }) else null,
        ) {
            Row {
                AnimatedVisibility(
                    inbox != null && settings.showInbox,
                    enter = expandHorizontally(motion.spatialLarge(), Alignment.End) + fadeIn(motion.effects()),
                    exit = shrinkHorizontally(motion.spatialLarge(), Alignment.End) + fadeOut(motion.effects()),
                ) {
                    // A card from the Inbox needs the space of the board and not of the Inbox.
                    val away = drag?.let { it.from == INBOX.toString() && it.over != it.from } == true
                    val shift by animateFloatAsState(if (away) 1f else 0f, motion.spatialLarge(), label = "inbox")
                    Row(Modifier.movesAside { shift }) {
                        Column(
                            INBOX.toString(),
                            Modifier.widthIn(max = 304.dp).padding(CofobTheme.metrics.space3),
                            emptyLabel = "Nothing here",
                            header = { state.inbox?.let { ListHeader(it, null) } },
                            footer = { state.inbox?.let { NewCard(it, null) } },
                        )
                        VerticalDivider(Modifier.fillMaxHeight(), color = CofobTheme.colors.border)
                    }
                }
                Column(Modifier.weight(1f)) {
                    BoardHeader(board, filter, canShowInbox = inbox != null)
                    Columns(
                        Modifier.weight(1f).fillMaxWidth(),
                        this@CfBoardArea.columns.map { it.id }.filter { it != INBOX.toString() },
                        state.preferences.listWidth.dp.dp,
                        surfaceAlpha = alpha,
                        header = { column -> lists.find { it.id == resolve(column.id) }?.let { ListHeader(it, filter) } },
                        footer = { column -> lists.find { it.id == resolve(column.id) }?.let { NewCard(it, filter) } },
                        end = {
                            if (state.can(board.id, Role.Editor)) AddText("Add a list", "Name of the list", Modifier.quiet(board).widthIn(max = 280.dp)) {
                                model.perform(CreateList(temporaryId(), board.id, it))
                            }
                        },
                    )
                }
            }
        }
    }
}

/** Goes a part of its width to the start and becomes transparent. The content next to it gets the space. */
private fun Modifier.movesAside(progress: () -> Float) = clipToBounds()
    .layout { measurable, constraints ->
        val placeable = measurable.measure(constraints)
        val hidden = (placeable.width * ASIDE * progress()).roundToInt()
        layout(placeable.width - hidden, placeable.height) { placeable.placeRelative(-hidden, 0) }
    }
    .graphicsLayer { alpha = 1 - (1 - ASIDE_ALPHA) * progress() }

private const val ASIDE = 0.5f
private const val ASIDE_ALPHA = 0.45f

@Composable
private fun BoardHeader(board: Board, filter: CardFilter, canShowInbox: Boolean) {
    val model = LocalModel.current
    val settings by model.app.settings.values.collectAsState()
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    var choosing by remember { mutableStateOf(false) }
    var acting by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var painting by remember { mutableStateOf(false) }
    var sharing by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().padding(metrics.space2, metrics.space2, metrics.space2, 0.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Next to the Inbox, so that people see what it does.
        if (canShowInbox) {
            val label = if (settings.showInbox) "Hide the Inbox" else "Show the Inbox"
            val variant = if (settings.showInbox) CfButtonVariant.Secondary else CfButtonVariant.Ghost
            CfIconButton({ model.app.settings.change { it.copy(showInbox = !it.showInbox) } }, label, variant = variant) { Glyph(R.drawable.ic_inbox) }
        }
        HeaderButton(R.drawable.ic_arrow_left, "All boards") { model.nav.board = null }
        Box(Modifier.weight(1f)) {
            Row(
                Modifier.clip(RoundedCornerShape(metrics.radiusMd)).clickable { choosing = true }.quiet(board).padding(metrics.space1),
                Arrangement.spacedBy(metrics.space1),
                Alignment.CenterVertically,
            ) {
                CfHeading(board.name, Modifier.weight(1f, fill = false), 1, CfHeadingSize.Sm, maxLines = 1)
                Glyph(R.drawable.ic_chevron_down, 16.dp)
            }
            CfDropdownMenu(
                choosing,
                { choosing = false },
                state.boards.map { CfMenuItem("${it.id}", it.name, type = CfMenuItemType.Radio, checked = it.id == board.id) },
                { model.nav.board = it.id.toLong() },
            )
        }
        FilterButton(filter)
        HeaderButton(if (board.public) R.drawable.ic_globe else R.drawable.ic_share_2, if (board.public) "Share (public)" else "Share") { sharing = true }
        if (board.role == Role.Admin) HeaderButton(R.drawable.ic_palette, "Background") { painting = true }
        HeaderButton(R.drawable.ic_search, "Search") { model.nav.search = true }
        Box {
            HeaderButton(R.drawable.ic_ellipsis, "Board actions") { acting = true }
            CfDropdownMenu(acting, { acting = false }, boardMenu(board), { boardAction(model, board, it.id, { renaming = true }, { sharing = true }) })
        }
    }
    if (renaming) BoardDialog(board) { renaming = false }
    if (sharing) ShareDialog(board) { sharing = false }
    if (painting) BackgroundDrawer(board) { painting = false }
}

/** The background of a board. Each choice shows at once. */
@Composable
private fun BackgroundDrawer(board: Board, onDismiss: () -> Unit) {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    val context = LocalContext.current
    var pictures by remember { mutableStateOf(emptyList<Picture>()) }
    var uploading by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { model.online { pictures = it.get("/backgrounds") } }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        uploading = true
        model.online { api ->
            try {
                val picture = uploadBackground(context, api, uri)
                pictures = listOf(picture) + pictures
                model.update(board, BoardPatch(imageId = picture.id))
            } finally {
                uploading = false
            }
        }
    }
    CfDrawer(onDismiss, "Background") {
        Column(verticalArrangement = Arrangement.spacedBy(metrics.space4)) {
            ColorPicker(board.color, { model.update(board, BoardPatch(color = it)) })
            FlowRow(horizontalArrangement = Arrangement.spacedBy(metrics.space3), verticalArrangement = Arrangement.spacedBy(metrics.space3)) {
                Look.entries.forEach { look ->
                    Choice(look.name, board.imageId == null && board.style == look, { model.update(board, BoardPatch(style = look)) }) {
                        Backdrop(board.copy(style = look, imageId = null), Modifier.fillMaxSize())
                    }
                }
                pictures.forEach { picture ->
                    Choice(picture.name, board.imageId == picture.id, { model.update(board, BoardPatch(imageId = picture.id)) }, onDelete = {
                        model.ask("Delete this image?", "Boards with it show their color again.", "Delete") {
                            model.online {
                                it.delete("/backgrounds/${picture.id}")
                                pictures = pictures - picture
                            }
                        }
                    }) {
                        AsyncImage(model.api?.url("/images/${picture.id}")?.toString(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                    }
                }
            }
            CfButton(
                { picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
                variant = CfButtonVariant.Secondary,
                loading = uploading,
            ) { Text("Upload an image") }
            if (board.imageId != null) {
                var dim by remember(board.dim) { mutableFloatStateOf(board.dim.toFloat()) }
                CfSlider(dim, { dim = it }, "Fade the image", valueRange = 0f..90f, step = 5f, formatValue = { "${it.toInt()}%" }, onValueCommit = {
                    model.update(board, BoardPatch(dim = dim.toInt()))
                })
            }
        }
    }
}

@Composable
private fun Choice(name: String, selected: Boolean, onClick: () -> Unit, onDelete: (() -> Unit)? = null, picture: @Composable () -> Unit) {
    val metrics = CofobTheme.metrics
    val colors = CofobTheme.colors
    val shape = RoundedCornerShape(metrics.radiusMd)
    Column(Modifier.widthIn(max = 88.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(
            Modifier
                .fillMaxWidth()
                .aspectRatio(1.5f)
                .clip(shape)
                .border(if (selected) 3.dp else 1.dp, if (selected) colors.accent else colors.border, shape)
                .clickable(onClickLabel = name, onClick = onClick),
        ) {
            picture()
            if (onDelete != null) {
                CfIconButton(onDelete, "Delete $name", Modifier.align(Alignment.TopEnd), size = CfIconButtonSize.Xs) { Glyph(R.drawable.ic_x, 12.dp) }
            }
        }
        Text(name, maxLines = 1, overflow = TextOverflow.Ellipsis, style = CfTypography.textXs, color = colors.textMuted)
    }
}

@Composable
private fun ListHeader(list: CardList, filter: CardFilter?) {
    val model = LocalModel.current
    val metrics = CofobTheme.metrics
    val isInbox = list.id == INBOX
    var open by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var automating by remember { mutableStateOf(false) }
    Row(
        Modifier.padding(metrics.space4, metrics.space1, metrics.space1, 0.dp).heightIn(min = 44.dp),
        Arrangement.spacedBy(metrics.space2),
        Alignment.CenterVertically,
    ) {
        CfHeading(list.name, Modifier.weight(1f), 2, CfHeadingSize.Sm, maxLines = 2)
        if (list.markCards != Mark.Keep || list.addLabelId != null || list.collectsDone || list.archiveAfterDays != null || list.takesDue != Takes.None) {
            Glyph(R.drawable.ic_zap, 14.dp, CofobTheme.colors.textMuted)
        }
        if (list.sortCards != Sort.Manual) {
            Glyph(R.drawable.ic_arrow_up_down, 14.dp, CofobTheme.colors.textMuted, Modifier.semantics { contentDescription = "Sorted: ${list.sortCards.label}" })
        }
        val count = if (filter == null || filter.count == 0) "" else "${LocalState.current.visibleCards(list, filter).size}/"
        Text("$count${list.cardIds.size}", color = CofobTheme.colors.textMuted, style = CfTypography.textSm)
        if (isInbox && filter != null) FilterButton(filter)
        if (LocalState.current.canEdit(list)) Box {
            CfIconButton({ open = true }, "Actions for ${list.name}", variant = CfButtonVariant.Ghost, size = CfIconButtonSize.Sm) {
                Glyph(R.drawable.ic_ellipsis, 18.dp)
            }
            val siblings = LocalState.current.listsOf(list.boardId ?: 0)
            val index = siblings.indexOfFirst { it.id == list.id }
            val items = if (isInbox) listOf(sortMenu(list.sortCards)) else listOf(
                CfMenuItem("rename", "Rename"),
                colorMenu(list.color),
                sortMenu(list.sortCards),
                CfMenuItem("rules", "Automations"),
                CfMenuItem("left", "Move left", enabled = index > 0),
                CfMenuItem("right", "Move right", enabled = index < siblings.lastIndex),
                CfMenuItem("archive", "Archive", destructive = true),
            )
            CfDropdownMenu(open, { open = false }, items, { item ->
                when (item.id) {
                    "rename" -> renaming = true
                    "rules" -> automating = true
                    "left" -> model.perform(MoveList(list.id, siblings[index - 1].id))
                    "right" -> model.perform(MoveList(list.id, siblings.getOrNull(index + 2)?.id))
                    "archive" -> {
                        val archive = { model.perform(UpdateList(list.id, ListPatch(archived = true))) }
                        val count = list.cardIds.size
                        if (count == 0) archive() else model.ask(
                            "Archive \"${list.name}\"?",
                            "Its cards ($count) go with it. You can restore the list in the settings.",
                            "Archive",
                            archive,
                        )
                    }
                    else -> {
                        colorOf(item.id)?.let { model.perform(UpdateList(list.id, ListPatch(color = it))) }
                        sortOf(item.id)?.let { model.perform(UpdateList(list.id, ListPatch(sortCards = it))) }
                    }
                }
            })
        }
    }
    if (renaming) NameDialog("Rename the list", list.name, { renaming = false }) { model.perform(UpdateList(list.id, ListPatch(name = it))) }
    if (automating) ListRules(list) { automating = false }
}

@Composable
private fun NewCard(list: CardList, filter: CardFilter?) {
    val model = LocalModel.current
    if (!LocalState.current.canEdit(list)) return
    // The list can give it a label.
    val labels = LocalState.current.labels.filter { it.id == list.addLabelId }
    AddText("Add a card", "What do you want to do?", Modifier.fillMaxWidth().padding(CofobTheme.metrics.space2)) {
        model.perform(CreateCard(temporaryId(), list.id, it, at = now()))
        if (filter?.passes(Card(0, list.id, it, labels = labels)) == false) {
            model.toasts.show("The filter hides the new card", it, action = CfToastAction("Show all cards") { model.nav.filter = null })
        }
    }
}

/** The automations of a list. The server applies them, also to changes of agents. */
@Composable
private fun ListRules(list: CardList, onDismiss: () -> Unit) {
    val model = LocalModel.current
    val labels = LocalState.current.labelsFor(list.boardId)
    var mark by remember { mutableStateOf(list.markCards) }
    var label by remember { mutableStateOf(list.addLabelId ?: 0) }
    var collects by remember { mutableStateOf(list.collectsDone) }
    var archives by remember { mutableStateOf(list.archiveAfterDays != null) }
    var takes by remember { mutableStateOf(list.takesDue) }
    // A list for done cards cannot take cards by their date.
    val forDone = mark == Mark.Done || (collects && mark != Mark.Open)
    var days by remember { mutableStateOf<Double?>((list.archiveAfterDays ?: 14).toDouble()) }
    CfDialog(onDismiss, "Automations of \"${list.name}\"", size = CfSize.Sm, footer = {
        CfButton(onDismiss, variant = CfButtonVariant.Secondary) { Text("Cancel") }
        CfButton({
            val patch = ListPatch(
                markCards = mark,
                addLabelId = label,
                collectsDone = collects && mark != Mark.Open,
                archiveAfterDays = if (archives) days?.toInt()?.coerceIn(1, 3650) ?: 14 else 0,
                takesDue = if (forDone) Takes.None else takes,
            )
            model.perform(UpdateList(list.id, patch))
            onDismiss()
        }) { Text("Save") }
    }) {
        Column(verticalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space4)) {
            CfSelect(
                listOf(CfOption(Mark.Keep, "Keep its state"), CfOption(Mark.Done, "Mark it as done"), CfOption(Mark.Open, "Mark it as not done")),
                mark,
                { mark = it },
                Modifier.fillMaxWidth(),
                label = "When a card comes into this list",
            )
            CfSelect(
                listOf(CfOption(0L, "No label")) + labels.map { CfOption(it.id, it.name) },
                label,
                { label = it },
                Modifier.fillMaxWidth(),
                label = "Add a label to it",
            )
            CfCheckbox(
                collects && mark != Mark.Open,
                { collects = it },
                "Move done cards here",
                enabled = mark != Mark.Open,
                description = "A card of this board comes here when it is marked as done. Only one list can do this.",
            )
            CfSelect(
                Takes.entries.map { CfOption(it, it.label) },
                if (forDone) Takes.None else takes,
                { takes = it },
                Modifier.fillMaxWidth(),
                label = "Take cards by their date",
                hint = "Cards with a date move between the lists that have this rule. Only one list can take the same days.",
                enabled = !forDone,
            )
            CfCheckbox(
                archives,
                { archives = it },
                "Archive cards automatically",
                description = "A card goes to the archive some days after it came into this list. Cards that are here for longer go in a few minutes.",
            )
            if (archives) {
                CfNumberField(days, { days = it }, Modifier.fillMaxWidth(), label = "Days in this list", min = 1.0, max = 3650.0, maxFractionDigits = 0)
            }
        }
    }
}
