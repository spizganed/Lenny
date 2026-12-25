package com.spizganed.lenny.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import com.spizganed.lenny.App
import com.spizganed.lenny.Link
import com.spizganed.lenny.R
import kotlinx.coroutines.delay
import kotlin.random.Random

/**
 * One screen. The picture is always there: it waits as a card above the
 * connect panel, and grows to the whole screen when a computer connects.
 */
@Composable
fun Screen(app: App, allowed: Boolean, askCamera: () -> Unit) {
    val scene = app.scene
    val p = LocalPalette.current
    val live = app.link is Link.Live
    val grow by animateFloatAsState(if (live) 1f else 0f, Motion.scene(), label = "grow")
    val g = grow.coerceIn(0f, 1f)
    var pages by remember { mutableStateOf(emptyList<Page>()) }
    val open = { page: Page -> pages += page }
    val back = { pages = pages.dropLast(1) }
    val dark = app.dark
    var touches by remember { mutableIntStateOf(0) }
    // For the eyes of the cat: here until a moment after the touch.
    var finger by remember { mutableStateOf<Offset?>(null) }
    LaunchedEffect(touches) {
        delay(4000)
        finger = null
    }
    LaunchedEffect(live) { if (!live) app.dark(false) }

    LaunchedEffect(live, app.idleDark, touches, dark) {
        if (!live || !app.idleDark || dark) return@LaunchedEffect
        delay(60_000)
        app.dark(true)
    }

    BoxWithConstraints(
        Modifier.fillMaxSize().background(p.page).pointerInput(Unit) {
            awaitEachGesture {
                var event = awaitPointerEvent(PointerEventPass.Initial)
                touches++
                while (event.changes.any { it.pressed }) {
                    finger = event.changes.first().position
                    event = awaitPointerEvent(PointerEventPass.Initial)
                }
            }
        },
    ) {
        val sideways = maxWidth > maxHeight
        val safe = WindowInsets.safeDrawing.asPaddingValues()
        val dir = LocalLayoutDirection.current
        val left = safe.calculateStartPadding(dir)
        val right = safe.calculateEndPadding(dir)
        val top = safe.calculateTopPadding()
        val bottom = safe.calculateBottomPadding()
        val density = LocalDensity.current
        var panelSize by remember { mutableStateOf(IntSize.Zero) }
        val panelW = with(density) { panelSize.width.toDp() }
        val panelH = with(density) { panelSize.height.toDp() }

        Box(
            Modifier
                .fillMaxSize()
                .padding(
                    start = lerp(left + 16.dp, 0.dp, g),
                    top = lerp(top + 64.dp, 0.dp, g),
                    end = lerp(if (sideways) panelW + right + 16.dp else right + 16.dp, 0.dp, g),
                    bottom = lerp(if (sideways) bottom + 16.dp else panelH, 0.dp, g),
                )
                .clip(RoundedCornerShape(lerp(28.dp, 0.dp, g))),
        ) {
            Stage(app, allowed, live, Modifier.fillMaxSize())
            ScanFrame(app.scanning)
            if (!allowed && !scene) Permission(askCamera)
            if (allowed || scene) {
                CompositionLocalProvider(LocalPalette provides OnStage) {
                    AnimatedVisibility(
                        !live && app.camera.other != null, Modifier.align(Alignment.BottomEnd).padding(12.dp), enter = fadeIn(tween(160)), exit = fadeOut(tween(160)),
                    ) { FlipButton(app, OnStage.panel) }
                }
            }
        }

        // Waiting.
        val calm = 1f - g
        if (calm > 0.01f) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(start = left + 20.dp, end = right + 12.dp, top = top + 8.dp)
                    .graphicsLayer {
                        alpha = calm
                        translationY = -24.dp.toPx() * g
                    },
                Arrangement.SpaceBetween,
                Alignment.CenterVertically,
            ) {
                Logo()
                Box(
                    Modifier.semantics { contentDescription = "Settings" }.tap(depth = 0.88f) { open(Page.Settings) }.size(48.dp),
                    Alignment.Center,
                ) { Icon(R.drawable.ic_settings_2, p.muted, 22.dp) }
            }
            Box(
                Modifier
                    .align(if (sideways) Alignment.CenterEnd else Alignment.BottomCenter)
                    .then(if (sideways) Modifier.width(360.dp).padding(end = right, top = top + 48.dp) else Modifier.widthIn(max = 520.dp).fillMaxWidth())
                    .onSizeChanged { panelSize = it }
                    .padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = bottom.coerceAtLeast(16.dp))
                    .graphicsLayer {
                        alpha = calm * calm
                        if (sideways) translationX = size.width * g else translationY = size.height * 0.6f * g
                    },
            ) { ConnectPanel(app, allowed || scene, askCamera, open) }
            // It sits on the panel, in front of the picture.
            if (!sideways && app.cat) Box(
                Modifier
                    .align(Alignment.BottomCenter)
                    .widthIn(max = 520.dp)
                    .fillMaxWidth()
                    .padding(start = 20.dp, bottom = (panelH - 17.dp).coerceAtLeast(0.dp))
                    .graphicsLayer {
                        alpha = calm * calm
                        translationY = panelSize.height * 0.6f * g
                    },
            ) { Cat({ finger }, joy = app.computers.isNotEmpty() || app.link !is Link.Off, awake = pages.isEmpty() && !app.guide, tired = app.tired) }
        }

        // Live.
        CompositionLocalProvider(LocalPalette provides OnStage) {
            LiveControls(app, live, sideways, safe, { finger }) { app.dark(true) }
        }
        Blackout(dark, app) { app.dark(false) }
        Sheet(pages.lastOrNull(), { pages = emptyList() }) { page ->
            when (page) {
                Page.Settings -> SettingsPage(app, back, { pages = emptyList(); app.guide = true }, open)
                is Page.News -> NewsPage(app.updates, page.release, app.cat, back)
                Page.About -> AboutPage(app, back, open)
                Page.Licences -> LicencesPage(back, open)
                is Page.Licence -> LicencePage(page, back)
            }
        }
        Guide(app, allowed, askCamera) { finger }

        BackHandler(live && !dark) { app.disconnect() }
        BackHandler(app.link is Link.Connecting) { app.disconnect() }
        BackHandler(pages.isNotEmpty(), back)
        BackHandler(app.scanning) { app.scan(false) }
        BackHandler(dark) { app.dark(false) }
    }
}

