package com.spizganed.lenny.ui

import android.content.Context
import android.graphics.SurfaceTexture
import android.view.Surface
import android.view.TextureView
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroidSize
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import com.spizganed.lenny.App
import com.spizganed.lenny.Camera
import com.spizganed.lenny.Side
import com.spizganed.lenny.toFrame
import com.spizganed.lenny.upright
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** The picture: it fills its box, and pinch, tap and slide work right on it. */
@Composable
fun Stage(app: App, allowed: Boolean, live: Boolean, modifier: Modifier = Modifier) {
    val scene = app.scene
    val camera = app.camera
    val shown by animateFloatAsState(if ((camera.showing || scene) && !app.paused) 1f else 0f, Motion.scene(), label = "picture")

    BoxWithConstraints(modifier.background(Color.Black).clipToBounds(), Alignment.Center) {
        LocalConfiguration.current // a new rotation draws again
        val rotation = LocalView.current.display?.rotation ?: 0
        val sideways = rotation % 2 == 1
        // Fill the box, cut what is over.
        val ratio = Camera.PREVIEW.width.toFloat() / Camera.PREVIEW.height
        val aspect = if (sideways) ratio else 1 / ratio
        val wide = maxWidth / maxHeight > aspect
        val w = if (wide) maxWidth else maxHeight * aspect
        val h = if (wide) maxWidth / aspect else maxHeight

        Box(
            Modifier.requiredSize(w, h).gestures(app, live, rotation),
            Alignment.Center,
        ) {
            val picture = Modifier
                .requiredSize(if (sideways) h else w, if (sideways) w else h)
                .graphicsLayer {
                    alpha = shown.coerceIn(0f, 1f)
                    // A camera that starts eases in.
                    val s = 1.06f - 0.06f * shown
                    scaleX = s
                    scaleY = s
                    rotationZ = -90f * rotation
                }
            when {
                scene -> TestPicture(picture)
                allowed -> AndroidView({ Preview(it, camera) }, picture)
            }
            if (app.grid) Grid()
            FocusMark(app, rotation)
        }
    }
}

/**
 * The camera takes the size of its picture from the buffers. A TextureView sets them to its own size again, without a word,
 * when the app comes back, also while the camera starts. Then the picture is squashed. These buffers keep their size.
 */
private class Buffers : SurfaceTexture(false) {
    init {
        setDefaultBufferSize(0, 0)
    }

    override fun setDefaultBufferSize(w: Int, h: Int) = super.setDefaultBufferSize(Camera.PREVIEW.width, Camera.PREVIEW.height)
}

private class Preview(context: Context, private val camera: Camera) : TextureView(context) {
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        val buffers = Buffers()
        setSurfaceTexture(buffers)
        camera.preview(Surface(buffers))
    }

    /** The view then releases the buffers by itself. */
    override fun onDetachedFromWindow() {
        camera.preview(null)
        super.onDetachedFromWindow()
    }
}

/** Quarters clockwise from the frame to the picture on this screen. */
private fun Side.turns(rotation: Int) = orientation / 90 + if (front) rotation else -rotation

private fun Modifier.gestures(app: App, live: Boolean, rotation: Int) = this.then(
    if (!live) Modifier else Modifier.pointerInput(app.camera.side, rotation) {
        val side = app.camera.side ?: return@pointerInput
        val slop = viewConfiguration.touchSlop
        awaitEachGesture {
            val down = awaitFirstDown()
            var pinch = false
            var slide = 0f
            var moved = Offset.Zero
            var sliding = false
            val ev = app.controls.ev
            while (true) {
                val event = awaitPointerEvent()
                if (event.changes.count { it.pressed } > 1) {
                    pinch = true
                    if (event.calculateCentroidSize() > 0) {
                        val z = event.calculateZoom()
                        if (z != 1f) app.control { copy(zoom = (zoom * z).coerceIn(side.zoom)) }
                    }
                    event.changes.forEach { it.consume() }
                } else if (!pinch) {
                    // After a tap to focus, up and down changes the brightness.
                    val step = event.changes[0].positionChange()
                    slide += step.y
                    moved += step
                    if (moved.getDistance() > slop) sliding = true
                    val range = side.ev
                    if (sliding && app.controls.point != null && app.controls.iso == null && range != null) {
                        val span = 260.dp.toPx() / (range.upper - range.lower)
                        app.control { copy(ev = (ev - (slide / span).roundToInt()).coerceIn(range.lower, range.upper)) }
                        event.changes[0].consume()
                    }
                }
                if (event.changes.none { it.pressed }) break
            }
            if (!pinch && !sliding) {
                val spot = Offset(down.position.x / size.width, down.position.y / size.height)
                app.control { copy(point = spot.toFrame(side.turns(rotation), side.front), focus = null, ev = 0) }
            }
        }
    },
)

