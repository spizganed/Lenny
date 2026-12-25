package com.spizganed.lenny.ui

import android.animation.ValueAnimator
import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.random.Random

/** The cat without its tail. The first [HEAD] rows are the head. A letter is a colour of [COLOURS]. */
private val ART = arrayOf(
    "..KKK...............KKK...",
    "..KGMK.............KMGK...",
    "..KGMBKK.........KKBMGK...",
    "..KGGGBBK.......KBBGGGK...",
    "..KGGGBBBKKKKKKKBBBGGGK...",
    "..KGGMBBBBBBBBBBBBBMGGK...",
    "..KGGBBBBBBBBBBBBBBBGGK...",
    "..KMBBBBBBBBBBBBBBBBBMK...",
    "..KBBBBBBBBBBBBBBBBBBBK...",
    "..KBB222KBBBBBBBK222BBK...",
    "..KBB22WK1BBBBB1KW22BBK...",
    "..KBB443K2BBBBB2K344BBK...",
    "K.KBB344B3BBBBB3B443BBK.K.",
    "KKKBBBMMBBBGMGBBBMMBBBKKK.",
    "BBBMMMBBBBBBGBBBBBBMMMBBB.",
    "..KBBBBBBDBBDBBDBBBBBBK...",
    "...MBBBBBBDDBDDBBBBBBM....",
    "..BKDBBBBBBBBBBBBBBBDKB...",
    ".B..KKDDBBBBBBBBBDDKK..B..",
    "......KDDDDDDDDDDDDK......",
    "......KDDDDDDDDDDDBK......",
    "......KDBBBBBBBBBBBBK.....",
    "......KBBBBBBBBBBBBBBK....",
    "......KBMBBBBBMBBBBBBDK...",
    "......KBBMMMMMBBBBBBBBBK..",
    "......KBBBMMMBBBBBBBBBBBK.",
    "......KBBBBMMBBBBBDBBDBBBK",
    "......KDBBDBBBBBBBDDDBBBBK",
    "......DKBBDDDDBBBBDDBBBBBK",
    ".......KBBDDDDBBBDDDBBBBBK",
    ".......KBBDDDDBBBDDDBBBBBK",
    ".......KBBDDDDBBBDDDDBBBBK",
    "......KBMBDDDDBBBBDBBBBBBK",
    "......KBBDDDDDBBDBDBBBBBK.",
    "......KKKKKKKKKKKKKKKKKK..",
)
private const val HEAD = 19
private val COLOURS = IntArray(128).also { all ->
    mapOf(
        'K' to 0xFF000000, 'D' to 0xFF141518, 'B' to 0xFF272729, 'M' to 0xFF363639, 'G' to 0xFF4C4C4F, 'W' to 0xFFFFFFFF,
        '1' to 0xFF185CAA, '2' to 0xFF2284E2, '3' to 0xFF3A98E8, '4' to 0xFF56C8F5, 'P' to 0xFF96606C,
    ).forEach { (c, argb) -> all[c.code] = argb.toInt() }
}

/** Room around [ART] for the paw, the tail and the ears. */
private const val LEFT = 12
private const val TOP = 7
private const val W = 60
private val H = TOP + ART.size

/**
 * The cat of Lenny: a puppet of whole pixels. Tail, paw, head and eyes move on
 * curves, so it is as smooth as the screen. Its feet stand on the lower edge.
 */
private class Puppet {
    val bitmap: Bitmap = Bitmap.createBitmap(W, H, Bitmap.Config.ARGB_8888)
    private var cells = IntArray(W * H)
    private var shown = IntArray(W * H)

    private var t = 0f
    private var lookX = 0f
    private var lookY = 0f
    private var idleX = 0f
    private var idleY = 0f
    private var nextLook = 3f
    private var nextBlink = 2.5f
    private var waved = -10f
    private var hopped = -10f

    fun wave() {
        if (t - waved > WAVE) waved = t
    }

    fun hop() {
        hopped = t
    }

