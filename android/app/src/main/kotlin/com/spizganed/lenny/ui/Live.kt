package com.spizganed.lenny.ui

import android.hardware.camera2.CameraMetadata
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.spizganed.lenny.App
import com.spizganed.lenny.Computer
import com.spizganed.lenny.Controls
import com.spizganed.lenny.Health
import com.spizganed.lenny.Link
import com.spizganed.lenny.Look
import com.spizganed.lenny.Quality
import com.spizganed.lenny.R
import com.spizganed.lenny.Side
import com.spizganed.lenny.Stream
import com.spizganed.lenny.WHITES
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.roundToInt

/** One manual control: a dial over [marks], the first tap of which leaves Auto. */
private class Tool(
    val name: String,
    val icon: Int,
    val marks: List<String>,
    val major: Int,
    val index: Int,
    val auto: Boolean,
    val set: Controls.(Int) -> Controls,
    val reset: Controls.() -> Controls,
    val shown: String = marks[index],
)

private val SHUTTERS = listOf(30, 40, 50, 60, 80, 100, 125, 160, 200, 250, 320, 400, 500, 640, 800, 1000, 1250, 1600, 2000, 2500, 3200, 4000)

private fun <T> List<T>.nearest(to: Float, value: (T) -> Float) = indices.minByOrNull { abs(ln(value(this[it]) / to)) } ?: 0

private fun near(diopters: Float) = when {
    diopters == 0f -> "Far"
    diopters < 1f -> "%.1f m".format(1 / diopters)
    else -> "${(100 / diopters).roundToInt()} cm"
}

/** Only what this camera can do. */
private fun tools(app: App, side: Side): List<Tool> = buildList {
    val c = app.controls
    side.ev?.let { r ->
        val steps = (r.lower..r.upper).toList()
        add(Tool(
            "Brightness", R.drawable.ic_sun, steps.map { "%+.1f".format(it * side.evStep).replace("+0.0", "0").replace("-0.0", "0") },
            (1 / side.evStep).roundToInt(), steps.indexOf(c.ev), c.ev == 0,
            { copy(ev = steps[it], iso = null, shutter = null) }, { copy(ev = 0) },
        ))
    }
    if (app.stream.fast && app.link is Link.Live) return@buildList // The camera keeps the others on Auto.
    val iso = side.iso
    val shutter = side.shutter
    if (iso != null && shutter != null) {
        // ISO and shutter go manual together, from what Auto uses now: the picture does not jump.
        val isos = (0..60).map { (100 * 2f.pow((it - 3) / 3f)).roundToInt() }.filter { it in iso.lower..minOf(iso.upper, 12800) }
        val speeds = SHUTTERS.filter { 1_000_000_000L / it in shutter.lower..shutter.upper }
        val nowIso = c.iso ?: app.camera.iso
        val nowShutter = c.shutter ?: app.camera.shutter
        val i = isos.nearest(nowIso.toFloat()) { it.toFloat() }
        val s = speeds.nearest(1e9f / nowShutter) { it.toFloat() }
        val free: Controls.() -> Controls = { copy(iso = null, shutter = null) }
        add(Tool("ISO", R.drawable.ic_aperture, isos.map { "$it" }, 3, i, c.iso == null, { copy(iso = isos[it], shutter = nowShutter, ev = 0) }, free))
        add(Tool("Shutter", R.drawable.ic_timer, speeds.map { "1/$it" }, 3, s, c.iso == null, { copy(shutter = 1_000_000_000L / speeds[it], iso = nowIso, ev = 0) }, free))
    }
    if (side.closest > 0) {
        // Even steps in diopters are even steps for the eye.
        val steps = (0..40).map { side.closest * it / 40 }
        add(Tool(
            "Focus", R.drawable.ic_focus, steps.map(::near),
            5, c.focus?.let { f -> steps.indexOfFirst { it >= f - 0.001f } } ?: 0, c.focus == null && c.point == null,
            { copy(focus = steps[it], point = null) }, { copy(focus = null, point = null) },
            if (c.focus != null) near(c.focus) else if (c.point != null) "Point" else "Auto",
        ))
    }
    val auto = Triple(CameraMetadata.CONTROL_AWB_MODE_AUTO, "Auto", 0)
    val whites = WHITES.toMutableList().apply { add(2, auto) }.filter { it.first in side.whites }
    if (whites.size > 1) {
        add(Tool(
            "Colour", R.drawable.ic_thermometer, whites.map { it.second }, 1, whites.indexOfFirst { it.first == c.white }.coerceAtLeast(0),
            c.white == auto.first && c.kelvin == null, { copy(white = whites[it].first, kelvin = null) }, { copy(white = auto.first, kelvin = null) },
            c.kelvin?.let { "$it K" } ?: whites.find { it.first == c.white }?.second ?: "Auto",
        ))
    }
}

