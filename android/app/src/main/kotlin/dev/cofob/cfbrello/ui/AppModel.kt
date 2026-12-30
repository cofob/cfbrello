package dev.cofob.cfbrello.ui

import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInWindow
import dev.cofob.cfbrello.App
import dev.cofob.cfbrello.Dates
import dev.cofob.cfbrello.data.Api
import dev.cofob.cfbrello.data.ApiException
import dev.cofob.cfbrello.data.AppState
import dev.cofob.cfbrello.data.Board
import dev.cofob.cfbrello.data.BoardPatch
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CardPatch
import dev.cofob.cfbrello.data.Data
import dev.cofob.cfbrello.data.MoveCard
import dev.cofob.cfbrello.data.Op
import dev.cofob.cfbrello.data.Sort
import dev.cofob.cfbrello.data.UpdateBoard
import dev.cofob.cfbrello.data.UpdateCard
import dev.cofob.design.CfConfirmState
import dev.cofob.design.CfToastAction
import dev.cofob.design.CfToastState
import dev.cofob.design.CfTone
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** The order is the one of the navigation. */
enum class Page { Inbox, Boards, Planner, Settings }

/** Text that another app shared, or an empty new card. */
data class Draft(val title: String = "", val description: String = "")

/** The page of a filter is a board, or null for the Inbox. A card needs one of the labels. */
data class LabelFilter(val board: Long?, val labels: Set<Long>) {
    fun passes(card: Card) = labels.isEmpty() || if (card.labels.isEmpty()) NO_LABEL in labels else card.labels.any { it.id in labels }
}

/** In a filter, this stands for cards without labels. */
const val NO_LABEL = 0L

/** What the screen shows. The open card is next to or above each page. */
@Stable
class Nav(page: Page = Page.Boards, board: Long? = null, card: Long? = null) {
    var page by mutableStateOf(page)
    var board by mutableStateOf(board)
    private var openCard by mutableStateOf(card)

    /** The cards that led to the open one with their links. */
    private var trail by mutableStateOf(emptyList<Long>())
    var card: Long?
        get() = openCard
        set(value) {
            openCard = value
            trail = emptyList()
        }
    var search by mutableStateOf(false)
    var draft by mutableStateOf<Draft?>(null)
    var filter by mutableStateOf<LabelFilter?>(null)

    /** Opens a card from a link in the open one. */
    fun follow(card: Long) {
        val from = openCard
        if (card == from) return
        openCard = card
        if (from != null) trail = trail + from
    }

    /** Goes to the card with the link, or closes the card. */
    fun back() {
        openCard = trail.lastOrNull()
        trail = trail.dropLast(1)
    }

    /** The filter of a page. Deleted labels do not count, or they would hide all cards. */
    fun filterOf(board: Long?, state: AppState): LabelFilter {
        val chosen = filter?.takeIf { it.board == board }?.labels.orEmpty()
        return LabelFilter(board, chosen.filterTo(HashSet()) { id -> id == NO_LABEL || state.labels.any { it.id == id } })
    }

    companion object {
        val Saver = listSaver<Nav, Long>(
            { listOf(it.page.ordinal.toLong(), it.board ?: 0, it.card ?: 0, it.filter?.board ?: 0) + it.filter?.labels.orEmpty() },
            { saved ->
                val (page, board, card, filtered) = saved
                Nav(Page.entries[page.toInt()], board.takeIf { it != 0L }, card.takeIf { it != 0L }).apply {
                    val labels = saved.drop(4).toSet()
                    if (labels.isNotEmpty()) filter = LabelFilter(filtered.takeIf { it != 0L }, labels)
                }
            },
        )
    }
}

/** What all screens use. */
@Stable
class AppModel(val app: App, val nav: Nav, val toasts: CfToastState, val confirm: CfConfirmState, val scope: CoroutineScope) {
    val repository get() = app.repository
    val api: Api? get() = app.session.api()

    /** The places of tiles, so that a page can grow out of its tile. */
    private val places = mutableMapOf<String, LayoutCoordinates>()

    fun place(key: String, coordinates: LayoutCoordinates) {
        places[key] = coordinates
    }

    fun boundsOf(key: String): Rect? = places[key]?.takeIf { it.isAttached }?.boundsInWindow()?.takeIf { it.width > 0 && it.height > 0 }

    /** Mentioned cards that are not on the device, because they are in the archive. */
    val archived = mutableStateMapOf<Long, Card>()
    private val asked = mutableSetOf<Long>()

    /** Loads mentioned cards. Without a connection, their numbers stay text. */
    suspend fun loadMentioned(ids: Collection<Long>) {
        val wanted = ids.filter { it !in asked }.take(200)
        if (wanted.isEmpty()) return
        try {
            val cards = (api ?: return).get<List<Card>>("/cards?ids=${wanted.joinToString(",")}")
            asked += wanted
            archived += cards.associateBy { it.id }
        } catch (_: ApiException) {
            // The next open card tries again.
        }
    }

    fun perform(op: Op) = repository.perform(op)

    fun update(card: Card, patch: CardPatch) =
        perform(UpdateCard(card.id, patch, oldDescription = card.description.takeIf { patch.description != null }))

    fun update(board: Board, patch: BoardPatch) = perform(UpdateBoard(board.id, patch))

    fun move(card: Long, list: Long, before: Long?) {
        val state = repository.data.value.shown
        val target = state.list(list)
        // A sorted list would put the card back at once.
        if (target != null && target.sortCards != Sort.Manual && card in target.cardIds) {
            toasts.show("\"${target.name}\" sorts its cards", "${target.sortCards.label}. You can change this in its menu.")
        } else {
            perform(MoveCard(card, list, before))
        }
    }

    fun archive(card: Card) {
        update(card, CardPatch(archived = true))
        if (nav.card == card.id) nav.card = null
        toasts.show("Card archived", card.title, action = CfToastAction("Undo") { restore(card) })
    }

    fun restore(card: Card) = perform(UpdateCard(card.id, CardPatch(archived = false), restored = card))

    fun archive(board: Board) {
        update(board, BoardPatch(archived = true))
        if (nav.board == board.id) nav.board = null
        toasts.show("Board archived", board.name, action = CfToastAction("Undo") { update(board, BoardPatch(archived = false)) })
    }

    /** Runs a request that works only with a connection, and shows its error. */
    fun online(request: suspend (Api) -> Unit) {
        scope.launch {
            try {
                request(api ?: return@launch)
            } catch (error: ApiException) {
                toasts.show(error.message.orEmpty(), tone = CfTone.Danger)
            }
        }
    }

    fun ask(title: String, description: String? = null, confirm: String, action: () -> Unit) {
        scope.launch { if (this@AppModel.confirm.ask(title, description, CfTone.Danger, confirm)) action() }
    }
}

val LocalModel = staticCompositionLocalOf<AppModel> { error("No model") }
val LocalData = compositionLocalOf { Data() }
val LocalState = compositionLocalOf { AppState() }
val LocalDates = compositionLocalOf<Dates> { error("No dates") }
