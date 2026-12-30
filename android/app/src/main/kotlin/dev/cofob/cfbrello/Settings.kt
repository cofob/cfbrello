package dev.cofob.cfbrello

import android.content.Context
import androidx.core.content.edit
import dev.cofob.design.CfColorMode
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Settings of this device. All others are on the server. */
data class DeviceSettings(
    val colorMode: CfColorMode = CfColorMode.System,
    val lastBoard: Long? = null,
)

class Settings(context: Context) {
    private val preferences = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val mutable = MutableStateFlow(
        DeviceSettings(
            CfColorMode.entries.find { it.name == preferences.getString(MODE, null) } ?: CfColorMode.System,
            preferences.getLong(BOARD, 0).takeIf { it != 0L },
        ),
    )
    val values: StateFlow<DeviceSettings> = mutable.asStateFlow()

    fun change(edit: (DeviceSettings) -> DeviceSettings) {
        val new = edit(mutable.value)
        mutable.value = new
        preferences.edit {
            putString(MODE, new.colorMode.name)
            putLong(BOARD, new.lastBoard ?: 0)
        }
    }

    private companion object {
        const val MODE = "color-mode"
        const val BOARD = "last-board"
    }
}