@Composable
fun BoxScope.LiveControls(app: App, live: Boolean, sideways: Boolean, safe: PaddingValues, finger: () -> Offset?, dark: () -> Unit) {
    val side = app.camera.side ?: return
    val pc = (app.link as? Link.Live)?.to
    var name by remember { mutableStateOf("") }
    if (pc != null) name = pc.name
    var open by remember(side) { mutableStateOf<String?>(null) }

    // They come in after the picture has started to grow, and leave first.
    AnimatedVisibility(
        live, Modifier.align(Alignment.TopCenter),
        enter = slideInVertically(spring(0.82f, 300f)) { -it } + fadeIn(tween(200, 120)),
        exit = slideOutVertically(spring(1f, 700f)) { -it } + fadeOut(tween(120)),
    ) {
        Column(Modifier.fillMaxWidth().padding(safe).padding(12.dp), Arrangement.spacedBy(8.dp)) {
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.Top) {
                Box(Modifier.weight(1f).padding(end = 8.dp)) { Status(app, name) }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    RoundButton(
                        if (app.paused) R.drawable.ic_play else R.drawable.ic_pause, if (app.paused) "Show my camera again" else "Pause, camera off",
                        on = app.paused, fill = LocalPalette.current.panel,
                    ) { app.paused = !app.paused }
                    RoundButton(R.drawable.ic_moon, "Go dark, stay live", fill = LocalPalette.current.panel, onClick = dark)
                    End { app.disconnect() }
                }
            }
            if (app.stats && !app.paused) Stats(app)
        }
    }

    AnimatedVisibility(live && app.paused, Modifier.align(Alignment.Center), enter = fadeIn(tween(200)), exit = fadeOut(tween(160))) {
        Column(Modifier.padding(24.dp), Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
            if (app.cat) Cat(finger, joy = false, pixel = 3.dp, awake = !app.dark, mood = Mood.Sleep)
            Txt("Your camera is off", Type.title)
            Txt(if (app.cat) "The call sees a sleeping cat" else "The call sees \u201cBe right back\u201d", Type.body, color = LocalPalette.current.muted)
            Box(Modifier.padding(top = 12.dp).widthIn(max = 220.dp)) { PrimaryButton("Go on", R.drawable.ic_play) { app.paused = false } }
        }
    }

    AnimatedVisibility(
        live && !app.paused, Modifier.align(if (sideways) Alignment.BottomEnd else Alignment.BottomCenter),
        enter = slideInVertically(spring(0.82f, 300f)) { it } + fadeIn(tween(200, 120)),
        exit = slideOutVertically(spring(1f, 700f)) { it } + fadeOut(tween(120)),
    ) {
        Column(
            Modifier.padding(safe).padding(12.dp).widthIn(max = 420.dp).fillMaxWidth(),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterHorizontally,
        ) {
            Hint(app)
            Note(app)
            AllAuto(app)
            if (app.cat && !sideways) {
                // It sits on the lenses. The canvas has more room at the right, for the tail.
                val lost = (app.link as? Link.Live)?.takeIf { it.lost }
                val mood = if (lost == null) Mood.Film else if (lost.to.wired) Mood.LostCable else Mood.LostWifi
                Cat(finger, joy = lost == null, Modifier.offset(9.dp, 12.dp), 1.5.dp, awake = !app.dark, mood = mood, tired = app.tired)
            }
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                val fill = LocalPalette.current.panel
                if (side.torch) {
                    RoundButton(R.drawable.ic_flashlight, "Light", on = app.controls.torch, size = 52.dp, fill = fill) { app.control { copy(torch = !torch) } }
                } else {
                    Box(Modifier.size(52.dp))
                }
                Lenses(app, side)
                if (app.camera.other != null) FlipButton(app, fill, 52.dp) else Box(Modifier.size(52.dp))
            }
            Dock(app, side, open) { open = it }
        }
    }
}

