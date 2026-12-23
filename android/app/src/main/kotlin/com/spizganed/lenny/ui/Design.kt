package com.spizganed.lenny.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import com.spizganed.lenny.R

/** Colours, type and motion. Screens take them from here and use no literals. */
data class Palette(
    val page: Color,
    val panel: Color,
    val control: Color,
    val border: Color,
    val text: Color,
    val muted: Color,
    /** Marks, selected edges, the focus bracket. */
    val accent: Color,
    val live: Color,
    val warn: Color,
    val danger: Color,
)

enum class Theme(val label: String, val palette: Palette) {
    Oled("OLED", Palette(
        page = Color(0xFF000000), panel = Color(0xFF0B0C0F), control = Color(0xFF14161B), border = Color(0xFF1E2028),
        text = Color(0xFFF3F5F8), muted = Color(0xFF8E95A2), accent = Color(0xFF3B82F6),
        live = Color(0xFF10B981), warn = Color(0xFFF59E0B), danger = Color(0xFFF87171),
    )),
    Dark("Dark", Palette(
        page = Color(0xFF1E1F22), panel = Color(0xFF2B2D31), control = Color(0xFF383A40), border = Color(0xFF3F4147),
        text = Color(0xFFF2F3F5), muted = Color(0xFFA6ACB5), accent = Color(0xFF6BA0FF),
        live = Color(0xFF2DBE6C), warn = Color(0xFFF0B232), danger = Color(0xFFFF8A8A),
    )),
    Light("Light", Palette(
        page = Color(0xFFF1F3F6), panel = Color(0xFFFFFFFF), control = Color(0xFFF1F3F5), border = Color(0xFFE2E5EB),
        text = Color(0xFF111318), muted = Color(0xFF5C6470), accent = Color(0xFF2563EB),
        live = Color(0xFF047857), warn = Color(0xFFB45309), danger = Color(0xFFDC2626),
    )),
}

/** Fill behind white text, the same in every theme: white on it reads at 5:1. */
val Cobalt = Color(0xFF2563EB)

/** Controls on the picture: dark in every theme, because the picture can be anything. */
val OnStage = Palette(
    page = Color.Black, panel = Color(0xD90B0C0F), control = Color(0x24FFFFFF), border = Color(0x1FFFFFFF),
    text = Color.White, muted = Color(0xFFB9BFCA), accent = Color(0xFF7CB0FF),
    live = Color(0xFF34D399), warn = Color(0xFFFBBF24), danger = Color(0xFFFCA5A5),
)

val LocalPalette = compositionLocalOf { Theme.Oled.palette }

@Composable
fun ProvideTheme(theme: Theme, content: @Composable () -> Unit) {
    @Composable fun ease(to: Color) = animateColorAsState(to, tween(260), label = "theme").value
    val p = theme.palette
    val eased = Palette(
        ease(p.page), ease(p.panel), ease(p.control), ease(p.border), ease(p.text),
        ease(p.muted), ease(p.accent), ease(p.live), ease(p.warn), ease(p.danger),
    )
    CompositionLocalProvider(LocalPalette provides eased, content = content)
}

/**
 * One family of springs. Small things are quick and overshoot a little; big
 * things are slower and settle without a bounce. Parts that move together use
 * the same spring, so they arrive together.
 */
object Motion {
    /** Press, select, thumb, icon. */
    fun <T> touch(): AnimationSpec<T> = spring(dampingRatio = 0.68f, stiffness = 900f)
    /** Chips, bars, a control that opens. */
    fun <T> part(): AnimationSpec<T> = spring(dampingRatio = 0.82f, stiffness = 480f)
    /** The picture, panels, sheets. */
    fun <T> scene(): AnimationSpec<T> = spring(dampingRatio = 0.92f, stiffness = 260f)
    /** Opacity never bounces. */
    fun <T> fade(): AnimationSpec<T> = tween(160)
}

@OptIn(ExperimentalTextApi::class)
private fun family(font: Int, vararg weights: Int) = FontFamily(
    weights.map {
        Font(font, FontWeight(it), variationSettings = FontVariation.Settings(FontVariation.weight(it)))
    },
)

private val Inter = family(R.font.inter, 400, 500, 600)
private val Grotesk = family(R.font.space_grotesk, 600)

object Type {
    val wordmark = TextStyle(fontFamily = Grotesk, fontWeight = FontWeight(600), fontSize = 22.sp, letterSpacing = (-0.03).em)
    val title = TextStyle(fontFamily = Grotesk, fontWeight = FontWeight(600), fontSize = 20.sp, letterSpacing = (-0.02).em)
    val body = TextStyle(fontFamily = Inter, fontWeight = FontWeight(400), fontSize = 14.sp, lineHeight = 20.sp)
    val label = TextStyle(fontFamily = Inter, fontWeight = FontWeight(500), fontSize = 15.sp)
    val button = TextStyle(fontFamily = Inter, fontWeight = FontWeight(600), fontSize = 16.sp)
    val small = TextStyle(fontFamily = Inter, fontWeight = FontWeight(500), fontSize = 12.sp)
    /** Digits of one width: a live value does not jitter. */
    val number = TextStyle(fontFamily = Inter, fontWeight = FontWeight(600), fontSize = 13.sp, fontFeatureSettings = "tnum")
}
