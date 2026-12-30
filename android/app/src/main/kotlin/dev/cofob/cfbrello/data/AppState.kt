package dev.cofob.cfbrello.data

import kotlinx.serialization.Serializable

/** Everything that the app shows. */
@Serializable
data class AppState(
    /** The last change of the server in this state. Null before the first synchronization. */
    val revision: Long? = null,
    val maxUpload: Long = 0,
    val mcpUrl: String = "",
    val preferences: Preferences = Preferences(),
    val boards: List<Board> = emptyList(),
    val lists: List<CardList> = emptyList(),
    val labels: List<Label> = emptyList(),
    val cards: Map<Long, Card> = emptyMap(),
) {
    val inbox: CardList? get() = lists.find { it.id == INBOX }

    fun board(id: Long) = boards.find { it.id == id }

    fun list(id: Long) = lists.find { it.id == id }

    fun listsOf(board: Long) = lists.filter { it.boardId == board }

    /** The cards in the order of the list. The server has the same orders, but changes on the device come first. */
    fun cardsOf(list: CardList): List<Card> {
        val cards = list.cardIds.mapNotNull(cards::get)
        // Temporary IDs are negative, and their cards are the newest.
        val byAge = compareBy<Card>({ it.createdAt }, { it.id < 0 }, { it.id })
        return when (list.sortCards) {
            Sort.Manual -> cards
            Sort.Oldest -> cards.sortedWith(byAge)
            Sort.Newest -> cards.sortedWith(byAge.reversed())
            Sort.Due -> cards.sortedWith(compareBy(nullsLast()) { it.due })
        }
    }

    /** The name of the place of a card, for example `Home / Open`. */
    fun placeOf(card: Card): String {
        val list = list(card.listId) ?: return listOfNotNull(card.board, card.list.ifEmpty { null }).joinToString(" / ")
        return listOfNotNull(list.boardId?.let(::board)?.name, list.name).joinToString(" / ")
    }

    /** The new state, or null if the answer refers to cards that are neither here nor in it. */
    fun apply(answer: SyncAnswer): AppState? {
        val shown = answer.lists.flatMapTo(HashSet()) { it.cardIds }
        val known = if (answer.full) emptyMap() else cards.filterKeys { it in shown }
        // A deleted or renamed label does not change the cards that have it.
        val labels = answer.labels.associateBy { it.id }
        val cards = (known + answer.cards.associateBy { it.id }).mapValues { (_, card) -> card.withLabels(labels) }
        if (!cards.keys.containsAll(shown)) return null
        return AppState(
            answer.revision, answer.maxUpload, answer.mcpUrl, answer.preferences,
            answer.boards, answer.lists, answer.labels, cards,
        ).counted()
    }

    /** Boards show the number of their cards, which also changes without the server. */
    fun counted(): AppState {
        val counts = lists.groupBy { it.boardId }.mapValues { (_, lists) -> lists.sumOf { it.cardIds.size } }
        return copy(boards = boards.map { it.copy(cards = counts[it.id] ?: 0) }.sortedByDescending { it.starred })
    }
}

internal fun Card.withLabels(known: Map<Long, Label>): Card {
    val new = labels.mapNotNull { known[it.id] }
    return if (new == labels) this else copy(labels = new)
}

/** Puts an item before another one, or at the end. */
fun <T> List<T>.placed(item: T, before: T?): List<T> {
    val rest = filterTo(ArrayList(size + 1)) { it != item }
    val index = rest.indexOf(before)
    rest.add(if (index < 0) rest.size else index, item)
    return rest
}
