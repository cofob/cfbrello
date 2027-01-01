package dev.cofob.cfbrello.data

/**
 * The state after a change, with the same rules as on the server (`src/store/cards.rs`, `src/store/boards.rs`). A change
 * of something that is not there anymore does nothing.
 */
fun reduce(state: AppState, op: Op): AppState = when (op) {
    is CreateBoard -> state.copy(boards = state.boards + Board(op.id, op.name, op.color, teamId = op.teamId, team = state.teams.find { it.id == op.teamId }?.name))
    is UpdateBoard -> state.updateBoard(op)
    is CreateList -> state.copy(lists = state.lists + CardList(op.id, op.boardId, op.name))
    is UpdateList -> state.updateList(op)
    is MoveList -> state.moveList(op)
    is CreateCard -> state.createCard(op)
    is UpdateCard -> state.updateCard(op)
    is MoveCard -> state.moveCard(op)
    is WatchCard -> state.edit(op.id) { it.copy(watching = op.on) }
    is CreateChecklist -> state.edit(op.cardId) { it.copy(checklists = it.checklists + Checklist(op.id, op.name)) }
    is EditChecklist -> state.edit(op.cardId) { card ->
        card.copy(checklists = card.checklists.map { if (it.id == op.id) op.edit.applyTo(it) else it })
    }
    is DeleteChecklist -> state.edit(op.cardId) { card -> card.copy(checklists = card.checklists.filter { it.id != op.id }) }
    is CheckItem -> state.edit(op.cardId) { card ->
        card.copy(
            checklists = card.checklists.map { list ->
                list.copy(items = list.items.map { if (it.id == op.id) it.copy(done = op.done) else it })
            },
        )
    }
    is CreateComment -> state.edit(op.cardId) { it.copy(discussion = it.discussion + Comment(op.id, op.body, createdAt = op.at, author = state.user?.person), watching = true) }
    is UpdateComment -> state.edit(op.cardId) { card ->
        card.copy(discussion = card.discussion.map { if (it.id == op.id) it.copy(body = op.body, editedAt = op.at) else it })
    }
    is DeleteComment -> state.edit(op.cardId) { card -> 
        card.copy(
            discussion = card.discussion.filter { it.id != op.id },
            files = card.files.filter { it.commentId != op.id },
            cover = card.cover.takeIf { cover -> card.files.none { it.id == cover && it.commentId == op.id } },
        )
    }
    // The card shows an upload with its progress, so it is not an attachment yet.
    is UploadFile -> state
    is DeleteFile -> state.edit(op.cardId) { card ->
        card.copy(files = card.files.filter { it.id != op.id }, cover = card.cover.takeIf { it != op.id })
    }
    is CreateLabel -> state.copy(labels = state.labels + Label(op.id, op.name, op.color, op.teamId))
    is UpdateLabel -> state.withLabels(state.labels.map { if (it.id == op.id) it.copy(name = op.name, color = op.color) else it })
    is DeleteLabel -> state.withLabels(state.labels.filter { it.id != op.id }).let { new ->
        new.copy(lists = new.lists.map { if (it.addLabelId == op.id) it.copy(addLabelId = null) else it })
    }
    is SetPreferences -> state.copy(preferences = op.applyTo(state.preferences))
}

private fun AppState.withLabels(new: List<Label>): AppState {
    val known = new.associateBy { it.id }
    return copy(labels = new, cards = cards.mapValues { (_, card) -> card.withLabels(known) })
}

private fun AppState.edit(id: Long, change: (Card) -> Card): AppState {
    val card = cards[id] ?: return this
    return copy(cards = cards + (id to change(card)))
}

private fun AppState.editList(id: Long, change: (CardList) -> CardList) =
    copy(lists = lists.map { if (it.id == id) change(it) else it })

private fun AppState.updateBoard(op: UpdateBoard): AppState {
    val (name, color, starred, archived, style, image, dim) = op.patch
    if (archived == true) {
        val gone = listsOf(op.id)
        return copy(
            boards = boards.filter { it.id != op.id },
            lists = lists - gone.toSet(),
            cards = cards - gone.flatMap { it.cardIds }.toSet(),
        )
    }
    return copy(
        boards = boards.map { old ->
            if (old.id != op.id) return@map old
            old.copy(
                name = name ?: old.name,
                color = color ?: old.color,
                starred = starred ?: old.starred,
                style = style ?: old.style,
                // A new style removes the image.
                imageId = image ?: old.imageId.takeIf { style == null },
                dim = dim ?: old.dim,
            )
        },
    )
}

