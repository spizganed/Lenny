package com.spizganed.lenny.ui

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import com.spizganed.lenny.App
import com.spizganed.lenny.GITHUB
import com.spizganed.lenny.LAMPS
import com.spizganed.lenny.Quality
import com.spizganed.lenny.R
import com.spizganed.lenny.Release
import com.spizganed.lenny.Update
import com.spizganed.lenny.Updates
import kotlinx.coroutines.launch

/** What the sheet shows. */
sealed interface Page {
    data object Settings : Page
    data class News(val release: Release) : Page
    data object About : Page
    data object Licences : Page
    /** [file] is in `android/licenses`. */
    data class Licence(val name: String, val by: String, val file: String) : Page
}

private val LICENCES = listOf(
    Page.Licence("Lenny", "GPL 3.0", "Lenny.txt"),
    Page.Licence("Inter, font", "OFL 1.1", "Inter-OFL.txt"),
    Page.Licence("Space Grotesk, font", "OFL 1.1", "SpaceGrotesk-OFL.txt"),
    Page.Licence("Lucide, icons", "ISC", "Lucide-ISC.txt"),
    Page.Licence("ZXing, QR codes", "Apache 2.0", "Apache-2.0.txt"),
    Page.Licence("Kotlin and AndroidX", "Apache 2.0", "Apache-2.0.txt"),
)

private fun Context.browse(url: String) = try {
    startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
} catch (_: ActivityNotFoundException) { // No browser.
}

@Composable
fun SettingsPage(app: App, close: () -> Unit, guide: () -> Unit, open: (Page) -> Unit) = Scrolling("Settings", close) {
    Card("Look") {
        Choice(R.drawable.ic_sun, "Theme", null, Theme.entries, app.theme, Theme::label) { app.theme = it }
        Toggle(R.drawable.ic_grid_3x3, "Grid", "Lines to line up the shot. Only you see them", app.grid) { app.grid = it }
        Toggle(R.drawable.ic_heart, "The cat", "It keeps you company", app.cat) { app.cat = it }
    }
    Card("Connection") {
        Toggle(R.drawable.ic_zap, "Connect by itself", "Goes live on your last PC when you open Lenny", app.auto) { app.auto = it }
    }
    Card("Video on your PC") {
        Choice(R.drawable.ic_sparkles, "Quality", app.quality.about, Quality.entries, app.quality, Quality::label) { app.quality = it }
        if (app.camera.side?.flicker == true) Choice(
            R.drawable.ic_zap, "Lamp flicker", "Dark stripes under lamps? Europe, Africa and most of Asia have 50 Hz, the US 60 Hz",
            listOf(0) + LAMPS, app.controls.lamps, { if (it == 0) "Auto" else "$it Hz" },
        ) { app.control { copy(lamps = it) } }
        Toggle(R.drawable.ic_flip_horizontal_2, "Mirror", "Swap left and right", app.mirror) { app.mirror = it }
        Choice(R.drawable.ic_rotate_cw_square, "Rotate", "If the video is sideways on your PC", listOf(0, 90, 180, 270), app.rotate, { "$it°" }) { app.rotate = it }
        Toggle(R.drawable.ic_rotate_ccw, "Hold rotation", "The video stays as it is when you turn the phone", app.lockTurn) { app.lockTurn = it }
    }
    Card("While live") {
        Toggle(R.drawable.ic_focus, "Volume buttons zoom", "Louder is closer. Hold to glide", app.volumeZoom) { app.volumeZoom = it }
        Toggle(R.drawable.ic_activity, "Stats", "Speed, frames and resolution on the camera view", app.stats) { app.stats = it }
        Toggle(R.drawable.ic_moon, "Dim the screen", "Goes black after a minute. The camera stays on", app.idleDark) { app.idleDark = it }
    }
    if (app.updates.possible) UpdateCard(app.updates, open)
    HelpCard(app, guide, open)
}

@Composable
private fun UpdateCard(updates: Updates, open: (Page) -> Unit) = Card("Updates") {
    val p = LocalPalette.current
    when (val state = updates.state) {
        is Update.Found -> Item(R.drawable.ic_sparkles, "Lenny ${state.release.version} is ready", "See what's new and update", { open(Page.News(state.release)) }) { More() }
        else -> Item(
            R.drawable.ic_refresh_cw, "Check for updates",
            when (state) {
                Update.Looking -> "Checking"
                Update.Newest -> "You have the latest version"
                Update.Failed -> "Could not check. Are you online?"
                else -> "You have ${updates.version}"
            },
            updates::look,
        ) { if (state == Update.Looking) Spinner(p.accent, 18.dp) }
    }
    Toggle(R.drawable.ic_timer, "Check every day", null, updates.daily) { updates.daily = it }
}