    /** [dt] seconds later. [look]: where the finger is, from -1 to 1 each way. `null`: it looks around by itself. True: the picture is another one. */
    fun step(dt: Float, look: Offset?): Boolean {
        t += dt
        if (t > nextLook) {
            nextLook = t + 1.5f + Random.nextFloat() * 3
            val away = Random.nextFloat() < 0.6f
            idleX = if (away) Random.nextFloat() * 2 - 1 else 0f
            idleY = if (away) Random.nextFloat() - 0.4f else 0f
        }
        if (t > nextBlink + BLINK) nextBlink = t + 1.5f + Random.nextFloat() * 4
        val follow = 1 - exp(-dt * 12)
        lookX += ((look?.x ?: idleX) - lookX) * follow
        lookY += ((look?.y ?: idleY) - lookY) * follow
        draw()
        if (cells.contentEquals(shown)) return false
        bitmap.setPixels(cells, 0, W, 0, 0, W, H)
        cells = shown.also { shown = cells }
        return true
    }

    private fun draw() {
        cells.fill(0)
        val w = t - waved
        val h = t - hopped
        val lift = ease(w, 0.1f, 0.5f) * (1 - ease(w, 2.3f, 2.7f))
        val happy = w in 0.22f..2.5f || h in 0.05f..1.1f
        val up = if (h in 0f..0.5f) (5 * sin(PI * h / 0.5)).roundToInt() else 0
        val breath = 0.5f - 0.5f * cos(PI.toFloat() * t)
        val nod = (breath + lookY * 0.8f).roundToInt().coerceIn(-1, 1)
        val turn = lookX.roundToInt()

        // The tip of the tail is late.
        val sway = sway(t)
        val tip = sway(t - 0.22f)
        limb(
            25f, 30f, 38f + 2 * minOf(sway, 0f), 30f + abs(sway), if (tip > 0) 38 + 5 * tip else 38 + 7 * tip, 20 + 3 * maxOf(tip, 0f),
            1.5f, 1.5f, 'M', 0.42f, up,
        )
        for (y in HEAD until ART.size) for (x in ART[y].indices) {
            // The place of the paw that is up.
            val c = if (lift > 0.02f && y in 27..32 && x in 7..9) 'D' else ART[y][x]
            put(x, y - up, c)
        }
        for (y in 0 until HEAD) for (x in ART[y].indices) put(x + turn, y + nod - up, ART[y][x])
        eyes(turn, nod - up, happy)
        if (happy) for (x in 11..13) put(x + turn, 16 + nod - up, 'P')
        if (lift > 0.02f) {
            val on = ease(w, 0.4f, 0.6f) * (1 - ease(w, 2.1f, 2.3f))
            val swing = 22 + 24 * on * sin(2 * PI.toFloat() * (w - 0.55f) / 0.52f)
            val a = Math.toRadians((-82 + (82 + swing) * lift).toDouble())
            val x = 8.5f - (8 + 4 * lift) * cos(a).toFloat()
            val y = 23.5f - (8 + 4 * lift) * sin(a).toFloat()
            limb(8.5f, 23.5f, (8.5f + x) / 2 - 1.5f * lift, (23.5f + y) / 2 + 2.2f * lift, x, y, 1.7f, 2.1f, if (lift > 0.6f) 'G' else 'M', 0f, up)
        }
    }

    private fun sway(t: Float) = sin(PI.toFloat() / 2 * t) * (0.75f + 0.25f * sin(0.7f * t))

    private fun eyes(dx: Int, dy: Int, happy: Boolean) {
        val shut = (1 - abs((t - nextBlink) / (BLINK / 2) - 1)).coerceIn(0f, 1f)
        for (right in listOf(false, true)) {
            val x0 = (if (right) 15 else 5) + dx
            val y0 = 9 + dy
            for (y in 0..4) for (x in 0..4) put(x0 + x, y0 + y, 'B')
            if (happy) {
                for (x in 1..3) put(x0 + x, y0 + 1, '3')
                put(x0, y0 + 2, '3')
                put(x0 + 4, y0 + 2, '3')
                continue
            }
            // Straight on, both pupils are near the nose.
            val pupil = if (right) (1 + lookX * if (lookX > 0) 2 else 1).roundToInt() else (3 + lookX * if (lookX > 0) 1 else 2).roundToInt()
            val low = if (lookY > 0.4f) 1 else 0
            val lid = (shut * 4).roundToInt()
            for (y in 0..3) for (x in 0..4) {
                val inner = if (right) x < pupil else x > pupil
                if (y == 0 && x == (if (right) 0 else 4) || y < lid) continue
                put(x0 + x, y0 + y, when {
                    x == pupil && y - low in 0..2 -> 'K'
                    x == (if (right) pupil + 1 else pupil - 1) && y == 1 + low -> 'W'
                    inner -> "1123"[y]
                    else -> "2244"[y]
                })
            }
            if (lid > 0) for (x in 0..4) put(x0 + x, y0 + lid - 1, 'K')
        }
    }

