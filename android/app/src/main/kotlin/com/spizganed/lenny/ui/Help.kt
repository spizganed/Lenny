package com.spizganed.lenny.ui

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import com.spizganed.lenny.App
import com.spizganed.lenny.GITHUB
import com.spizganed.lenny.R
import com.spizganed.lenny.RELEASES
import com.spizganed.lenny.Release
import com.spizganed.lenny.Update
import kotlinx.coroutines.launch

/** What the sheet shows. */
sealed interface Page {
    data object Settings : Page
    data class News(val release: Release) : Page
    data object Licences : Page
    /** [file] is in `android/licenses`. */
    data class Licence(val name: String, val file: String) : Page
}

private val LICENCES = listOf(
    Page.Licence("Lenny: GPL-3.0", "Lenny.txt"),
    Page.Licence("Inter, font: OFL 1.1", "Inter-OFL.txt"),
    Page.Licence("Space Grotesk, font: OFL 1.1", "SpaceGrotesk-OFL.txt"),
    Page.Licence("Lucide, icons: ISC", "Lucide-ISC.txt"),
    Page.Licence("ZXing, QR codes: Apache 2.0", "Apache-2.0.txt"),
    Page.Licence("Kotlin and AndroidX: Apache 2.0", "Apache-2.0.txt"),
)

private fun Context.browse(url: String) = try {
    startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
} catch (_: ActivityNotFoundException) { // No browser.
}

/** The last part of the settings. */
@Composable
fun HelpPart(app: App, guide: () -> Unit, open: (Page) -> Unit) {
    val p = LocalPalette.current
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    var copied by remember { mutableStateOf(false) }
    fun copy(then: () -> Unit = {}) = scope.launch {
        clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("Lenny report", app.report())))
        copied = true
        then()
    }
    val updates = app.updates
    val state = updates.state

    Head("Updates")
    Switch(updates.daily, "Look for an update each day") { updates.daily = it }
    Line("Look for an update", { updates.look() }) {
        when (state) {
            Update.Unknown -> {}
            Update.Looking -> Spinner(p.accent, 18.dp)
            Update.Newest -> Txt("Up to date", Type.small, color = p.muted)
            Update.Failed -> Txt("Did not work", Type.small, color = p.danger)
            is Update.Found -> Txt("${state.release.version} is here", Type.small, color = p.accent)
        }
    }
    if (state is Update.Found) Line("What's new", { open(Page.News(state.release)) }) { More() }

    Head("Something is wrong?")
    Line("Show the guide again", guide) { More() }
    Line(if (copied) "Copied" else "Copy a report", { copy() })
    Line("Report a problem", { copy { context.browse("$GITHUB/issues/new") } }) { More() }
    Txt("The report goes to the clipboard, without addresses or keys. Paste it into the form.", Type.small, color = p.muted)

    Head("About")
    Line("Code on GitHub", { context.browse(GITHUB) }) { More() }
    Line("All versions and their notes", { context.browse(RELEASES) }) { More() }
    Line("Known problems and ideas", { context.browse("$GITHUB/issues") }) { More() }
    Line("Support Lenny on Ko-fi", { context.browse("https://ko-fi.com/spizganed") }) { More() }
    Line("Licences", { open(Page.Licences) }) { More() }
    Txt("Lenny ${updates.version}", Type.small, Modifier.padding(top = 10.dp), p.muted)
}

@Composable
fun NewsPage(release: Release) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp)) {
    val context = LocalContext.current
    Txt("New in ${release.version}", Type.title)
    Txt(
        release.notes.ifEmpty { "No notes for this version." }, Type.body,
        Modifier.weight(1f, fill = false).fillMaxWidth().verticalScroll(rememberScrollState()),
    )
    PrimaryButton("Get it", null) { context.browse(release.page) }
}

@Composable
fun LicencesPage(open: (Page) -> Unit) = Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
    Txt("Licences", Type.title, Modifier.padding(bottom = 10.dp))
    LICENCES.forEach { Line(it.name, { open(it) }) { More() } }
}

@Composable
fun LicencePage(licence: Page.Licence) {
    val context = LocalContext.current
    // One piece per paragraph: the GPL is long.
    val parts = remember(licence) { context.assets.open(licence.file).use { it.readBytes().decodeToString() }.split("\n\n") }
    LazyColumn(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        item { Txt(licence.name, Type.title, Modifier.padding(bottom = 8.dp)) }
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

@Composable
private fun Head(text: String) = Txt(text, Type.small, Modifier.padding(top = 18.dp), LocalPalette.current.muted)

@Composable
private fun More() = Icon(R.drawable.ic_chevron_right, LocalPalette.current.muted, 18.dp)

@Composable
private fun Line(text: String, onClick: () -> Unit, end: @Composable () -> Unit = {}) = Row(
    Modifier.fillMaxWidth().tap(depth = 0.98f, onClick = onClick).heightIn(min = 48.dp),
    Arrangement.SpaceBetween,
    Alignment.CenterVertically,
) {
    Txt(text, Type.label)
    end()
}
