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
    /** Null before the first synchronization with a server for several people. */
    val user: User? = null,
    val teams: List<Team> = emptyList(),
    /** Everybody whom this person meets in teams and on boards. */
    val people: List<Person> = emptyList(),
    val members: List<BoardPeople> = emptyList(),
    val unread: Long = 0,
    val mail: Boolean = false,
    val publicBoards: Boolean = true,
) {
    /** Nobody else sees the Inbox. An unknown board is not there anymore. */
    fun can(board: Long?, role: Role) = board == null || (board(board)?.role ?: Role.Viewer) >= role

    fun canEdit(list: CardList) = can(list.boardId, Role.Editor)

    /** The role for a card. The state does not have the boards of cards from the archive. */
    fun roleOf(card: Card): Role = list(card.listId)?.let { list -> if (list.boardId == null) Role.Admin else board(list.boardId)?.role }
        ?: card.role ?: if (card.boardId == null) Role.Admin else board(card.boardId)?.role ?: Role.Viewer

    fun boardOf(card: Card): Long? = list(card.listId)?.boardId ?: card.boardId

    /** Each team has its labels, and each person has own ones for the Inbox and the own boards. */
    fun labelsFor(board: Long?): List<Label> {
        val team = board?.let(::board)?.teamId
        return labels.filter { it.teamId == team }
    }

    /** Guests use the labels of a team, but only its members change them. */
    fun canMakeLabels(board: Long?) = board?.let(::board)?.teamId.let { team -> team == null || teams.any { it.id == team } }

    /** The people who can work on the cards of a board. This person comes first. */
    fun peopleOf(board: Long?): List<Person> {
        val ids = members.find { it.boardId == board }?.userIds.orEmpty()
        return people.filter { it.id in ids }.sortedByDescending { it.id == user?.id }
    }

    /** Whether this person wrote a comment. Older servers have only one person. */
    fun isMine(comment: Comment) = user == null || comment.author?.id == user.id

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
            answer.user, answer.teams, answer.people, answer.members, answer.unread, answer.mail, answer.publicBoards,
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
