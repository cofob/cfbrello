package dev.cofob.cfbrello

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.cofob.cfbrello.system.EXTRA_BOARD
import dev.cofob.cfbrello.system.EXTRA_CARD
import dev.cofob.cfbrello.ui.Root
import dev.cofob.cfbrello.ui.Target

class MainActivity : ComponentActivity() {
    /** The answer of the browser after a sign-in. */
    private var answer by mutableStateOf<Uri?>(null)

    /** The board and the card of a notification. */
    private var target by mutableStateOf<Target?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) read(intent)
        setContent { Root(app, answer, { answer = null }, target, { target = null }) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        read(intent)
    }

    private fun read(intent: Intent) {
        if (intent.data?.scheme == packageName) answer = intent.data
        val (board, card) = listOf(EXTRA_BOARD, EXTRA_CARD).map { name -> intent.getLongExtra(name, 0).takeIf { it != 0L } }
        if (board != null || card != null) target = Target(board, card)
    }
}
