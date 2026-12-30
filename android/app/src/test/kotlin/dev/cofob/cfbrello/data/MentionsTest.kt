package dev.cofob.cfbrello.data

import org.junit.Assert.assertEquals
import org.junit.Test

class MentionsTest {
    private fun ids(text: String) = mentions(text).map { it.id }

    @Test
    fun mentionsHaveClearBorders() {
        assertEquals(listOf(1L, 2L, 3L, 4L), ids("#1, (#2) и #3. #4"))
        for (text in listOf("a#1", "я#1", "#1a", "#1я", "##1", "#1_", "_#1", "&#1;", "/#1", "# 1", "#", "#1234567890123456")) {
            assertEquals(text, emptyList<Long>(), ids(text))
        }
        assertEquals("#12", "See #12.".substring(mentions("See #12.").single().range))
    }

    @Test
    fun cardsKnowWhereTheyAreMentioned() {
        val comment = Comment(1, "Like #1", "ui", "2027-01-01T00:00:00Z")
        val cards = listOf(
            Card(1, INBOX, "Target", description = "I am #1"),
            Card(2, INBOX, "Old", description = "See #1", updatedAt = "2027-01-01T00:00:00Z"),
            Card(3, INBOX, "New", discussion = listOf(comment), updatedAt = "2027-01-02T00:00:00Z"),
            Card(4, INBOX, "Another", description = "1, #10, x#1"),
        )
        assertEquals(listOf(3L, 2L), AppState(cards = cards.associateBy { it.id }).mentionedIn(1).map { it.id })
    }
}
