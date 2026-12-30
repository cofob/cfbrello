package dev.cofob.cfbrello.ui

import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.animate
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import dev.cofob.design.CofobTheme

/** A page that follows the finger down or to the right, and closes after a long or a quick swipe. */
@Stable
class SwipeToClose(private val orientation: Orientation, private val far: Float, private val quick: Float) : NestedScrollConnection {
    /** How far the finger moved the page, in pixels. */
    var offset by mutableFloatStateOf(0f)

    /** This gesture scrolled the text, so it does not also close the page. */
    private var scrolled = false
    internal var onClose: () -> Unit = {}
    internal var spec: FiniteAnimationSpec<Float>? = null

    private fun Offset.along() = if (orientation == Orientation.Vertical) y else x

    private fun along(value: Float) = if (orientation == Orientation.Vertical) Offset(0f, value) else Offset(value, 0f)

    fun drag(delta: Float): Float {
        val before = offset
        offset = (offset + delta).coerceAtLeast(0f)
        return offset - before
    }

    suspend fun release(velocity: Float) {
        if (offset == 0f) return
        if (offset > far && velocity > -quick || velocity > quick) onClose()
        else animate(offset, 0f, velocity, spec ?: return) { value, _ -> offset = value.coerceAtLeast(0f) }
    }

    /** The way back goes to the page first, and not to its text. */
    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset =
        if (offset > 0 && available.along() < 0) along(drag(available.along())) else Offset.Zero

    /** The text was at its start, so the movement is for the page. */
    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (source != NestedScrollSource.UserInput) return Offset.Zero
        if (consumed.along() != 0f) scrolled = true
        return if (!scrolled && available.along() > 0) along(drag(available.along())) else Offset.Zero
    }

    override suspend fun onPreFling(available: Velocity): Velocity {
        scrolled = false
        if (offset == 0f) return Velocity.Zero
        release(if (orientation == Orientation.Vertical) available.y else available.x)
        return available
    }
}

@Composable
fun rememberSwipeToClose(orientation: Orientation, onClose: () -> Unit): SwipeToClose {
    val density = LocalDensity.current
    val close by rememberUpdatedState(onClose)
    val swipe = remember(orientation, density) { with(density) { SwipeToClose(orientation, 112.dp.toPx(), 700.dp.toPx()) } }
    swipe.onClose = { close() }
    swipe.spec = CofobTheme.motion.spatial()
    return swipe
}

/** The parts of the page that do not scroll also move it. */
@Composable
fun Modifier.closesWith(swipe: SwipeToClose, orientation: Orientation): Modifier =
    nestedScroll(swipe).draggable(rememberDraggableState { swipe.drag(it) }, orientation, onDragStopped = { swipe.release(it) })
