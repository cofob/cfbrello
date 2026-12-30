package dev.cofob.cfbrello.ui

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.GenericShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.geometry.toRect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInWindow
import dev.cofob.design.CofobTheme
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/**
 * A page that grows out of its tile and goes back into it. The back gesture moves it a part of the way. Without a tile
 * on the screen, the page comes from the bottom.
 *
 * @param target what the page shows, or null while it is closed.
 * @param boundsOf the place of the tile in the window.
 * @param swipe lets a finger move the page down.
 * @param canGoBack false while something above the page gets the back gesture.
 */
@Composable
fun <T : Any> Morph(target: T?, boundsOf: (T) -> Rect?, onClose: () -> Unit, modifier: Modifier = Modifier, swipe: SwipeToClose? = null, canGoBack: Boolean = true, content: @Composable (T) -> Unit) {
    val motion = CofobTheme.motion
    val scope = rememberCoroutineScope()
    var shown by remember { mutableStateOf(target) }
    var origin by remember { mutableStateOf<Rect?>(null) }
    val progress = remember { Animatable(if (target == null) 0f else 1f) }
    LaunchedEffect(target) {
        if (target != null) {
            if (shown == null) {
                swipe?.offset = 0f
                origin = boundsOf(target)
                progress.snapTo(0f)
            }
            shown = target
            progress.animateTo(1f, motion.spatialLarge())
        } else {
            shown?.let { origin = boundsOf(it) }
            progress.animateTo(0f, motion.spatialLarge())
            shown = null
            swipe?.offset = 0f
        }
    }
    val latest by rememberUpdatedState(target)
    PredictiveBackHandler(target != null && canGoBack) { events ->
        shown?.let { origin = boundsOf(it) }
        try {
            events.collect { progress.snapTo(1f - it.progress * GESTURE) }
            onClose()
            // It can also show another page now.
            scope.launch { if (latest != null) progress.animateTo(1f, motion.spatialLarge()) }
        } catch (cancellation: CancellationException) {
            scope.launch { progress.animateTo(1f, motion.spatialLarge()) }
            throw cancellation
        }
    }
    val current = shown ?: return
    val radius = CofobTheme.metrics.radiusXl
    val canvas = CofobTheme.colors.canvas
    var place by remember { mutableStateOf<LayoutCoordinates?>(null) }
    Box(modifier.fillMaxSize().onPlaced { place = it }.then(if (target != null) Modifier.blocksTouches() else Modifier)) {
        Box(
            Modifier.fillMaxSize().graphicsLayer {
                val part = progress.value.coerceIn(0f, 1f)
                val pull = swipe?.offset ?: 0f
                if (part == 1f && pull == 0f) return@graphicsLayer
                val full = size.toRect().translate(0f, pull)
                val start = origin?.translate(-(place?.takeIf { it.isAttached }?.positionInWindow() ?: Offset.Zero))
                    ?: full.translate(0f, size.height)
                val now = lerp(start, full, part)
                translationX = now.left
                translationY = now.top
                // The tile below shows at the start and at the end.
                alpha = if (origin == null) 1f else (part * 4).coerceAtMost(1f)
                val corner = CornerRadius(radius.toPx())
                shape = GenericShape { _, _ -> addRoundRect(RoundRect(Rect(Offset.Zero, Size(now.width, now.height)), corner)) }
                clip = true
            }.then(if (swipe == null) Modifier else Modifier.closesWith(swipe, Orientation.Vertical)).background(canvas),
        ) { Crossfade(current, animationSpec = motion.effects(), label = "page") { content(it) } }
    }
}

/** A tap must not go to the page below. */
private fun Modifier.blocksTouches() = pointerInput(Unit) { awaitEachGesture { awaitFirstDown(requireUnconsumed = false) } }

/** The back gesture shows this part of the way. */
private const val GESTURE = 0.35f