private fun AppState.updateList(op: UpdateList): AppState {
    val list = list(op.id) ?: return this
    val patch = op.patch
    if (patch.archived == true) return copy(lists = lists - list, cards = cards - list.cardIds.toSet())
    return copy(
        lists = lists.map { old ->
            when {
                old.id == op.id -> old.copy(
                    name = patch.name ?: old.name,
                    color = patch.color ?: old.color,
                    markCards = patch.markCards ?: old.markCards,
                    addLabelId = if (patch.addLabelId == null) old.addLabelId else patch.addLabelId.takeIf { it != 0L },
                    collectsDone = patch.collectsDone ?: old.collectsDone,
                    archiveAfterDays = if (patch.archiveAfterDays == null) old.archiveAfterDays else patch.archiveAfterDays.takeIf { it != 0 },
                    sortCards = patch.sortCards ?: old.sortCards,
                    takesDue = patch.takesDue ?: old.takesDue,
                )
                // Only one list of a board collects the done cards.
                patch.collectsDone == true && old.boardId == list.boardId -> old.copy(collectsDone = false)
                // Only one list of a board takes the same days.
                patch.takesDue == old.takesDue && old.boardId == list.boardId -> old.copy(takesDue = Takes.None)
                else -> old
            }
        },
    )
}

private fun AppState.moveList(op: MoveList): AppState {
    val list = list(op.id) ?: return this
    val own = listsOf(list.boardId ?: return this)
    val moved = own.placed(list, op.before?.let(::list)).iterator()
    return copy(lists = lists.map { if (it.boardId == list.boardId) moved.next() else it })
}

private fun AppState.createCard(op: CreateCard): AppState {
    val list = list(op.listId) ?: return this
    val card = Card(
        op.id, list.id, op.title.trim(), op.due,
        labels = labels.filter { it.id in op.labelIds },
        description = op.description,
        createdAt = op.at,
    )
    val ids = if (op.top) listOf(op.id) + list.cardIds else list.cardIds + op.id
    return copy(cards = cards + (op.id to withRules(card, list))).editList(list.id) { it.copy(cardIds = ids) }
}

private fun AppState.updateCard(op: UpdateCard): AppState {
    val patch = op.patch
    if (patch.archived == false && op.id !in cards && op.restored != null) {
        val card = op.restored.copy(archived = false)
        if (list(card.listId) == null) return this
        return copy(cards = cards + (op.id to card)).editList(card.listId) { it.copy(cardIds = it.cardIds.placed(op.id, null)) }
    }
    val old = cards[op.id] ?: return this
    if (patch.archived == true) {
        return copy(cards = cards - op.id).editList(old.listId) { it.copy(cardIds = it.cardIds - op.id) }
    }
    val new = old.copy(
        title = patch.title?.trim() ?: old.title,
        description = patch.description ?: old.description,
        due = if (patch.due == null) old.due else patch.due.ifEmpty { null },
        start = if (patch.start == null) old.start else patch.start.ifEmpty { null },
        done = patch.done ?: old.done,
        labels = patch.labelIds?.let { ids -> labels.filter { it.id in ids } } ?: old.labels,
        assignees = patch.assigneeIds?.let { ids -> people.filter { it.id in ids } } ?: old.assignees,
        cover = if (patch.cover == null) old.cover else patch.cover.takeIf { it != 0L },
    )
    val changed = copy(cards = cards + (op.id to new))
    val board = list(old.listId)?.boardId
    val collector = lists.find { it.collectsDone && it.boardId != null && it.boardId == board && it.id != old.listId }
    return if (new.done && !old.done && collector != null) changed.place(new, collector, null) else changed
}

private fun AppState.moveCard(op: MoveCard): AppState {
    val card = cards[op.id] ?: return this
    val list = list(op.listId) ?: return this
    return place(card, list, op.before)
}

/** The rules of a list work only for cards that come from another list. */
private fun AppState.place(card: Card, list: CardList, before: Long?): AppState {
    val moved = card.copy(listId = list.id)
    val new = if (card.listId == list.id) card else withRules(if (list(card.listId)?.boardId == list.boardId) moved else adapted(moved, list.boardId), list)
    return copy(
        cards = cards + (card.id to new),
        lists = lists.map { old ->
            when {
                old.id == list.id -> old.copy(cardIds = old.cardIds.placed(card.id, before))
                card.id in old.cardIds -> old.copy(cardIds = old.cardIds - card.id)
                else -> old
            }
        },
    )
}

/** Labels of another person or team get the same ones here, or go away until the server makes them. */
private fun AppState.adapted(card: Card, board: Long?): Card {
    val known = labelsFor(board)
    val people = peopleOf(board).mapTo(HashSet()) { it.id }
    return card.copy(
        labels = card.labels.mapNotNull { label -> known.find { it.id == label.id || it.name == label.name && it.color == label.color } },
        assignees = card.assignees.filter { it.id in people || board == null && it.id == user?.id },
    )
}

private fun AppState.withRules(card: Card, list: CardList): Card {
    val label = labels.find { it.id == list.addLabelId && it !in card.labels }
    return card.copy(
        labels = if (label == null) card.labels else (card.labels + label).sortedBy { it.id },
        done = when (list.markCards) {
            Mark.Keep -> card.done
            Mark.Done -> true
            Mark.Open -> false
        },
    )
}
