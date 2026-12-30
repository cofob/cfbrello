package dev.cofob.cfbrello.ui

import androidx.compose.animation.Crossfade
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import dev.cofob.cfbrello.data.Board
import dev.cofob.cfbrello.data.Look
import dev.cofob.design.CfHue
import dev.cofob.design.CofobTheme
import dev.cofob.design.cfHueColors
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

private data class Look2(val hue: CfHue, val style: Look, val image: Long?, val dim: Int)

/** Whether text on the background needs a quiet surface. */
val Board.isStrong get() = imageId != null || style == Look.Vivid || style == Look.Mesh

/** The background of a board, on its page and on its tile. */
@Composable
fun Backdrop(board: Board, modifier: Modifier = Modifier) {
    val model = LocalModel.current
    val look = remember(board.color, board.style, board.imageId, board.dim) { Look2(board.color.hue, board.style, board.imageId, board.dim) }
    Crossfade(look, modifier.clipToBounds(), CofobTheme.motion.effectsSlow(), "backdrop") { (hue, style, image, dim) ->
        val colors = CofobTheme.colors
        val dark = CofobTheme.isDark
        val tone = cfHueColors(hue).solid
        if (image == null) {
            Spacer(Modifier.fillMaxSize().drawBehind { drawLook(style, hue, tone, colors.canvas, dark) })
        } else {
            Box(Modifier.fillMaxSize().background(colors.surfaceMuted)) {
                AsyncImage(model.api?.url("/images/$image")?.toString(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                Box(Modifier.fillMaxSize().background(colors.canvas.copy(alpha = dim / 100f)))
            }
        }
    }
}

/** The end points of a gradient of CSS with an angle. */
private fun DrawScope.linear(degrees: Double, vararg stops: Pair<Float, Color>): Brush {
    val angle = Math.toRadians(degrees)
    val (x, y) = sin(angle).toFloat() to -cos(angle).toFloat()
    val half = (kotlin.math.abs(size.width * x) + kotlin.math.abs(size.height * y)) / 2
    val middle = Offset(size.width / 2, size.height / 2)
    return Brush.linearGradient(*stops, start = middle - Offset(x, y) * half, end = middle + Offset(x, y) * half)
}

private fun DrawScope.glow(x: Float, y: Float, color: Color, end: Float) {
    val center = Offset(size.width * x, size.height * y)
    val radius = hypot(maxOf(center.x, size.width - center.x), maxOf(center.y, size.height - center.y))
    drawRect(Brush.radialGradient(0f to color, end to color.copy(alpha = 0f), center = center, radius = radius))
}

private fun DrawScope.drawLook(style: Look, hue: CfHue, tone: Color, canvas: Color, dark: Boolean) {
    val flat = lerp(canvas, tone, 0.12f)
    val line = tone.copy(alpha = 0.22f)
    when (style) {
        Look.Soft -> drawRect(linear(160.0, 0f to lerp(canvas, tone, 0.22f), 0.7f to lerp(canvas, tone, 0.07f)))
        Look.Plain -> drawRect(flat)
        Look.Vivid -> drawRect(
            linear(135.0, 0f to hue.color(if (dark) 0.36f else 0.72f), 1f to hue.color(if (dark) 0.28f else 0.78f, turn = 55f)),
        )
        Look.Mesh -> {
            drawRect(lerp(canvas, tone, 0.18f))
            glow(0.7f, 0.9f, hue.color(if (dark) 0.38f else 0.84f, turn = -50f), 0.55f)
            glow(0.85f, 0.1f, hue.color(if (dark) 0.42f else 0.8f, turn = 60f), 0.5f)
            glow(0.15f, 0.2f, tone.copy(alpha = 0.6f), 0.55f)
        }
        Look.Dots -> {
            drawRect(flat)
            val step = 18.dp.toPx()
            var y = step / 2
            while (y < size.height) {
                var x = step / 2
                while (x < size.width) {
                    drawCircle(line, 1.6.dp.toPx(), Offset(x, y))
                    x += step
                }
                y += step
            }
        }
        Look.Grid -> {
            drawRect(flat)
            val step = 28.dp.toPx()
            val width = 1.dp.toPx()
            var x = 0f
            while (x < size.width) {
                drawRect(line, Offset(x, 0f), Size(width, size.height))
                x += step
            }
            var y = 0f
            while (y < size.height) {
                drawRect(line, Offset(0f, y), Size(size.width, width))
                y += step
            }
        }
        Look.Stripes -> {
            drawRect(flat)
            val step = 28.dp.toPx() * SQRT_2
            var x = -size.height
            while (x < size.width) {
                drawLine(tone.copy(alpha = 0.09f), Offset(x, size.height), Offset(x + size.height, 0f), 14.dp.toPx())
                x += step
            }
        }
    }
}

private const val SQRT_2 = 1.41421f