    private fun put(x: Int, y: Int, c: Char) {
        if (c != '.' && x + LEFT in 0 until W && y + TOP in 0 until H) cells[(y + TOP) * W + x + LEFT] = COLOURS[c.code]
    }

    /** A round line on a curve, black around it. The first part, up to [shade], is in the shadow of the body. */
    private fun limb(x0: Float, y0: Float, x1: Float, y1: Float, x2: Float, y2: Float, r: Float, tipR: Float, tip: Char, shade: Float, up: Int) {
        for (edge in listOf(true, false)) for (i in 0..STEPS) {
            val s = i / STEPS.toFloat()
            val cx = (1 - s) * (1 - s) * x0 + 2 * s * (1 - s) * x1 + s * s * x2
            val cy = (1 - s) * (1 - s) * y0 + 2 * s * (1 - s) * y1 + s * s * y2
            val rr = if (s > 0.78f) tipR else r
            val c = if (s < shade) 'D' else if (s > 0.8f) tip else 'B'
            for (y in (cy - 4).toInt()..(cy + 4).toInt()) for (x in (cx - 4).toInt()..(cx + 4).toInt()) {
                if ((x - cx) * (x - cx) + (y - cy) * (y - cy) > rr * rr) continue
                if (!edge) put(x, y - up, c) else {
                    put(x + 1, y - up, 'K')
                    put(x - 1, y - up, 'K')
                    put(x, y + 1 - up, 'K')
                    put(x, y - 1 - up, 'K')
                }
            }
        }
    }

    private fun ease(t: Float, from: Float, to: Float): Float {
        val u = ((t - from) / (to - from)).coerceIn(0f, 1f)
        return u * u * (3 - 2 * u)
    }

    private companion object {
        const val WAVE = 2.8f
        const val BLINK = 0.24f
        const val STEPS = 32
    }
}

/**
 * The cat, [pixel] for each of its pixels. Its eyes follow [finger], in the
 * root. It waves when it appears and when it is tapped, and hops when [joy] comes.
 * Not [awake]: it holds still, because something covers it.
 */
@Composable
fun Cat(finger: () -> Offset?, joy: Boolean, modifier: Modifier = Modifier, pixel: Dp = 2.dp, awake: Boolean = true) {
    val puppet = remember { Puppet() }
    var frame by remember { mutableLongStateOf(0L) }
    var face by remember { mutableStateOf(Offset.Zero) }
    // So far away the eyes are all the way to the side.
    val reach = with(LocalDensity.current) { 160.dp.toPx() }
    val at by rememberUpdatedState(finger)
    LaunchedEffect(Unit) {
        if (puppet.step(0f, null)) frame++
        puppet.wave()
    }
    LaunchedEffect(awake) {
        // "Remove animations" in the settings of Android.
        if (!awake || !ValueAnimator.areAnimatorsEnabled()) return@LaunchedEffect
        var last = withFrameNanos { it }
        while (true) withFrameNanos { now ->
            val look = at()?.let { (it - face) / reach }
            val eyes = look?.let { Offset(it.x.coerceIn(-1f, 1f), it.y.coerceIn(-1f, 1f)) }
            if (puppet.step(((now - last) / 1e9f).coerceAtMost(0.1f), eyes)) frame++
            last = now
        }
    }
    LaunchedEffect(joy) { if (joy) puppet.hop() }
    Canvas(
        modifier
            .semantics { contentDescription = "The cat of Lenny" }
            .tap("Wave", depth = 1f) { puppet.wave() }
            .size(pixel * W, pixel * H)
            .onGloballyPositioned {
                val box = it.boundsInRoot()
                face = Offset(box.left + box.width * (LEFT + 12) / W, box.top + box.height * (TOP + 11) / H)
            },
    ) {
        frame // draws again when it changes
        val px = pixel.toPx().roundToInt().coerceAtLeast(1)
        drawImage(
            puppet.bitmap.asImageBitmap(), IntOffset.Zero, IntSize(W, H),
            IntOffset(0, size.height.roundToInt() - H * px), IntSize(W * px, H * px), filterQuality = FilterQuality.None,
        )
    }
}
