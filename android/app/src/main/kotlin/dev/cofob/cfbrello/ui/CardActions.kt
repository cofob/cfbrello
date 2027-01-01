package dev.cofob.cfbrello.ui

import dev.cofob.cfbrello.Due
import dev.cofob.cfbrello.data.AppState
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CardPatch
import dev.cofob.cfbrello.data.MoveCard
import dev.cofob.cfbrello.data.Role
import dev.cofob.cfbrello.withDue
import dev.cofob.design.CfMenuEntry
import dev.cofob.design.CfMenuGroup
import dev.cofob.design.CfMenuItem
import dev.cofob.design.CfMenuItemType
import java.time.Instant
import java.time.LocalDate
import java.time.temporal.ChronoUnit

/** In the format of the server. */
fun now(): String = Instant.now().truncatedTo(ChronoUnit.SECONDS).toString()

/** The actions of a card on a board or in the planner. */
fun cardMenu(state: AppState, card: Card): List<CfMenuEntry> {
    val board = state.boardOf(card)
    // Who only reads a card has no actions for it.
    if (!state.can(board, Role.Editor)) return emptyList()
    val labels = card.labels.mapTo(HashSet()) { it.id }
    val known = state.labelsFor(board)
    val people = state.peopleOf(board)
    val assigned = card.assignees.mapTo(HashSet()) { it.id }
    val lists = state.lists.filter { it.id != card.listId && (it.boardId == null || it.boardId == state.list(card.listId)?.boardId || state.list(card.listId)?.boardId == null) && state.canEdit(it) }
    return listOf(
        CfMenuGroup(
            "edit",
            items = listOfNotNull(
                CfMenuItem("done", if (card.done) "Mark as not done" else "Mark as done"),
                CfMenuItem(
                    "labels",
                    "Labels",
                    enabled = known.isNotEmpty(),
                    submenu = known.map { CfMenuItem("label:${it.id}", it.name, type = CfMenuItemType.Checkbox, checked = it.id in labels) },
                ),
                if (people.isEmpty()) null else CfMenuItem(
                    "people",
                    "People",
                    submenu = people.map { CfMenuItem("person:${it.id}", it.name, type = CfMenuItemType.Checkbox, checked = it.id in assigned) },
                ),
                CfMenuItem(
                    "due",
                    "Due date",
                    // Only Google changes the dates of an event.
                    enabled = !card.isLocked,
                    submenu = listOf(
                        CfMenuItem("due:0", "Today"),
                        CfMenuItem("due:1", "Tomorrow"),
                        CfMenuItem("due:7", "In a week"),
                        CfMenuItem("due:", "No date", enabled = card.due != null),
                    ),
                ),
                CfMenuItem(
                    "move",
                    "Move to",
                    enabled = lists.isNotEmpty(),
                    submenu = lists.map { list ->
                        val board = if (state.list(card.listId)?.boardId == null) list.boardId?.let(state::board)?.name else null
                        CfMenuItem("list:${list.id}", listOfNotNull(board, list.name).joinToString(" / "))
                    },
                ),
            ),
        ),
        CfMenuGroup("end", items = listOf(CfMenuItem("archive", "Archive", destructive = true))),
    )
}

fun cardAction(model: AppModel, card: Card, action: String) {
    val value = action.substringAfter(':', "")
    when (action.substringBefore(':')) {
        "done" -> model.update(card, CardPatch(done = !card.done))
        "archive" -> model.archive(card)
        "list" -> model.perform(MoveCard(card.id, value.toLong(), null))
        "label" -> {
            val id = value.toLong()
            val old = card.labels.map { it.id }
            model.update(card, CardPatch(labelIds = if (id in old) old - id else old + id))
        }
        "person" -> {
            val id = value.toLong()
            val old = card.assignees.map { it.id }
            model.update(card, CardPatch(assigneeIds = if (id in old) old - id else old + id))
        }
        "due" -> {
            // Another day keeps the time.
            val due = value.toLongOrNull()?.let { Due(LocalDate.now().plusDays(it), Due.parse(card.due)?.time) }
            model.update(card, card.withDue(due))
        }
    }
}
