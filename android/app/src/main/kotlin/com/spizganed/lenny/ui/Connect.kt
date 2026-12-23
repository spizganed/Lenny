package com.spizganed.lenny.ui

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Intent
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import com.spizganed.lenny.App
import com.spizganed.lenny.Computer
import com.spizganed.lenny.Link
import com.spizganed.lenny.Quality
import com.spizganed.lenny.R
import kotlinx.coroutines.launch

/** The mark of the app icon and the name. */
@Composable
fun Logo() = Row(Modifier.height(48.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
    val p = LocalPalette.current
    Canvas(Modifier.size(22.dp)) { mark(p, size) }
    Txt("Lenny", Type.wordmark)
}

/**
 * The app icon in any shape: [frame] stretches the corners apart, [ring] is
 * the size of the lens, 1 as in the icon.
 */
fun DrawScope.mark(p: Palette, frame: Size, ring: Float = 1f, ringAt: Offset = Offset.Zero, u: Float = frame.width / 940f) {
    val w = 62f * u
    val h = w / 2
    val o = Offset((size.width - frame.width) / 2, (size.height - frame.height) / 2)
    fun corner(right: Boolean, low: Boolean, arm: Float, color: Color) {
        val dx = if (right) -1f else 1f
        val dy = if (low) -1f else 1f
        val x = o.x + if (right) frame.width - h else h
        val y = o.y + if (low) frame.height - h else h
        // In a narrow frame the long corner stops before the next one.
        val across = minOf(arm * u, frame.width - 400f * u)
        drawLine(color, Offset(x - h * dx, y), Offset(x + (across - h) * dx, y), w)
        drawLine(color, Offset(x, y - h * dy), Offset(x, y + (arm * u - h) * dy), w)
    }
    corner(false, false, 274f, p.text)
    corner(true, false, 274f, p.text)
    corner(true, true, 274f, p.text)
    corner(false, true, 470f, p.accent)
    if (ring > 0) drawCircle(p.accent, 262f * u * ring, center + ringAt, style = Stroke(w))
}

@Composable
fun ConnectPanel(app: App, sees: Boolean, askCamera: () -> Unit) {
    val p = LocalPalette.current
    val connecting = app.link as? Link.Connecting
    var typing by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
        Column(
            Modifier
                .fillMaxWidth()
                .background(p.panel, RoundedCornerShape(24.dp))
                .border(1.dp, p.border, RoundedCornerShape(24.dp))
                .padding(6.dp)
                .animateContentSize(spring(0.86f, 380f)),
        ) {
            // One from the QR code or a typed address is in no list.
            val rows = app.computers + listOfNotNull(connecting?.to?.takeIf { to -> app.computers.none { it.same(to) } })
            if (rows.isEmpty()) {
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 68.dp).padding(horizontal = 14.dp),
                    Arrangement.spacedBy(14.dp),
                    Alignment.CenterVertically,
                ) {
                    Spinner(p.accent, 20.dp)
                    Column {
                        Txt("Looking for your computer", Type.label)
                        Txt("Open Lenny on it, same Wi-Fi or a cable", Type.small, color = p.muted)
                    }
                }
            }
            rows.forEach { pc ->
                // Each one rises in when it is found.
                val id = pc.fingerprint ?: pc.name
                var here by remember(id) { mutableStateOf(false) }
                LaunchedEffect(id) { here = true }
                AnimatedVisibility(here, enter = fadeIn(tween(200)) + scaleIn(spring(0.8f, 420f), 0.94f), exit = fadeOut()) {
                    ComputerRow(pc, connecting) { if (connecting?.to?.same(pc) == true) app.disconnect() else app.connect(pc) }
                }
            }
        }
        AnimatedVisibility(
            typing, enter = expandVertically(spring(0.86f, 380f)) + fadeIn(), exit = shrinkVertically(spring(1f, 500f)) + fadeOut(),
        ) {
            Address { typing = false; app.connect(it) }
        }
        AnimatedVisibility(
            app.problem != null, enter = expandVertically(spring(0.86f, 380f)) + fadeIn(), exit = shrinkVertically(spring(1f, 500f)) + fadeOut(),
        ) {
            var last by remember { mutableStateOf("") }
            app.problem?.let { last = it }
            Txt(last, Type.body, Modifier.fillMaxWidth().padding(horizontal = 14.dp), p.danger)
        }
        PrimaryButton(if (app.scanning) "Stop scanning" else "Scan the code on your PC", R.drawable.ic_scan_qr_code) {
            if (sees) app.scan(!app.scanning) else askCamera()
        }
        Box(
            Modifier.fillMaxWidth().tap(depth = 0.97f) { typing = !typing }.height(44.dp),
            Alignment.Center,
        ) { Txt(if (typing) "Never mind" else "Type an address", Type.label, color = p.muted) }
    }
}

