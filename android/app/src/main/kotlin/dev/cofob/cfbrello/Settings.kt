package dev.cofob.cfbrello

import android.content.Context
import androidx.core.content.edit
import dev.cofob.cfbrello.data.Preferences
import dev.cofob.cfbrello.data.json
import dev.cofob.design.CfColorMode
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Settings of this device. All others are on the server. */
data class DeviceSettings(
    val colorMode: CfColorMode = CfColorMode.System,
    val lastBoard: Long? = null,
    /** Whether the Inbox is next to a board on a large screen. */
    val showInbox: Boolean = true,
    /** The appearance of only this device. Null uses the one of the server, which all devices share. */
    val appearance: Preferences? = null,
)

class Settings(context: Context) {
    private val preferences = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val mutable = MutableStateFlow(
        DeviceSettings(
            CfColorMode.entries.find { it.name == preferences.getString(MODE, null) } ?: CfColorMode.System,
            preferences.getLong(BOARD, 0).takeIf { it != 0L },
            preferences.getBoolean(INBOX, true),
            preferences.getString(APPEARANCE, null)?.let { json.decodeFromString<Preferences>(it) },
        ),
    )
    val values: StateFlow<DeviceSettings> = mutable.asStateFlow()

    fun change(edit: (DeviceSettings) -> DeviceSettings) {
        val new = edit(mutable.value)
        mutable.value = new
        preferences.edit {
            putString(MODE, new.colorMode.name)
            putLong(BOARD, new.lastBoard ?: 0)
            putBoolean(INBOX, new.showInbox)
            putString(APPEARANCE, new.appearance?.let { json.encodeToString(it) })
        }
    }

    private companion object {
        const val MODE = "color-mode"
        const val BOARD = "last-board"
        const val INBOX = "show-inbox"
        const val APPEARANCE = "appearance"
    }
}
