package com.spizganed.lenny

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import com.spizganed.lenny.ui.Theme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.random.Random

data class Computer(val name: String, val via: String, val cable: Boolean = false)

/** What matters more. The engine picks the best that phone, link and PC can do. */
enum class Quality(val label: String, val about: String, val picture: String, val mbits: Int, val delay: Int) {
    Fast("Fast", "The lowest delay, also on weak Wi-Fi", "1280 × 720", 5, 15),
    Balanced("Balanced", "Sharp and quick. Right for calls", "1920 × 1080", 10, 22),
    Best("Best", "The finest picture, a little more delay", "3840 × 2160", 35, 38),
}

sealed interface Link {
    data object Off : Link
    data class Connecting(val to: Computer) : Link
    data class Live(val to: Computer) : Link
}

/** What the screens draw. */
class App(context: Context, private val scope: CoroutineScope) {
    private val prefs = context.getSharedPreferences("lenny", Context.MODE_PRIVATE)
    val camera = Camera(context)

    var controls by mutableStateOf(Controls())
        private set
    var link by mutableStateOf<Link>(Link.Off)
        private set
    var latency by mutableIntStateOf(0)
        private set
    var computers by mutableStateOf(emptyList<Computer>())
        private set

    private var themeState by mutableStateOf(Theme.entries.getOrElse(prefs.getInt("theme", 0)) { Theme.Oled })
    var theme
        get() = themeState
        set(v) {
            themeState = v
            prefs.edit { putInt("theme", v.ordinal) }
        }
    private var gridState by mutableStateOf(prefs.getBoolean("grid", false))
    var grid
        get() = gridState
        set(v) {
            gridState = v
            prefs.edit { putBoolean("grid", v) }
        }
    private var idleState by mutableStateOf(prefs.getBoolean("idle", true))
    /** Go dark by itself after a minute without a touch while live. */
    var idleDark
        get() = idleState
        set(v) {
            idleState = v
            prefs.edit { putBoolean("idle", v) }
        }
    /** Keep the picture as it is now while the phone moves. Off again at the next start. */
    var lockTurn by mutableStateOf(false)
    private var qualityState by mutableStateOf(Quality.entries.getOrElse(prefs.getInt("quality", 1)) { Quality.Balanced })
    var quality
        get() = qualityState
        set(v) {
            qualityState = v
            prefs.edit { putInt("quality", v.ordinal) }
            if (latency > 0) latency = v.delay
        }
    private var guideState by mutableStateOf(!prefs.getBoolean("guided", false))
    /** The first start. */
    var guide
        get() = guideState
        set(v) {
            guideState = v
            prefs.edit { putBoolean("guided", !v) }
        }
    private var hintState by mutableStateOf(!prefs.getBoolean("hinted", false))
    var hint
        get() = hintState
        set(v) {
            hintState = v
            prefs.edit { putBoolean("hinted", !v) }
        }

    fun control(change: Controls.() -> Controls) {
        controls = controls.change()
        camera.apply(controls)
    }

    fun flip() {
        camera.flip()
        controls = Controls()
        camera.apply(controls)
    }

    // The connection is a stand-in until the engine exists: two made-up
    // computers, so that the screens and their motion can be tried.
    private var job: Job? = null

    fun search() = scope.launch {
        computers = emptyList()
        delay(1100)
        computers = listOf(Computer("Demo PC", "Wi-Fi"))
        delay(500)
        computers = computers + Computer("Demo laptop", "USB", cable = true)
    }

    fun connect(to: Computer) {
        job?.cancel()
        link = Link.Connecting(to)
        job = scope.launch {
            delay(1300)
            latency = quality.delay
            link = Link.Live(to)
            while (true) {
                delay(1000)
                latency = quality.delay - (if (to.cable) 8 else 0) + Random.nextInt(5)
            }
        }
    }

    fun disconnect() {
        job?.cancel()
        link = Link.Off
    }
}