@Composable
private fun ComputerRow(pc: Computer, connecting: Link.Connecting?, onClick: () -> Unit) {
    val p = LocalPalette.current
    val busy = connecting?.to?.same(pc) == true
    Row(
        Modifier
            .fillMaxWidth()
            .tap(if (busy) "Cancel" else "Connect", depth = 0.98f, onClick = onClick)
            .graphicsLayer { alpha = if (connecting != null && !busy) 0.45f else 1f }
            .padding(start = 10.dp, end = 10.dp)
            .heightIn(min = 68.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        Box(Modifier.size(44.dp).background(p.control, RoundedCornerShape(14.dp)), Alignment.Center) {
            Icon(if (pc.cable) R.drawable.ic_usb else R.drawable.ic_monitor, p.text)
        }
        Column(Modifier.weight(1f)) {
            Txt(pc.name, Type.label, lines = 1)
            AnimatedContent(busy, transitionSpec = { fadeIn(tween(160)) togetherWith fadeOut(tween(100)) }, label = "state") {
                Txt(
                    if (it) (if (connecting?.asked == true) "Allow this phone on your PC" else "Connecting. Tap to cancel") else if (pc.cable) "USB cable, the lowest delay" else "On this Wi-Fi",
                    Type.small, color = p.muted, lines = 1,
                )
            }
        }
        AnimatedContent(busy, transitionSpec = { fadeIn(tween(160)) togetherWith fadeOut(tween(100)) }, label = "go") {
            Box(Modifier.size(36.dp), Alignment.Center) {
                if (it) Spinner(p.accent, 20.dp) else Icon(R.drawable.ic_arrow_right, p.accent)
            }
        }
    }
}

@Composable
private fun Address(go: (String) -> Unit) {
    val p = LocalPalette.current
    var text by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    fun send() = text.trim().takeIf { it.isNotEmpty() }?.let(go)
    Row(
        Modifier
            .fillMaxWidth()
            .background(p.panel, RoundedCornerShape(18.dp))
            .border(1.dp, p.accent, RoundedCornerShape(18.dp))
            .padding(start = 18.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        BasicTextField(
            text, { text = it }, Modifier.weight(1f).focusRequester(focus),
            textStyle = Type.label.copy(color = p.text),
            singleLine = true,
            cursorBrush = SolidColor(p.accent),
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions(onGo = { send() }),
            decorationBox = { field ->
                if (text.isEmpty()) Txt("The address shown on your PC", Type.label, color = p.muted)
                field()
            },
        )
        RoundButton(R.drawable.ic_arrow_right, "Connect") { send() }
    }
}

@Composable
fun Spinner(color: Color, size: Dp) {
    val turn by rememberInfiniteTransition(label = "spin")
        .animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Restart), label = "spin")
    Canvas(Modifier.size(size)) {
        val w = 2.5.dp.toPx()
        val box = Size(this.size.width - w, this.size.height - w)
        drawArc(color, 0f, 360f, false, Offset(w / 2, w / 2), box, 0.22f, Stroke(w))
        drawArc(color, turn, 90f, false, Offset(w / 2, w / 2), box, 1f, Stroke(w, cap = StrokeCap.Round))
    }
}

@Composable
fun SettingsPanel(app: App, guide: () -> Unit) {
    val p = LocalPalette.current
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
        Txt("Settings", Type.title)
        Txt("Theme", Type.small, Modifier.padding(top = 18.dp), p.muted)
        Box(Modifier.padding(top = 8.dp).background(p.control, CircleShape).padding(4.dp)) {
            Segments(Theme.entries, app.theme, Theme::label, Modifier.fillMaxWidth()) { app.theme = it }
        }
        Txt("Picture", Type.small, Modifier.padding(top = 14.dp), p.muted)
        Box(Modifier.padding(top = 8.dp, bottom = 8.dp).background(p.control, CircleShape).padding(4.dp)) {
            Segments(Quality.entries, app.quality, Quality::label, Modifier.fillMaxWidth()) { app.quality = it }
        }
        Txt(app.quality.about, Type.small, color = p.muted)
        Switch(app.grid, "Grid lines") { app.grid = it }
        Switch(app.lockTurn, "Lock rotation") { app.lockTurn = it }
        Switch(app.mirror, "Mirror the picture for the PC") { app.mirror = it }
        Txt("Turn the picture for the PC", Type.small, Modifier.padding(top = 6.dp), p.muted)
        Box(Modifier.padding(vertical = 8.dp).background(p.control, CircleShape).padding(4.dp)) {
            Segments(listOf(0, 90, 180, 270), app.rotate, { "$it°" }, Modifier.fillMaxWidth()) { app.rotate = it }
        }
        Switch(app.idleDark, "Go dark after a minute while live") { app.idleDark = it }
        val context = LocalContext.current
        val clipboard = LocalClipboard.current
        val scope = rememberCoroutineScope()
        var copied by remember { mutableStateOf(false) }
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
            Action("Show the guide again", guide)
            Action(if (copied) "Copied" else "Copy report") {
                scope.launch {
                    clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("Lenny report", app.report())))
                    copied = true
                }
            }
        }
        Action("Report a problem") {
            try {
                context.startActivity(Intent(Intent.ACTION_VIEW, "https://github.com/spizganed/Lenny/issues/new".toUri()))
            } catch (_: ActivityNotFoundException) { // No browser.
            }
        }
    }
}

@Composable
private fun Action(text: String, onClick: () -> Unit) =
    Box(Modifier.tap(depth = 0.97f, onClick = onClick).height(48.dp), Alignment.CenterStart) { Txt(text, Type.label, color = LocalPalette.current.accent) }