@Composable
private fun HelpCard(app: App, guide: () -> Unit, open: (Page) -> Unit) = Card("Help") {
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    var copied by remember { mutableStateOf(false) }
    fun copy(then: () -> Unit = {}) = scope.launch {
        clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("Lenny report", app.report())))
        copied = true
        then()
    }
    Item(R.drawable.ic_laptop, "How to set up Lenny", null, guide) { More() }
    Item(R.drawable.ic_bug, "Report a problem", "Copies a report and opens GitHub. Paste it there", { copy { context.browse("$GITHUB/issues/new") } }) { Out() }
    Item(
        if (copied) R.drawable.ic_check else R.drawable.ic_copy, if (copied) "Report copied" else "Copy the report",
        "Has no addresses, names or keys", { copy() },
    )
    Item(R.drawable.ic_heart, "About Lenny", null, { open(Page.About) }) { More() }
}

@Composable
fun AboutPage(app: App, back: () -> Unit, open: (Page) -> Unit) = Scrolling("About", back) {
    val context = LocalContext.current
    Column(Modifier.padding(start = 4.dp)) {
        Logo()
        Txt("Your phone is the webcam. Free and open source.", Type.body, color = LocalPalette.current.muted)
        Txt("Version ${app.updates.version}", Type.small, Modifier.padding(top = 6.dp), LocalPalette.current.muted)
    }
    Card(null) {
        Item(R.drawable.ic_heart, "Support Lenny", "Buy me a coffee on Ko-fi", { context.browse("https://ko-fi.com/spizganed") }) { Out() }
        Item(R.drawable.ic_github, "Source code", null, { context.browse(GITHUB) }) { Out() }
        Item(R.drawable.ic_bug, "Known problems and ideas", null, { context.browse("$GITHUB/issues") }) { Out() }
        Item(R.drawable.ic_scale, "Licences", null, { open(Page.Licences) }) { More() }
    }
}

@Composable
fun NewsPage(updates: Updates, release: Release, cat: Boolean, back: () -> Unit) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp)) {
    val p = LocalPalette.current
    PageHead("New in ${release.version}", back)
    Txt(
        release.notes.ifEmpty { "No notes for this version." }, Type.body,
        Modifier.weight(1f, fill = false).fillMaxWidth().verticalScroll(rememberScrollState()),
    )
    updates.problem?.let { Txt(it, Type.body, color = p.danger) }
    val label = when (val done = updates.progress) {
        null -> "Update"
        100 -> "Installing"
        else -> "Downloading $done %"
    }
    updates.progress?.let { done -> if (cat) Pusher(done) }
    PrimaryButton(label, null) { updates.install(release) }
    Txt("Lenny closes to update. Open it again when it is done.", Type.small, color = p.muted)
}

/** The cat pushes the new version along the line. */
@Composable
private fun Pusher(done: Int) = BoxWithConstraints(Modifier.fillMaxWidth()) {
    val p = LocalPalette.current
    val way by animateFloatAsState(done / 100f, tween(700, easing = LinearEasing), label = "way")
    val cat = 120.dp
    // Its box is on the left. In a mirror it goes to the right.
    Cat({ null }, joy = false, Modifier.offset((maxWidth - cat) * way).graphicsLayer { scaleX = -1f }, mood = Mood.Push)
    Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(2.dp).background(p.border))
    Box(Modifier.align(Alignment.BottomStart).width(cat + (maxWidth - cat) * way).height(2.dp).background(p.accent))
}

@Composable
fun LicencesPage(back: () -> Unit, open: (Page) -> Unit) = Scrolling("Licences", back) {
    Card(null) { LICENCES.forEach { Item(null, it.name, it.by, { open(it) }) { More() } } }
}

@Composable
fun LicencePage(licence: Page.Licence, back: () -> Unit) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp)) {
    val context = LocalContext.current
    PageHead(licence.name, back)
    // One piece per paragraph: the GPL is long.
    val parts = remember(licence) { context.assets.open(licence.file).use { it.readBytes().decodeToString() }.split("\n\n") }
    LazyColumn(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        items(parts) { Txt(it, Type.small, color = LocalPalette.current.muted) }
    }
}

