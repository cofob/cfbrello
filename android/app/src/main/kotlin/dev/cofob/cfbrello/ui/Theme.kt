package dev.cofob.cfbrello.ui

import androidx.annotation.DrawableRes
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.background
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.cofob.cfbrello.data.Corners
import dev.cofob.cfbrello.data.Density
import dev.cofob.cfbrello.data.Label
import dev.cofob.cfbrello.data.Preferences
import dev.cofob.design.CfColorMode
import dev.cofob.design.CfCorners
import dev.cofob.design.CfDensity
import dev.cofob.design.CfStyle
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme
import dev.cofob.design.cfHueColors

@Composable
fun AppTheme(preferences: Preferences, mode: CfColorMode, content: @Composable () -> Unit) = CofobTheme(
    CfStyle.Cofob,
    mode,
    when (preferences.density) {
        Density.Comfortable -> CfDensity.Comfortable
        Density.Compact -> CfDensity.Compact
        Density.Dense -> CfDensity.Dense
    },
    preferences.accent?.hue,
    when (preferences.corners) {
        Corners.Normal -> CfCorners.Normal
        Corners.Square -> CfCorners.Square
        Corners.Round -> CfCorners.Round
    },
    motion = !preferences.still,
    content = content,
)

/** An icon without its own meaning. The text or the button next to it has the name. */
@Composable
fun Glyph(@DrawableRes icon: Int, size: Dp = 20.dp, tint: Color = LocalContentColor.current, modifier: Modifier = Modifier) =
    Icon(painterResource(icon), null, modifier.size(size), tint)

@Composable
fun LabelChip(label: Label, modifier: Modifier = Modifier) {
    val colors = cfHueColors(label.color.hue)
    Text(
        label.name,
        modifier.background(colors.soft, RoundedCornerShape(50)).padding(horizontal = CofobTheme.metrics.space2, vertical = 1.dp),
        colors.onSoft,
        style = CfTypography.textXs,
        fontWeight = FontWeight.SemiBold,
    )
}

/** A small number or text with an icon, below the title of a card. */
@Composable
fun Fact(@DrawableRes icon: Int, text: String?, color: Color = CofobTheme.colors.textMuted, modifier: Modifier = Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Glyph(icon, 13.dp, color)
        if (text != null) Text(text, Modifier.padding(start = 4.dp), color, style = CfTypography.textXs)
    }
}