@Composable
fun LiveDot(pulse: Boolean = true) {
    val beat = if (pulse) {
        rememberInfiniteTransition(label = "live").animateFloat(0f, 1f, infiniteRepeatable(tween(1800), RepeatMode.Restart), label = "live").value
    } else {
        1f
    }
    Canvas(Modifier.size(8.dp)) {
        drawCircle(OnStage.live, size.width / 2 * (1 + 1.4f * beat), alpha = (1 - beat) * 0.5f)
        drawCircle(OnStage.live)
    }
}

/** Where the picture goes. A tap shows the numbers. */
@Composable
private fun Status(app: App, name: String) {
    val p = LocalPalette.current
    var more by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(24.dp)
    Column(
        Modifier
            .tap(if (more) "Less" else "Details", depth = 0.97f) { more = !more }
            .background(p.panel, shape)
            .border(1.dp, p.border, shape)
            .animateContentSize(spring(0.8f, 420f))
            .padding(horizontal = 16.dp),
    ) {
        Row(Modifier.height(48.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            val lost = (app.link as? Link.Live)?.lost == true
            if (lost) Spinner(p.warn, 14.dp) else LiveDot()
            Txt(name, Type.label, Modifier.widthIn(max = 150.dp), lines = 1)
            val trouble = when {
                lost -> "Connecting again"
                app.stream.tooHot -> "Too hot"
                app.camera.health == Health.CameraBusy -> "Another app has the camera"
                app.camera.health == Health.CameraFailed -> "The camera does not start"
                else -> null
            }
            Txt(trouble ?: if (app.paused) "Paused" else "${app.latency} ms", Type.number, color = if (trouble != null) p.warn else p.muted, lines = 1)
        }
        if (more) {
            Column(Modifier.padding(bottom = 14.dp), Arrangement.spacedBy(6.dp)) {
                Box(Modifier.widthIn(max = 270.dp).background(p.control, CircleShape).padding(3.dp)) {
                    Segments(Quality.entries, app.stream.quality, Quality::label, Modifier.fillMaxWidth(), height = 40.dp) { app.quality = it }
                }
                Txt(app.stream.quality?.about ?: "Picked on the computer", Type.small, Modifier.padding(start = 4.dp, bottom = 6.dp), p.muted)
                val mode = app.stream.mode
                for ((k, v) in listOf("Picture" to "${mode.w} × ${mode.h}, ${mode.fps} fps", "Limit" to "${(app.stream.kbps / 1000f).roundToInt()} Mbit/s", "Lost" to "${app.stream.lost} frames")) {
                    Row(Modifier.padding(start = 4.dp)) { Txt(k, Type.small, Modifier.widthIn(min = 72.dp), p.muted); Txt(v, Type.number) }
                }
            }
        }
    }
}

/**
 * The pulse of the stream: a bar for each second, as high as the data that went out. Full height is
 * the bitrate the link may use now. A second that lost frames is orange.
 */
@Composable
private fun Stats(app: App) {
    val p = LocalPalette.current
    val s = app.stream
    val now = s.traffic.lastOrNull()
    val lost = s.traffic.sumOf { it.lost }
    Row(
        Modifier.background(p.panel, CircleShape).border(1.dp, p.border, CircleShape).height(32.dp).padding(horizontal = 14.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        Canvas(Modifier.size((Stream.SECONDS * 3 - 1).dp, 16.dp)) {
            val w = 2.dp.toPx()
            val top = maxOf(s.kbps * 125L, s.traffic.maxOfOrNull { it.bytes } ?: 0, 1)
            repeat(Stream.SECONDS) { i ->
                val second = s.traffic.getOrNull(i - Stream.SECONDS + s.traffic.size)
                val h = maxOf(size.height * (second?.bytes ?: 0) / top, w)
                val color = if (second == null) p.border else if (second.lost > 0) p.warn else p.accent
                drawRoundRect(color, Offset(i * 3.dp.toPx(), size.height - h), Size(w, h), CornerRadius(w / 2))
            }
        }
        val tiny = Type.number.copy(fontSize = 11.sp)
        Txt("%.1f Mbit/s".format((now?.bytes ?: 0) * 8 / 1e6), tiny, lines = 1)
        val fps = now?.frames ?: 0
        val res = if (s.mode.h == 2160) "4K" else "${s.mode.h}p"
        Txt("$res $fps fps", tiny, color = if (now != null && fps < s.mode.fps * 0.85) p.warn else p.text, lines = 1)
        // Only when there is something to say.
        if (lost > 0) Txt("$lost lost", tiny, color = p.warn, lines = 1)
    }
}

/** Two taps: one touch by accident must not end a call. */
@Composable
private fun End(end: () -> Unit) {
    val p = LocalPalette.current
    var sure by remember { mutableStateOf(false) }
    LaunchedEffect(sure) {
        if (sure) {
            delay(3000)
            sure = false
        }
    }
    Row(
        Modifier
            .semantics { contentDescription = if (sure) "Disconnect now" else "Disconnect" }
            .tap(depth = 0.92f) { if (sure) end() else sure = true }
            .background(p.panel, CircleShape)
            .border(1.dp, if (sure) p.danger else p.border, CircleShape)
            .height(48.dp)
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(R.drawable.ic_power, if (sure) p.danger else p.text)
        AnimatedVisibility(
            sure, enter = expandHorizontally(spring(0.8f, 480f)) + fadeIn(), exit = shrinkHorizontally(spring(1f, 600f)) + fadeOut(tween(80)),
        ) { Txt("Disconnect", Type.label, Modifier.padding(start = 10.dp, end = 4.dp), p.danger, lines = 1) }
    }
}

/** Once, the first time live. */
@Composable
private fun Hint(app: App) {
    LaunchedEffect(Unit) {
        if (app.hint) {
            delay(6000)
            app.hint = false
        }
    }
    AnimatedVisibility(app.hint, enter = fadeIn(), exit = fadeOut() + scaleOut(targetScale = 0.94f)) {
        Bar { Txt("Pinch to zoom. Tap to focus, then slide for light.", Type.small, Modifier.padding(16.dp, 10.dp), align = TextAlign.Center) }
    }
}

/** What changed by itself, for a few seconds. */
@Composable
private fun Note(app: App) {
    var last by remember { mutableStateOf("") }
    app.note?.let { last = it }
    AnimatedVisibility(app.note != null, enter = fadeIn(), exit = fadeOut() + scaleOut(targetScale = 0.94f)) {
        Bar { Txt(last, Type.small, Modifier.padding(16.dp, 10.dp), align = TextAlign.Center) }
    }
}

private fun times(z: Float) = (if (abs(z - z.roundToInt()) < 0.05f) "${z.roundToInt()}" else "%.1f".format(z)) + "×"

/** The lenses are stops of one zoom. A tap glides there; the lens in use shows the exact zoom. */
@Composable
private fun Lenses(app: App, side: Side) {
    val scope = rememberCoroutineScope()
    var glide by remember { mutableStateOf<Job?>(null) }
    var goal by remember { mutableFloatStateOf(0f) }
    val zoom = app.controls.zoom
    val moving = glide?.isActive == true
    val current = side.stops.lastOrNull { it <= (if (moving) goal else zoom) + 0.01f } ?: side.stops.first()
    // Lenses that Android gives only as another camera.
    val others = app.camera.sides.filter { it.front == side.front && it !== side }
    val stops = (side.stops + others.flatMap { it.stops }).distinct().sorted()
    Bar {
        Segments(
            stops, current, { if (it == current) times(zoom) else times(it).dropLast(1) },
            Modifier.padding(4.dp), height = 44.dp, itemWidth = 56.dp,
        ) { stop ->
            glide?.cancel()
            if (stop !in side.stops) return@Segments app.use(others.first { stop in it.stops })
            goal = stop
            glide = scope.launch {
                // In powers: the zoom looks even from end to end.
                Animatable(ln(app.controls.zoom)).animateTo(ln(stop), spring(1f, 160f, 0.002f)) {
                    app.control { copy(zoom = exp(value).coerceIn(side.zoom)) }
                }
                app.control { copy(zoom = stop) }
            }
        }
    }
}

@Composable
fun FlipButton(app: App, fill: Color, size: Dp = 48.dp) {
    var turns by remember { mutableFloatStateOf(0f) }
    RoundButton(R.drawable.ic_switch_camera, "Switch camera", turn = turns, size = size, fill = fill) {
        turns += 180f
        app.flip()
    }
}

@Composable
private fun Dock(app: App, side: Side, open: String?, setOpen: (String?) -> Unit) {
    val p = LocalPalette.current
    val worn = app.worn
    val all = tools(app, side) + Tool(LOOKS, R.drawable.ic_sparkles, listOf(""), 1, 0, worn == null, { this }, { this }, worn?.name.orEmpty())
    val shape = RoundedCornerShape(28.dp)
    Column(Modifier.fillMaxWidth().background(p.panel, shape).border(1.dp, p.border, shape).padding(8.dp)) {
        AnimatedContent(
            open,
            transitionSpec = {
                (fadeIn(tween(180, 60)) + scaleIn(spring(0.85f, 420f), 0.96f)) togetherWith fadeOut(tween(90)) using
                    SizeTransform(false) { _, _ -> spring(0.84f, 420f) }
            },
            label = "tool",
        ) { name ->
            val tool = all.find { it.name == name }
            if (name == LOOKS) {
                Looks(app, worn)
            } else if (tool == null) {
                Box(Modifier.fillMaxWidth())
            } else {
                Column(Modifier.fillMaxWidth().padding(top = 6.dp)) {
                    Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                        Txt(tool.name, Type.label, Modifier.weight(1f), p.muted)
                        Txt(tool.shown, Type.number.copy(fontSize = Type.title.fontSize))
                        Box(Modifier.weight(1f), Alignment.CenterEnd) {
                            Box(
                                Modifier
                                    .semantics { selected = tool.auto }
                                    .tap(depth = 0.92f) { app.control(tool.reset) }
                                    .height(40.dp)
                                    .background(if (tool.auto) Cobalt else p.control, CircleShape)
                                    .padding(horizontal = 16.dp),
                                Alignment.Center,
                            ) { Txt("Auto", Type.number) }
                        }
                    }
                    Dial(tool.marks.size, tool.index, tool.name, tool.marks[tool.index], Modifier.fillMaxWidth().padding(vertical = 4.dp), tool.major) { i ->
                        app.control { tool.set(this, i) }
                    }
                }
            }
        }
        if (app.stream.fast) Txt(
            "At 60 pictures a second the camera sets the rest by itself", Type.small,
            Modifier.fillMaxWidth().padding(vertical = 6.dp), p.muted, TextAlign.Center,
        )
        Row(Modifier.fillMaxWidth()) {
            all.forEach { tool -> ToolButton(tool, open == tool.name, Modifier.weight(1f)) { setOpen(tool.name.takeIf { it != open }) } }
        }
    }
}

private const val LOOKS = "Looks"

/** What was saved, and a place to save what is on now. */
@Composable
private fun Looks(app: App, worn: Look?) {
    val p = LocalPalette.current
    var name by remember { mutableStateOf<String?>(null) }
    val typed = name
    if (typed != null) {
        val focus = remember { FocusRequester() }
        LaunchedEffect(Unit) { focus.requestFocus() }
        fun save() {
            typed.trim().takeIf { it.isNotEmpty() }?.let(app::saveLook)
            name = null
        }
        Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 4.dp, bottom = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            BasicTextField(
                typed, { name = it.take(16) }, Modifier.weight(1f).focusRequester(focus),
                textStyle = Type.label.copy(color = p.text),
                singleLine = true,
                cursorBrush = SolidColor(p.accent),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { save() }),
                decorationBox = { field ->
                    if (typed.isEmpty()) Txt("A name, like Desk or Evening", Type.label, color = p.muted)
                    field()
                },
            )
            RoundButton(R.drawable.ic_x, "Cancel", size = 44.dp) { name = null }
            RoundButton(R.drawable.ic_check, "Save", size = 44.dp) { save() }
        }
        return
    }
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(4.dp, 4.dp, 4.dp, 12.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        app.looks.forEach { look ->
            val on = look == worn
            Row(
                Modifier.semantics { selected = on }.tap(depth = 0.94f) { app.wear(look) }
                    .background(if (on) Cobalt else p.control, CircleShape).height(44.dp).padding(start = 18.dp, end = if (on) 4.dp else 18.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Txt(look.name, Type.label, lines = 1)
                if (on) {
                    Remove(look) { app.dropLook(look) }
                }
            }
        }
        if (worn == null) {
            Row(
                Modifier.tap(depth = 0.94f) { name = "" }.border(1.dp, p.border, CircleShape).height(44.dp).padding(horizontal = 18.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) { Txt("Save this look", Type.label, color = p.accent) }
        }
    }
}

/** Two taps, as [End]: there is no way back. */
@Composable
private fun Remove(look: Look, remove: () -> Unit) {
    var sure by remember(look) { mutableStateOf(false) }
    LaunchedEffect(sure) {
        if (sure) {
            delay(3000)
            sure = false
        }
    }
    Box(
        Modifier
            .semantics { contentDescription = if (sure) "Delete ${look.name} now" else "Delete ${look.name}" }
            .tap(depth = 0.88f) { if (sure) remove() else sure = true }
            .heightIn(min = 40.dp).widthIn(min = 40.dp).padding(horizontal = 10.dp),
        Alignment.Center,
    ) { if (sure) Txt("Delete?", Type.label, lines = 1) else Icon(R.drawable.ic_x, LocalPalette.current.text, 16.dp) }
}

@Composable
private fun ToolButton(tool: Tool, on: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val p = LocalPalette.current
    val fill by animateColorAsState(if (on) p.control else Color.Transparent, Motion.fade(), label = "fill")
    val tint by animateColorAsState(if (!tool.auto) p.accent else if (on) p.text else p.muted, Motion.fade(), label = "tint")
    val lift by animateFloatAsState(if (on) 1f else 0f, Motion.touch(), label = "lift")
    Column(
        modifier
            .semantics { selected = on }
            .tap(depth = 0.92f, onClick = onClick)
            .background(fill, RoundedCornerShape(20.dp))
            .height(62.dp),
        Arrangement.spacedBy(5.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        Icon(tool.icon, tint, 22.dp, Modifier.graphicsLayer {
            scaleX = 1f + 0.1f * lift
            scaleY = scaleX
        })
        // Off Auto, the value stands in for the name.
        Txt(if (tool.auto) tool.name else tool.shown, Type.small.copy(fontSize = 11.sp), color = tint, lines = 1)
    }
}

/** Shows up as soon as something is manual, and undoes all of it. */
@Composable
private fun AllAuto(app: App) {
    val p = LocalPalette.current
    AnimatedVisibility(
        !app.controls.auto,
        enter = fadeIn() + expandVertically(spring(0.86f, 480f)) + scaleIn(spring(0.7f, 500f), 0.8f),
        exit = fadeOut() + shrinkVertically(spring(1f, 600f)) + scaleOut(targetScale = 0.8f),
    ) {
        Row(
            Modifier
                .tap("Everything back to Auto", depth = 0.94f) { app.control { Controls(zoom = zoom, torch = torch, steady = steady) } }
                .background(p.panel, CircleShape)
                .border(1.dp, p.border, CircleShape)
                .height(44.dp)
                .padding(horizontal = 18.dp),
            Arrangement.spacedBy(8.dp),
            Alignment.CenterVertically,
        ) {
            Icon(R.drawable.ic_rotate_ccw, p.text, 16.dp)
            Txt("Back to Auto", Type.label)
        }
    }
}