/** One quiet row on the first screen: there is a newer Lenny. */
@Composable
fun NewsRow(release: Release, open: () -> Unit, later: () -> Unit) {
    val p = LocalPalette.current
    Row(
        Modifier
            .fillMaxWidth()
            .background(p.panel, RoundedCornerShape(24.dp))
            .border(1.dp, p.border, RoundedCornerShape(24.dp))
            .padding(start = 20.dp, end = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).tap(depth = 0.98f, onClick = open).heightIn(min = 68.dp), Arrangement.Center) {
            Txt("Lenny ${release.version} is here", Type.label)
            Txt("See what's new", Type.small, color = p.muted)
        }
        RoundButton(R.drawable.ic_x, "Later", onClick = later)
    }
}

// ---- Parts of the pages ----

/** The title stays while the rest scrolls. */
@Composable
private fun Scrolling(title: String, back: () -> Unit, content: @Composable ColumnScope.() -> Unit) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp)) {
    PageHead(title, back)
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), Arrangement.spacedBy(20.dp), content = content)
}

@Composable
private fun PageHead(title: String, back: () -> Unit) = Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
    Txt(title, Type.title, Modifier.weight(1f).padding(start = 4.dp), lines = 1)
    RoundButton(R.drawable.ic_x, "Close", size = 44.dp, onClick = back)
}

@Composable
private fun Card(title: String?, content: @Composable ColumnScope.() -> Unit) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
    val p = LocalPalette.current
    if (title != null) Txt(title, Type.small, Modifier.padding(start = 4.dp), p.muted)
    Column(
        Modifier.fillMaxWidth().background(p.panel, RoundedCornerShape(24.dp)).border(1.dp, p.border, RoundedCornerShape(24.dp)).padding(vertical = 6.dp),
        content = content,
    )
}

/** Icon, name, what it does, and [end] at the right. */
@Composable
private fun Item(
    @DrawableRes icon: Int?,
    name: String,
    about: String?,
    onClick: (() -> Unit)?,
    modifier: Modifier = Modifier,
    role: Role = Role.Button,
    end: @Composable () -> Unit = {},
) = Row(
    modifier
        .fillMaxWidth()
        .then(if (onClick != null) Modifier.tap(role = role, depth = 0.98f, onClick = onClick) else Modifier)
        .heightIn(min = 56.dp)
        .padding(horizontal = 16.dp, vertical = 8.dp),
    Arrangement.spacedBy(14.dp),
    Alignment.CenterVertically,
) {
    val p = LocalPalette.current
    if (icon != null) Icon(icon, p.muted)
    Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
        Txt(name, Type.label)
        if (about != null) Txt(about, Type.small, color = p.muted)
    }
    end()
}

@Composable
private fun More() = Icon(R.drawable.ic_chevron_right, LocalPalette.current.muted, 18.dp)

/** It opens the browser. */
@Composable
private fun Out() = Icon(R.drawable.ic_external_link, LocalPalette.current.muted, 16.dp)

@Composable
private fun Toggle(@DrawableRes icon: Int, name: String, about: String?, on: Boolean, onChange: (Boolean) -> Unit) {
    val p = LocalPalette.current
    val at by animateFloatAsState(if (on) 1f else 0f, Motion.touch(), label = "knob")
    val track by animateColorAsState(if (on) Cobalt else p.border, Motion.fade(), label = "track")
    Item(icon, name, about, { onChange(!on) }, Modifier.semantics { stateDescription = if (on) "On" else "Off" }, Role.Switch) {
        Box(
            Modifier.size(50.dp, 30.dp).background(track, CircleShape).drawBehind {
                val r = size.height / 2 - 4.dp.toPx()
                drawCircle(Color.White, r, Offset(size.height / 2 + (size.width - size.height) * at, size.height / 2))
            },
        )
    }
}

@Composable
private fun <T> Choice(@DrawableRes icon: Int, name: String, about: String?, items: List<T>, selected: T, label: (T) -> String, onSelect: (T) -> Unit) = Column {
    Item(icon, name, about, null)
    Box(Modifier.padding(start = 12.dp, end = 12.dp, bottom = 10.dp).background(LocalPalette.current.control, CircleShape).padding(4.dp)) {
        Segments(items, selected, label, Modifier.fillMaxWidth(), onSelect = onSelect)
    }
}