@Composable
private fun Permission(ask: () -> Unit) = CompositionLocalProvider(LocalPalette provides OnStage) {
    Column(
        Modifier.fillMaxSize().padding(28.dp),
        Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        Icon(R.drawable.ic_camera, OnStage.accent, 32.dp)
        Txt("Lenny needs your camera", Type.title, align = TextAlign.Center)
        Txt("The picture goes only to the computer you pick.", Type.body, color = OnStage.muted, align = TextAlign.Center)
        Box(Modifier.padding(top = 12.dp).widthIn(max = 220.dp)) { PrimaryButton("Allow camera", null, onClick = ask) }
    }
}

/**
 * A black screen that stays on: with the screen off, Android slows the Wi-Fi
 * down and the picture stutters. Touches do nothing until a double tap.
 */
@Composable
private fun Blackout(on: Boolean, app: App, wake: () -> Unit) {
    val window = LocalActivity.current?.window
    DisposableEffect(on) {
        fun light(v: Float) = window?.let { w -> w.attributes = w.attributes.apply { screenBrightness = v } }
        if (on) light(0.01f)
        onDispose { light(-1f) }
    }
    AnimatedVisibility(on, enter = fadeIn(tween(160)), exit = fadeOut(tween(160))) {
        var note by remember { mutableStateOf(true) }
        var knocks by remember { mutableIntStateOf(0) }
        var spot by remember { mutableStateOf(IntOffset.Zero) }
        LaunchedEffect(knocks) {
            note = true
            delay(3500)
            note = false
            // Never twice on the same pixels.
            delay(400)
            spot = IntOffset(Random.nextInt(-60, 60), Random.nextInt(-240, 240))
        }
        val alpha by animateFloatAsState(if (note) 1f else 0f, Motion.scene(), label = "note")
        Box(
            Modifier
                .fillMaxSize()
                .background(Color.Black)
                .semantics { onClick("Wake") { wake(); true } }
                .pointerInput(Unit) { detectTapGestures(onDoubleTap = { wake() }, onTap = { knocks++ }) },
            Alignment.Center,
        ) {
            Column(
                Modifier.offset { spot }.graphicsLayer { this.alpha = alpha },
                Arrangement.spacedBy(6.dp),
                Alignment.CenterHorizontally,
            ) {
                if (app.cat) Cat({ null }, joy = false, awake = note, mood = Mood.Sleep)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    LiveDot(false)
                    Txt("Still live on ${(app.link as? Link.Live)?.to?.name.orEmpty()}", Type.label, color = Color(0xFFD5DAE2))
                }
                Txt("Double-tap to wake", Type.body, color = Color(0xFF8E95A2))
            }
        }
    }
}

/** A panel from below. Tap outside or go back to close. */
@Composable
private fun Sheet(page: Page?, close: () -> Unit, content: @Composable (Page) -> Unit) {
    val p = LocalPalette.current
    val open = page != null
    // It slides out with the page it had.
    var last by remember { mutableStateOf<Page>(Page.Settings) }
    if (page != null) last = page
    AnimatedVisibility(open, enter = fadeIn(tween(160)), exit = fadeOut(tween(160))) {
        Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable(null, null, onClickLabel = "Close", onClick = close))
    }
    Box(Modifier.fillMaxSize(), Alignment.BottomCenter) {
        AnimatedVisibility(
            open,
            enter = slideInVertically(spring(0.86f, 340f)) { it },
            exit = slideOutVertically(spring(1f, 500f)) { it } + fadeOut(tween(160)),
        ) {
            Box(
                Modifier
                    .widthIn(max = 520.dp)
                    .fillMaxWidth()
                    // The spring goes a little over: the panel is longer than it looks.
                    .graphicsLayer { translationY = 24.dp.toPx() }
                    .background(p.page, RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp))
                    .border(1.dp, p.border, RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp))
                    .clickable(null, null) {}
                    .padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 32.dp + WindowInsets.safeDrawing.asPaddingValues().calculateBottomPadding()),
            ) { content(last) }
        }
    }
}
