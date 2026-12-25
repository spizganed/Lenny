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
import java.time.LocalDate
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
/** From row [HEAD] on, with one leg less: that paw is up. */
private val UP = arrayOf(
    "......KDDDDDDDDDDDDK......",
    "......KDDDDDDDDDDDBK......",
    "......KDDBBBBBBBBBBBK.....",
    "......KBBBBBBBBBBBBBBK....",
    "......KBBMBBBBBMBBBBBBDK..",
    "......KBBMMMMMBBBBBBBBBK..",
    "......KDBBBMMMBBBBBBBBBBBK",
    "......KDDBBMMBBBBBDBBDBBBK",
    "......KDDDDBBBBBBBDDDBBBBK",
    ".......KDDDDDDBBBBDDBBBBBK",
    ".......KDDDDDDBBBDDDBBBBBK",
    ".......KDDDDDDBBBDDDBBBBBK",
    "........KDDDDDBBBDDDDBBBBK",
    ".......KBDDDDBBBBBDBBBBBBK",
    ".......KDDDDKMBBDBDBBBBBK.",
    ".......KKKKKKKKKKKKKKKKK..",
)
/** From row 18 on: both paws hold a phone. */
private val FILM = arrayOf(
    ".........KKKKKK...........",
    "......KDKGGGGGGKDDDK......",
    "......KBKMMKMMMKDDBK......",
    ".....KBBKMK3KMMKBBBBK.....",
    ".....KBBKMMKMMMKBBBBBK....",
    "....KBBKKMMMMMKKKBDBBBK...",
    "....KBKBMKMMMKMBBKBBBBBK..",
    "....KBBBBKMMMKBBBBBBBBBBK.",
    "....KBBBDKMMMKDBBBBKBDBBBK",
    ".....KKKKMMMMMKKKKKDDBBBBK",
    ".......KKMMMMMMKDDDDBBBBBK",
    ".......KDKKKKKKDDDDDBBBBBK",
    ".......KBDDDDDDDDDDDBBBBBK",
    ".......KBBDDDDDDDDDDDBBBBK",
    "......KBMBDDDDDDDDBBBBBBBK",
    "......KBBDDDDDDDDDBDBBBBK.",
    "......KKKKKKKKKKKKKKKKKK..",
)
/** Asleep, a ball on the floor. */
private val SLEEP = arrayOf(
    "...................KK......................",
    "..................KBK......................",
    ".................KBDGK.....................",
    "................KBDGGK.....................",
    "...............KBBDGGK.....................",
    "KKKK.......KKKKBBDGGGK.....................",
    "KBBBKKK.KKKBBBBBBDBGGK....KKKKKKK..........",
    "KGGDBBBKBBBBBBBBBBBDGK.KKKBBBBBBBKKK.......",
    "KGGGDBBBBBBBBBBBBBBBBKKBBBBBBBBBBBBBK......",
    ".KGGGDBBBBBBBBBBBBBBBBKBBBBBBBBBBBBBBK.....",
    ".KGGGDBBBBBBBBBBBBBBBBKBBBBBBBBBBBBBBBK....",
    ".KMGDBBBBBBBBBBBBBBBBBBKBBBBBBBBBBBBBBBK...",
    "..KGBBBBBBBBBBBBBBBBBBBKBBBBBBBDDDBBBBBBK..",
    "...KBBBBBBBBBBBBBBBKBBBKMMBBBBDBBBBBBBBBK..",
    "...KBBBBBBBBBBBBKKKBBBMMBBBBBDBBBBBBBBBBBK.",
    "...KBBBBBBBDBBBBBBBBBMDKBBBBDBBBBBBBBBBBBK.",
    "...KBBBKKKKBBBBBBBBBBMMMMBBBDBBBBBBBBBBBBBK",
    "...KBBBBBBBBBGGBBBBBBDKBBMBDDBBBBBBBBBBBBBK",
    ".MMMMMMBBBBBBBDBBDBBDKDBBBBDDBBBBBBBBBBKBBK",
    "....KBMMBBBDBBDDDBBDKDDBBBDDDBBBBBBBBBDKBBK",
    "....MMKDBBBBDDBBBKKKBBBBBBDDDKBBBBBBBDKBBDK",
    "...M..KKKKKBBBKKKBBBBBBBBDKKKKKDBBBBKKBBBK.",
    "..M..KDBBBBKKKBBBBBBBKKKDDKBBBBBBBKKBBBBDK.",
    ".....KBBBBBBKBBBBBBBKBBBKKKKKKKKKKBBBBBDK..",
    "......KBDBDBKBDBDBKKKBBBBBBBBBBBBBBBBDDK...",
    ".......KKKKK.KKKKK..KDBBBBBBBBBBBBDDDKK....",
    ".....................KKKDDDDDDDDDDKKK......",
    "........................KKKKKKKKKK.........",
)
/** The left ear hangs. It takes the place of the first rows, one column further left. */
private val EAR = arrayOf("", "", "", "...KKKKK", "..KBBBBBKK", ".KBBBBBBBB", "KBBDDDBBBB", "KKKGGDBBBB", "..KBGBBBBB")
/** A digit is the step in which that part lights up. */
private val WIFI = arrayOf("..3333333..", ".3.......3.", "3..22222..3", "..2.....2..", "....111....", "...1...1...", ".....0.....")
private val EMPTY = arrayOf("000000000.", "0.......00", "0.1.....00", "0.......00", "000000000.")
private val PLUG = arrayOf("..KKKKKK......", "..KGGGGKKKKKK.", "KKKGGGGKWLLWK.", "GGGGGGGKWWWWK.", "KKKGGGGKWLLWK.", "..KGGGGKKKKKK.", "..KKKKKK......")
private val ZED = arrayOf("LLLL", "..L.", ".L..", "LLLL")
private val HAT = arrayOf("....RRR....", "..RRRRRRWW.", ".RRRRRRRWW.", ".RRRRRRR...", "WWWWWWWWW..")

