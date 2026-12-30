package dev.cofob.cfbrello

import android.content.Context
import android.text.format.DateFormat
import dev.cofob.cfbrello.data.Clock
import dev.cofob.cfbrello.data.Preferences
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.format.DateTimeFormatter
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
}
