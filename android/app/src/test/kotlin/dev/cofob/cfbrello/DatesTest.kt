package dev.cofob.cfbrello

import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CardPatch
import dev.cofob.cfbrello.data.Clock
import dev.cofob.cfbrello.data.Preferences
import java.time.LocalDate
import java.time.LocalTime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DatesTest {
    private fun card(start: String?, due: String?) = Card(1, 1, "Card", due, start = start)

    private val timed = card("2027-03-01T10:00", "2027-03-01T12:00")
    private val days = card("2027-03-01", "2027-03-03")

    @Test
    fun theStartMovesWithTheDueDate() {
        fun moved(card: Card, due: String) = card.withDue(Due.parse(due))
        assertEquals(CardPatch(due = "2027-03-04T09:00", start = "2027-03-04T07:00"), moved(timed, "2027-03-04T09:00"))
        assertEquals(CardPatch(due = "2027-03-04", start = ""), moved(timed, "2027-03-04"))
        assertEquals(CardPatch(due = "", start = ""), timed.withDue(null))
        assertEquals(CardPatch(due = "2027-03-31", start = "2027-03-29"), moved(days, "2027-03-31"))
        assertEquals(CardPatch(due = "2027-03-31T10:00", start = ""), moved(days, "2027-03-31T10:00"))
        assertEquals(CardPatch(due = "2027-03-31"), moved(card(null, "2027-03-01"), "2027-03-31"))
    }

    @Test
    fun aPeriodHasTwoTimes() {
        val nine = LocalTime.of(9, 0)
        assertEquals(CardPatch(start = "2027-03-01T09:00"), timed.withStart(nine))
        assertEquals(CardPatch(start = "2027-03-01T13:00", due = "2027-03-01T13:30"), timed.withStart(LocalTime.of(13, 0)))
        assertEquals(CardPatch(start = ""), timed.withStart(null))
        assertEquals(CardPatch(due = "2027-03-01T11:00", start = "2027-03-01T10:00"), timed.withEnd(LocalTime.of(11, 0)))
        assertEquals(CardPatch(due = "2027-03-01T09:00", start = "2027-03-01T07:00"), timed.withEnd(nine))
        assertEquals(CardPatch(due = "2027-03-01", start = ""), timed.withEnd(null))
    }

    @Test
    fun periodsHaveTextsAndDays() {
        val dates = Dates(Preferences(clock = Clock.H24), true)
        fun text(card: Card) = dates.period(Due.parse(card.start), Due.parse(card.due)!!, LocalDate.of(2027, 3, 1))
        assertEquals("Today, 10:00–12:00", text(timed))
        assertEquals("Today – Mar 3", text(days))
        assertEquals("Today, 12:00", text(timed.copy(start = null)))
        assertTrue(days.isOn(LocalDate.of(2027, 3, 2)))
        assertFalse(days.isOn(LocalDate.of(2027, 3, 4)))
        assertFalse(card(null, null).isOn(LocalDate.of(2027, 3, 4)))
    }
}
