package dev.cofob.cfbrello

import android.content.Context
import android.text.format.DateFormat
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CardPatch
import dev.cofob.cfbrello.data.Clock
import dev.cofob.cfbrello.data.Preferences
import java.time.DayOfWeek
import java.time.Duration
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.time.temporal.WeekFields
import java.util.Locale

enum class DueState { Done, Overdue, Today, Later }

/** The due date of a card: a local date, or a local date and time. */
data class Due(val date: LocalDate, val time: LocalTime?) {
    override fun toString() = if (time == null) "$date" else "${date}T${time.format(MINUTES)}"

    fun state(done: Boolean, now: LocalDateTime = LocalDateTime.now()): DueState {
        val overdue = if (time == null) date < now.toLocalDate() else date.atTime(time) < now
        return when {
            done -> DueState.Done
            overdue -> DueState.Overdue
            date == now.toLocalDate() -> DueState.Today
            else -> DueState.Later
        }
    }

    companion object {
        private val MINUTES = DateTimeFormatter.ofPattern("HH:mm")

        fun parse(text: String?): Due? {
            if (text == null || text.length < 10) return null
            return runCatching {
                Due(LocalDate.parse(text.take(10)), if (text.length > 11) LocalTime.parse(text.substring(11)) else null)
            }.getOrNull()
        }
    }
}

/** The first day of the card, or null without a date. */
val Card.firstDay: LocalDate? get() = (Due.parse(start) ?: Due.parse(due))?.date

fun Card.isOn(day: LocalDate): Boolean {
    val last = Due.parse(due)?.date ?: return false
    return day <= last && day >= (firstDay ?: last)
}

/** Another due date. The start moves with it, as on the server. */
fun Card.withDue(new: Due?): CardPatch {
    val first = Due.parse(start)
    val last = Due.parse(due)
    if (first == null || last == null) return CardPatch(due = new?.toString().orEmpty())
    val moved = when {
        new == null || (new.time != null && last.time == null) -> null
        new.time != null && first.time != null && last.time != null -> {
            val time = new.date.atTime(new.time).minus(Duration.between(first.date.atTime(first.time), last.date.atTime(last.time)))
            Due(time.toLocalDate(), time.toLocalTime())
        }
        else -> Due(new.date.minusDays(ChronoUnit.DAYS.between(first.date, last.date)), null).takeIf { it != new }
    }
    return CardPatch(due = new?.toString().orEmpty(), start = moved?.toString().orEmpty())
}

/** Another time at which the work starts. If it is after the due date, the card gets 30 minutes. */
fun Card.withStart(time: LocalTime?): CardPatch {
    val last = Due.parse(due)
    if (time == null || last?.time == null) return CardPatch(start = "")
    val day = Due.parse(start)?.date ?: last.date
    val end = day.atTime(time).plusMinutes(30)
    return CardPatch(
        start = Due(day, time).toString(),
        due = Due(end.toLocalDate(), end.toLocalTime()).toString().takeIf { day.atTime(time) > last.date.atTime(last.time) },
    )
}

/** Another time at which the card is due. The start stays if it is still before it. */
fun Card.withEnd(time: LocalTime?): CardPatch {
    val last = Due.parse(due) ?: return CardPatch()
    val new = Due(last.date, time)
    val first = Due.parse(start)
    val stays = time != null && first?.time != null && first.date.atTime(first.time) <= last.date.atTime(time)
    return if (stays) CardPatch(due = "$new", start = "$first") else withDue(new)
}

/** Texts for dates, as in the browser. */
class Dates(private val preferences: Preferences, private val is24Hour: Boolean, private val locale: Locale = Locale.ENGLISH) {
    constructor(context: Context, preferences: Preferences) : this(preferences, DateFormat.is24HourFormat(context))

    private val clock = when (preferences.clock) {
        Clock.Auto -> is24Hour
        Clock.H24 -> true
        Clock.H12 -> false
    }.let { DateTimeFormatter.ofPattern(if (it) "HH:mm" else "h:mm a", locale) }

    val firstDay: DayOfWeek
        get() = preferences.weekStart?.let { DayOfWeek.of(if (it == 0) 7 else it) } ?: WeekFields.of(Locale.getDefault()).firstDayOfWeek

    fun time(time: LocalTime): String = clock.format(time)

    fun day(date: LocalDate, today: LocalDate = LocalDate.now()): String = when (date) {
        today -> "Today"
        today.minusDays(1) -> "Yesterday"
        today.plusDays(1) -> "Tomorrow"
        else -> DateTimeFormatter.ofPattern(if (date.year == today.year) "MMM d" else "MMM d, yyyy", locale).format(date)
    }

    fun longDay(date: LocalDate): String = DateTimeFormatter.ofPattern("EEEE, MMMM d", locale).format(date)

    fun due(due: Due, today: LocalDate = LocalDate.now()): String =
        listOfNotNull(day(due.date, today), due.time?.let(::time)).joinToString(", ")

    /** "Today, 10:00–12:00", or only the due date without a start. */
    fun period(start: Due?, due: Due, today: LocalDate = LocalDate.now()): String = when {
        start == null -> due(due, today)
        start.time != null && due.time != null && start.date == due.date -> "${due(start, today)}–${time(due.time)}"
        else -> "${due(start, today)} – ${due(due, today)}"
    }
}
