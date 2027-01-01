package dev.cofob.cfbrello.data

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class ReduceTest {
    private val red = Label(1, "Red", Tone.Red)
    private val blue = Label(2, "Blue", Tone.Blue)
    private val state = AppState(
        revision = 5,
        boards = listOf(Board(1, "Home", Tone.Blue, imageId = 9), Board(2, "Work", Tone.Red)),
        lists = listOf(
            CardList(INBOX, null, "Inbox", cardIds = listOf(10)),
            CardList(2, 1, "Open", cardIds = listOf(20, 21, 22)),
            CardList(3, 1, "Done", markCards = Mark.Done, addLabelId = 2, collectsDone = true, cardIds = listOf(30)),
            CardList(4, 1, "Later", markCards = Mark.Open),
            CardList(5, 2, "Work", cardIds = listOf(50)),
        ),
        labels = listOf(red, blue),
        cards = listOf(10L to 1L, 20L to 2L, 21L to 2L, 22L to 2L, 30L to 3L, 50L to 5L)
            .associate { (id, list) -> id to Card(id, list, "Card $id", done = id == 30L) },
    ).counted()

    private fun ids(list: Long, state: AppState) = state.list(list)?.cardIds

    private fun after(vararg ops: Op) = ops.fold(state, ::reduce).counted()

    @Test
    fun listsSortTheirCards() {
        val cards = listOf(
            Card(20, 2, "a", due = "2027-01-05T09:30", createdAt = "2027-01-01T00:00:00Z"),
            Card(21, 2, "b", createdAt = "2027-01-01T00:00:00Z"),
            Card(22, 2, "c", due = "2027-01-05", createdAt = "2026-12-01T00:00:00Z"),
            Card(-5, 2, "new", createdAt = "2027-01-01T00:00:00Z"),
        )
        val start = state.copy(cards = cards.associateBy { it.id }).let { state ->
            state.copy(lists = state.lists.map { if (it.id == 2L) it.copy(cardIds = listOf(21, -5, 20, 22)) else it })
        }
        fun order(sort: Sort) = reduce(start, UpdateList(2, ListPatch(sortCards = sort))).let { it.cardsOf(it.list(2)!!) }.map { it.id }
        assertEquals(listOf(22L, 20L, 21L, -5L), order(Sort.Oldest))
        assertEquals(listOf(-5L, 21L, 20L, 22L), order(Sort.Newest))
        assertEquals(listOf(22L, 20L, 21L, -5L), order(Sort.Due))
        assertEquals(listOf(21L, -5L, 20L, 22L), order(Sort.Manual))
    }

    @Test
    fun cardsMoveAndFollowTheRulesOfTheirNewList() {
        assertEquals(listOf(21L, 20L, 22L), ids(2, after(MoveCard(20, 2, 22))))
        val moved = after(MoveCard(20, 3, 30))
        assertEquals(listOf(20L, 30L), ids(3, moved))
        assertEquals(listOf(21L, 22L), ids(2, moved))
        assertEquals(true to listOf(blue), moved.cards[20]!!.let { it.done to it.labels })
        // In the same list, the rules do not work again.
        assertEquals(emptyList<Label>(), after(MoveCard(30, 3, null)).cards[30]!!.labels)
        assertEquals(false, after(MoveCard(30, 4, null)).cards[30]!!.done)
        assertEquals(listOf(3, 1), moved.boards.map { it.cards }.let { listOf(it[0] - 1, it[1]) })
        assertEquals(state, after(MoveCard(20, 99, null)))
        assertEquals(state, after(MoveCard(99, 2, null)))
    }

    @Test
    fun doneCardsGoToTheListThatCollectsThem() {
        val done = after(UpdateCard(20, CardPatch(done = true)))
        assertEquals(listOf(30L, 20L), ids(3, done))
        assertEquals(listOf(blue), done.cards[20]!!.labels)
        // Not from another board, and not if the card was done before.
        assertEquals(listOf(50L), ids(5, after(UpdateCard(50, CardPatch(done = true)))))
        assertEquals(listOf(10L), ids(INBOX, after(UpdateCard(10, CardPatch(done = true)))))
        assertEquals(3L, after(UpdateCard(30, CardPatch(done = true, title = "New"))).cards[30]!!.listId)
    }

    @Test
    fun newCardsFollowTheRules() {
        val state = after(CreateCard(-1, 3, " New ", top = true, labelIds = listOf(1), due = "2027-01-01"))
        assertEquals(listOf(-1L, 30L), ids(3, state))
        val card = state.cards[-1]!!
        assertEquals(listOf("New", true, listOf(red, blue), "2027-01-01"), listOf(card.title, card.done, card.labels, card.due))
    }

    @Test
    fun emptyValuesRemove() {
        val state = after(
            UpdateCard(20, CardPatch(due = "2027-01-01", cover = 7, labelIds = listOf(1))),
            UpdateCard(20, CardPatch(due = "", cover = 0, labelIds = emptyList())),
        )
        assertEquals(this.state.cards[20], state.cards[20])
        assertNull(after(UpdateList(3, ListPatch(addLabelId = 0))).list(3)!!.addLabelId)
    }

    @Test
    fun theArchiveTakesCardsAndGivesThemBack() {
        val archived = after(UpdateCard(20, CardPatch(archived = true)))
        assertEquals(listOf(21L, 22L) to null, ids(2, archived) to archived.cards[20])
        val back = reduce(archived, UpdateCard(20, CardPatch(archived = false), restored = state.cards[20]))
        assertEquals(listOf(21L, 22L, 20L), ids(2, back))
        assertEquals(setOf(10L, 50L), after(UpdateBoard(1, BoardPatch(archived = true))).cards.keys)
        assertEquals(listOf(1L, 5L), after(UpdateBoard(1, BoardPatch(archived = true))).lists.map { it.id })
        assertNull(after(UpdateList(2, ListPatch(archived = true))).cards[20])
    }

    @Test
    fun listsMoveOnlyOnTheirBoard() {
        assertEquals(listOf(1L, 4L, 2L, 3L, 5L), after(MoveList(4, 2)).lists.map { it.id })
        assertEquals(listOf(1L, 3L, 4L, 2L, 5L), after(MoveList(2, null)).lists.map { it.id })
        val collects = after(UpdateList(2, ListPatch(collectsDone = true)))
        assertEquals(listOf(2L), collects.lists.filter { it.collectsDone }.map { it.id })
        val archives = after(UpdateList(2, ListPatch(archiveAfterDays = 7)))
        assertEquals(7, archives.list(2)!!.archiveAfterDays)
        val takes = after(UpdateList(2, ListPatch(takesDue = Takes.Today)), UpdateList(4, ListPatch(takesDue = Takes.Today)))
        assertEquals(listOf(4L), takes.lists.filter { it.takesDue == Takes.Today }.map { it.id })
        assertEquals(7, reduce(archives, UpdateList(2, ListPatch(color = Tone.Red))).list(2)!!.archiveAfterDays)
        assertNull(reduce(archives, UpdateList(2, ListPatch(archiveAfterDays = 0))).list(2)!!.archiveAfterDays)
    }

    @Test
    fun aNewStyleRemovesThePicture() {
        assertNull(after(UpdateBoard(1, BoardPatch(style = Look.Mesh))).board(1)!!.imageId)
        assertEquals(9L, after(UpdateBoard(1, BoardPatch(dim = 40))).board(1)!!.imageId)
        assertEquals(listOf(2L, 1L), after(UpdateBoard(2, BoardPatch(starred = true))).boards.map { it.id })
    }

    @Test
    fun checklistsAndComments() {
        val state = after(
            CreateChecklist(-1, 20, "Plan"),
            EditChecklist(20, -1, ChecklistEdit.Add(-2, "One")),
            EditChecklist(20, -1, ChecklistEdit.Add(-3, "Two")),
            CheckItem(20, -2, true),
            EditChecklist(20, -1, ChecklistEdit.Text(-3, "")),
            CreateComment(-4, 20, "Hello", "2027-01-01T00:00:00Z"),
            UpdateComment(20, -4, "Bye", "2027-01-02T00:00:00Z"),
        )
        val card = state.cards[20]!!
        assertEquals(listOf(ChecklistItem(-2, "One", true)), card.checklists.single().items)
        assertEquals("Bye" to "2027-01-02T00:00:00Z", card.discussion.single().let { it.body to it.editedAt })
        // Who writes a comment hears the answers.
        assertEquals(this.state.cards[20]!!.copy(watching = true), reduce(reduce(state, DeleteChecklist(20, -1)), DeleteComment(20, -4)).cards[20])
    }

    @Test
    fun labelsChangeOnAllCards() {
        val labeled = after(UpdateCard(20, CardPatch(labelIds = listOf(2))))
        assertEquals("Sea", reduce(labeled, UpdateLabel(2, "Sea", Tone.Teal)).cards[20]!!.labels.single().name)
        val without = reduce(labeled, DeleteLabel(2))
        assertEquals(emptyList<Label>(), without.cards[20]!!.labels)
        assertNull(without.list(3)!!.addLabelId)
    }

    @Test
    fun preferencesKeepOtherFields() {
        val op = SetPreferences(JsonObject(mapOf("still" to JsonPrimitive(true))))
        val old = Preferences(accent = Tone.Pink, weekStart = 0)
        assertEquals(old.copy(still = true), op.applyTo(old))
    }

    @Test
    fun answersOfTheServer() {
        fun answer(full: Boolean, lists: List<CardList>, vararg cards: Card) =
            SyncAnswer(6, full, 1, "", Preferences(), state.boards, lists, listOf(blue), cards.toList())
        val lists = state.lists.map { if (it.id == 2L) it.copy(cardIds = listOf(20)) else it }
        val new = state.apply(answer(false, lists, state.cards[20]!!.copy(title = "New", labels = listOf(red, blue))))!!
        assertEquals("New" to listOf(blue), new.cards[20]!!.let { it.title to it.labels })
        assertNull(new.cards[21])
        assertSame(state.cards[10], new.cards[10])
        // A card that nobody sent needs a new start.
        assertNull(state.apply(answer(false, state.lists + CardList(6, 1, "Back", cardIds = listOf(60)))))
        assertNull(state.apply(answer(true, lists)))
    }
}