private val BOX = arrayOf("KKKKKKKKKKK", "K444W4W444K", "K222W2W222K", "K222W2W222K", "K222222222K", "K222222222K", "K222222222K", "K222222222K", "K222222222K", "KKKKKKKKKKK")

/** [Push]: a box, to its left. */
enum class Mood { Home, Film, LostWifi, LostCable, Sleep, Push }

private val COLOURS = IntArray(128).also { all ->
    mapOf(
        'K' to 0xFF000000, 'D' to 0xFF141518, 'B' to 0xFF272729, 'M' to 0xFF363639, 'G' to 0xFF4C4C4F, 'W' to 0xFFFFFFFF,
        '1' to 0xFF185CAA, '2' to 0xFF2284E2, '3' to 0xFF3A98E8, '4' to 0xFF56C8F5, 'P' to 0xFF96606C,
        'L' to 0xFF8E95A2, 'O' to 0xFFF59E0B, 'R' to 0xFFD23A3A,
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
    private var played = -10f
    private var tapped = -10f
    private var taps = 0
    var mood = Mood.Home
    /** The battery of the phone is low. */
    var tired = false
    private val hat = LocalDate.now().monthValue == 12

    fun wave() {
        if (mood == Mood.Home && t - waved > WAVE && t - played > PLAY) waved = t
    }

    /** Ten quick taps bring the ball. */
    fun tap() {
        taps = if (t - tapped < 0.8f) taps + 1 else 1
        tapped = t
        if (mood != Mood.Home) hop() else if (taps < 10) wave() else {
            taps = 0
            waved = -10f
            played = t
        }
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
        val playing = t - played < PLAY
        lookX += ((if (playing) -1f else look?.x ?: idleX) - lookX) * follow
        lookY += ((if (playing) 1f else look?.y ?: idleY) - lookY) * follow
        draw()
        if (cells.contentEquals(shown)) return false
        bitmap.setPixels(cells, 0, W, 0, 0, W, H)
        cells = shown.also { shown = cells }
        return true
    }

    private fun draw() {
        cells.fill(0)
        if (mood == Mood.Sleep) return sleep()
        val lost = mood == Mood.LostWifi || mood == Mood.LostCable
        val film = mood == Mood.Film
        val play = t - played
        val playing = play < PLAY
        val w = if (mood == Mood.Home) t - waved else 10f
        val h = t - hopped
        val push = mood == Mood.Push
        val lift = if (push) 0.8f else if (playing) 0.75f * ease(play, 0.2f, 0.5f) * (1 - ease(play, PLAY - 0.6f, PLAY - 0.2f))
        else ease(w, 0.1f, 0.5f) * (1 - ease(w, 2.3f, 2.7f))
        val happy = w in 0.22f..2.5f || h in 0.05f..1.1f
        val up = if (h in 0f..0.5f) (5 * sin(PI * h / 0.5)).roundToInt() else 0
        val breath = 0.5f - 0.5f * cos(PI.toFloat() * t)
        val nod = (breath + lookY * 0.8f).roundToInt().coerceIn(-1, 1)
        val turn = lookX.roundToInt()

        // The tip of the tail is late.
        val calm = if (lost) 0.3f else 1f
        val sway = sway(t) * calm
        val tip = sway(t - 0.22f) * calm
        limb(
            25f, 30f, 38f + 2 * minOf(sway, 0f), 30f + abs(sway), if (tip > 0) 38 + 5 * tip else 38 + 7 * tip, 20 + 3 * maxOf(tip, 0f),
            1.5f, 1.5f, 1.5f, 'M', 0.42f, up,
        )
        if (!film) for (y in HEAD until ART.size) {
            val row = if (lift > 0.02f) UP[y - HEAD] else ART[y]
            for (x in row.indices) put(x, y - up, row[x])
        }
        val dy = nod - up
        if (film) stamp(FILM, 0, 18 - up)
        for (y in 0 until HEAD) for (x in ART[y].indices) if (!lost || y >= EAR.size || x > 8) put(x + turn, y + dy, ART[y][x])
        if (film) stamp(FILM, 0, 18 - up)
        eyes(turn, dy, happy)
        if (happy) for (x in 11..13) put(x + turn, 16 + dy, 'P')
        if (lost) {
            stamp(EAR, turn - 1, dy)
            for (y in 15..16) for (x in 9..15) put(x + turn, y + dy, if (y == 15 && x in 11..13 || y == 16 && (x == 10 || x == 14)) 'D' else 'B')
        } else if (hat) hat(7 + turn, dy - 1)
        when {
            mood == Mood.LostWifi -> sign(WIFI, 30, 0.35f, 5)
            mood == Mood.LostCable -> {
                val pull = if (t % 2 < 0.25f) 1 else 0
                stamp(PLUG, pull - 13, 28)
                if (pull == 1) for (y in listOf(28, 31, 34)) put(if (y == 31) 4 else 3, y, 'O')
            }
            tired -> sign(EMPTY, 30, 0.6f, 2)
        }
        if (lift > 0.02f) {
            val on = ease(w, 0.4f, 0.6f) * (1 - ease(w, 2.1f, 2.3f))
            // It hits the ball each time that comes near.
            val swing = if (push) -12 + 6 * sin(8 * t) else if (playing) -45 + 25 * cos(2 * PI.toFloat() * play) else 22 + 24 * on * sin(2 * PI.toFloat() * (w - 0.55f) / 0.52f)
            val a = Math.toRadians((-82 + (82 + swing) * lift).toDouble())
            val x = 9f - (8.5f + 3.5f * lift) * cos(a).toFloat()
            val y = 23f - (8.5f + 3.5f * lift) * sin(a).toFloat()
            limb(9f, 23f, (9f + x) / 2 - 1.2f * lift, (23f + y) / 2 + 2 * lift, x, y, 2.6f, 1.9f, 2.3f, 'B', 0f, up)
            // Toes and the pad.
            for ((i, j) in listOf(-1 to -1, 1 to -1, -1 to 1, 0 to 1)) put(x.roundToInt() + i, y.roundToInt() - up + j, 'G')
        }
        if (playing) ball(play)
        if (push) stamp(BOX, -13, ART.size - BOX.size)
    }

    private fun ball(play: Float) {
        // In from the left, some hits, and off again.
        val away = 14 * (1 - ease(play, 0f, 0.6f)) + 14 * ease(play, PLAY - 0.6f, PLAY)
        val x = -4 - 5 * abs(sin(PI.toFloat() * play)) - away
        val y = 31 - 5 * abs(sin(2 * PI.toFloat() * play))
        for (edge in listOf(true, false)) for (i in -4..4) for (j in -4..4) {
            val d = i * i + j * j
            val r = if (edge) 13 else 7
            // The thread turns with it.
            val thread = abs(i * cos(x / 3) + j * sin(x / 3)) < 0.6f
            if (d <= r) put(x.roundToInt() + i, y.roundToInt() + j, if (edge) 'K' else if (thread) '4' else '2')
        }
    }

    private fun sleep() {
        // The upper half sinks and rises.
        val low = if (sin(PI.toFloat() * t / 2) > 0) 1 else 0
        val y0 = ART.size - SLEEP.size
        for (y in 13 until SLEEP.size) for (x in SLEEP[y].indices) put(x - 2, y0 + y, SLEEP[y][x])
        for (y in 0 until 13) for (x in SLEEP[y].indices) put(x - 2, y0 + y + low, SLEEP[y][x])
        for (i in 0..1) {
            val s = (t / 4 + i / 2f) % 1
            if (s < 0.85f) stamp(ZED, 20 + (3 * sin(6 * s)).roundToInt() + (6 * s).roundToInt(), 6 - (12 * s).roundToInt())
        }
    }

    private fun hat(x0: Int, y0: Int) {
        for (edge in listOf(true, false)) for (y in HAT.indices) for (x in HAT[y].indices) {
            val c = HAT[y][x]
            if (c == '.') continue
            if (!edge) put(x0 + x, y0 + y, c) else {
                put(x0 + x - 1, y0 + y, 'K')
                put(x0 + x + 1, y0 + y, 'K')
                put(x0 + x, y0 + y - 1, 'K')
            }
        }
    }

    private fun stamp(art: Array<String>, x0: Int, y0: Int) {
        for (y in art.indices) for (x in art[y].indices) put(x0 + x, y0 + y, art[y][x])
    }

    /** Beside the ear, lights up step by step. */
    private fun sign(art: Array<String>, x0: Int, each: Float, steps: Int) {
        val now = (t / each).toInt() % steps
        for (y in art.indices) for (x in art[y].indices) if (art[y][x] != '.') put(x0 + x, y - 6, if (art[y][x].digitToInt() <= now) 'O' else 'M')
    }

    private fun sway(t: Float) = sin(PI.toFloat() / 2 * t) * (0.75f + 0.25f * sin(0.7f * t))

    private fun eyes(dx: Int, dy: Int, happy: Boolean) {
        val shut = (1 - abs((t - nextBlink) / (BLINK / 2) - 1)).coerceIn(if (tired) 0.4f else 0f, 1f)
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

    /** Fur below the head. Its black edge does not count. */
    private fun onBody(x: Int, y: Int, up: Int): Boolean {
        if (y + up < HEAD || x + LEFT !in 0 until W || y + TOP !in 0 until H) return false
        val c = cells[(y + TOP) * W + x + LEFT]
        return c != 0 && c != COLOURS['K'.code]
    }

    /** A round line on a curve, black around it. The first part, up to [shade], is in the shadow of the body. */
    private fun limb(x0: Float, y0: Float, x1: Float, y1: Float, x2: Float, y2: Float, from: Float, r: Float, tipR: Float, tip: Char, shade: Float, up: Int) {
        // An arm grows out of the body, with no line between the two. The tail comes from behind.
        val grown = from > r
        fun line(x: Int, y: Int) {
            if (!grown || !onBody(x, y, up)) put(x, y, 'K')
        }
        for (edge in listOf(true, false)) for (i in 0..STEPS) {
            val s = i / STEPS.toFloat()
            val cx = (1 - s) * (1 - s) * x0 + 2 * s * (1 - s) * x1 + s * s * x2
            val cy = (1 - s) * (1 - s) * y0 + 2 * s * (1 - s) * y1 + s * s * y2
            val rr = if (s > 0.78f) tipR else from + (r - from) * minOf(s * 2, 1f)
            val c = if (s < shade) 'D' else if (s > 0.8f) tip else 'B'
            for (y in (cy - 4).toInt()..(cy + 4).toInt()) for (x in (cx - 4).toInt()..(cx + 4).toInt()) {
                if ((x - cx) * (x - cx) + (y - cy) * (y - cy) > rr * rr) continue
                if (!edge) put(x, y - up, c) else {
                    line(x + 1, y - up)
                    line(x - 1, y - up)
                    line(x, y + 1 - up)
                    line(x, y - 1 - up)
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
        const val PLAY = 6f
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
fun Cat(finger: () -> Offset?, joy: Boolean, modifier: Modifier = Modifier, pixel: Dp = 2.dp, awake: Boolean = true, mood: Mood = Mood.Home, tired: Boolean = false) {
    val puppet = remember { Puppet() }
    puppet.mood = mood
    puppet.tired = tired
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
            .tap("Wave", depth = 1f) { puppet.tap() }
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