@Composable
private fun Grid() = Canvas(Modifier.fillMaxSize()) {
    for (i in 1..2) {
        val (x, y) = size.width * i / 3 to size.height * i / 3
        drawLine(Color.White, Offset(x, 0f), Offset(x, size.height), 1.dp.toPx(), alpha = 0.28f)
        drawLine(Color.White, Offset(0f, y), Offset(size.width, y), 1.dp.toPx(), alpha = 0.28f)
    }
}

/** The corners of the logo close around the point, then step back. Next to them: the brightness. */
@Composable
private fun FocusMark(app: App, rotation: Int) {
    val point = app.controls.point?.let { p -> app.camera.side?.let { p.upright(it.turns(rotation), it.front) } }
    var last by remember { mutableStateOf(Offset(0.5f, 0.5f)) }
    if (point != null) last = point
    val grip = remember { Animatable(1f) }
    val alpha = remember { Animatable(0f) }
    val haptics = LocalHapticFeedback.current
    val ev = app.controls.ev
    val range = app.camera.side?.ev
    val evAt by animateFloatAsState(if (range != null) ev.toFloat() / range.upper else 0f, Motion.touch(), label = "ev")

    LaunchedEffect(point) {
        if (point == null) {
            alpha.animateTo(0f, Motion.fade())
            return@LaunchedEffect
        }
        haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
        grip.snapTo(1.5f)
        launch { alpha.animateTo(1f, Motion.fade()) }
        grip.animateTo(1f, Motion.touch())
    }
    LaunchedEffect(point, ev) {
        if (point == null) return@LaunchedEffect
        if (ev != 0) haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
        launch { alpha.animateTo(1f, Motion.fade()) }
        delay(2200)
        alpha.animateTo(0.35f, tween(500))
    }
    Canvas(Modifier.fillMaxSize()) {
        if (alpha.value == 0f) return@Canvas
        val c = Offset(last.x * size.width, last.y * size.height)
        val r = 36.dp.toPx() * grip.value
        val arm = r * 0.55f
        val line = 2.dp.toPx()
        val a = alpha.value
        for ((sx, sy) in listOf(-1f to -1f, 1f to -1f, 1f to 1f, -1f to 1f)) {
            val corner = c + Offset(r * sx, r * sy)
            val tint = if (sx < 0 && sy > 0) OnStage.accent else Color.White
            drawLine(tint, corner, corner - Offset(arm * sx, 0f), line, StrokeCap.Square, alpha = a)
            drawLine(tint, corner, corner - Offset(0f, arm * sy), line, StrokeCap.Square, alpha = a)
        }
        if (range != null && app.controls.iso == null) {
            // On the other side when there is no room.
            val x = c.x + if (c.x + r + 40.dp.toPx() < size.width) r + 22.dp.toPx() else -(r + 22.dp.toPx())
            val half = 44.dp.toPx()
            drawLine(Color.White, Offset(x, c.y - half), Offset(x, c.y + half), line, StrokeCap.Round, alpha = a * 0.4f)
            drawCircle(Color.White, 6.dp.toPx(), Offset(x, c.y - half * evAt), alpha = a)
        }
    }
}

/** The corners of the logo wait for the code of the computer. */
@Composable
fun ScanFrame(on: Boolean) = AnimatedVisibility(on, enter = fadeIn(tween(200)), exit = fadeOut(tween(160))) {
    val grip = remember { Animatable(1.25f) }
    LaunchedEffect(Unit) { grip.animateTo(1f, Motion.scene()) }
    Box(Modifier.fillMaxSize(), Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val s = minOf(size.width, size.height) * 0.62f * grip.value
            mark(OnStage, Size(s, s), ring = 0f, u = 5.dp.toPx() / 62f)
        }
        Bar(Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp)) {
            Txt("Point at the code on your PC", Type.small, Modifier.padding(16.dp, 10.dp), OnStage.text)
        }
    }
}

@Composable
private fun TestPicture(modifier: Modifier) = Canvas(modifier) {
    drawRect(Brush.verticalGradient(listOf(Color(0xFFBFD4E6), Color(0xFFE9D8C3), Color(0xFF8A6F5A))))
    drawCircle(Color(0xFFFFF4DC), size.width * 0.13f, Offset(size.width * 0.74f, size.height * 0.2f))
    drawRoundRect(Color(0xFF3E4A59), Offset(size.width * 0.1f, size.height * 0.68f), Size(size.width * 0.8f, size.height * 0.5f), CornerRadius(size.width * 0.3f))
    drawCircle(Color(0xFFD9A98A), size.width * 0.2f, Offset(size.width * 0.5f, size.height * 0.53f))
}
