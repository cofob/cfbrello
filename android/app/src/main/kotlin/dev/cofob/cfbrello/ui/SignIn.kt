package dev.cofob.cfbrello.ui

import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import dev.cofob.cfbrello.Session
import dev.cofob.cfbrello.data.ApiException
import dev.cofob.design.CfButton
import dev.cofob.design.CfHeading
import dev.cofob.design.CfHeadingSize
import dev.cofob.design.CfTextField
import dev.cofob.design.CofobTheme
import kotlinx.coroutines.launch

/** Asks for the server and opens its sign-in in the browser, where the passwords and passkeys are. */
@Composable
fun SignIn(session: Session, answer: String?) {
    val address = rememberTextFieldState(session.lastServer.removePrefix("https://").removeSuffix("/"))
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var pending by remember { mutableStateOf(false) }
    var error by remember(answer) { mutableStateOf(answer) }
    fun begin() {
        if (pending) return
        pending = true
        error = null
        scope.launch {
            try {
                val page = session.begin(address.text.toString())
                CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(context, page.toString().toUri())
            } catch (exception: ApiException) {
                error = exception.message
            } finally {
                pending = false
            }
        }
    }
    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding(), Alignment.Center) {
        Column(Modifier.widthIn(max = 420.dp).padding(CofobTheme.metrics.space6), Arrangement.spacedBy(CofobTheme.metrics.space5)) {
            CfHeading("cfbrello", level = 1, size = CfHeadingSize.Xl)
            CfTextField(
                address,
                Modifier.fillMaxWidth(),
                label = "Address of your server",
                placeholder = "board.example.com",
                error = error,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go, autoCorrectEnabled = false),
                onKeyboardAction = { begin() },
            )
            CfButton({ begin() }, Modifier.fillMaxWidth(), loading = pending) { Text("Sign in") }
        }
    }
}
