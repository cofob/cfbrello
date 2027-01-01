package dev.cofob.cfbrello.system

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import dev.cofob.cfbrello.App
import dev.cofob.cfbrello.Due
import dev.cofob.cfbrello.MainActivity
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.ApiException
import dev.cofob.cfbrello.data.Notice
import dev.cofob.cfbrello.data.Notification
import dev.cofob.cfbrello.data.Notifications

private const val CHANNEL = "people"
const val EXTRA_CARD = "card"
const val EXTRA_BOARD = "board"

fun Context.canNotify() = NotificationManagerCompat.from(this).areNotificationsEnabled() &&
    (Build.VERSION.SDK_INT < 33 || ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED)

/** What happened, with the name of the person or the program. */
fun sentence(notification: Notification, due: (String) -> String): String {
    val (who, card) = notification.actor.removePrefix("@").removePrefix("mcp:") to "\"${notification.card}\""
    return when (notification.kind) {
        Notice.Assigned -> "$who gave you $card"
        Notice.Mentioned -> "$who mentioned you in $card"
        Notice.Commented -> "$who commented on $card"
        Notice.Due -> "$card is due ${notification.due?.let(due) ?: "tomorrow"}"
        Notice.Added -> if (notification.team != null) "$who added you to the team \"${notification.team}\"" else "$who added you to the board \"${notification.board}\""
    }
}

/** Shows what is new since the last time. While the app is on the screen, the bell is enough. */
suspend fun App.showNotices() {
    val settings = settings.values.value
    if (!settings.notify || !canNotify() || repository.data.value.base.unread == 0L) return
    val api = session.api() ?: return
    val found = try {
        api.get<Notifications>("/notifications?unread=true").notifications.filter { it.id > settings.lastNotice }
    } catch (_: ApiException) {
        return
    }
    if (found.isEmpty()) return
    val manager = NotificationManagerCompat.from(this)
    manager.createNotificationChannel(NotificationChannel(CHANNEL, "People and cards", NotificationManager.IMPORTANCE_DEFAULT))
    found.take(MAX).reversed().forEach { show(manager, it) }
    this.settings.change { it.copy(lastNotice = found.maxOf { notice -> notice.id }) }
}

@SuppressLint("MissingPermission") // showNotices checks it.
private fun App.show(manager: NotificationManagerCompat, notice: Notification) {
    val intent = Intent(this, MainActivity::class.java)
        .putExtra(EXTRA_CARD, notice.cardId ?: 0)
        .putExtra(EXTRA_BOARD, notice.boardId ?: 0)
    val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    val title = sentence(notice) { text -> Due.parse(text)?.time?.let { "tomorrow at $it" } ?: "tomorrow" }
    val built = NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_bell)
        .setContentTitle(title)
        .setContentText(notice.text ?: notice.board)
        .setStyle(NotificationCompat.BigTextStyle().bigText(notice.text ?: notice.board))
        .setContentIntent(PendingIntent.getActivity(this, notice.id.toInt(), intent, flags))
        .setAutoCancel(true)
        .build()
    manager.notify(notice.id.toInt(), built)
}

/** More at once would only be noise. The app has all of them. */
private const val MAX = 5
