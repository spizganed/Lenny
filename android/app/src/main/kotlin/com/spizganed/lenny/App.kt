package com.spizganed.lenny

import android.Manifest
import android.app.Application
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.BatteryManager
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import android.view.OrientationEventListener
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import com.spizganed.lenny.ui.Theme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.IOException
import java.util.UUID
import kotlin.math.abs

sealed interface Link {
    data object Off : Link
    /** [asked]: the user has to allow the phone on the PC. */
    data class Connecting(val to: Computer, val asked: Boolean = false) : Link
    /** [lost]: it was live, and comes back by itself. */
    data class Live(val to: Computer, val lost: Boolean = false) : Link
}

class Lenny : Application() {
    override fun onCreate() {
        super.onCreate()
        Journal.start(this)
    }

    /** One for the process: the screen comes and goes, the stream stays. */
    val app by lazy { App(this) }
}

/** A camera and its controls, to come back to with one tap. */
@Serializable
data class Look(
    val name: String,
    val camera: String,
    val zoom: Float,
    val ev: Int,
    val iso: Int?,
    val shutter: Long?,
    val focus: Float?,
    val white: Int,
    val kelvin: Int?,
)

/** What the screens draw, and what the PC is told. Main thread only. */
class App(private val context: Context) {
    private val scope = MainScope()
    private val prefs = context.getSharedPreferences("lenny", Context.MODE_PRIVATE)
    private val measured = Measured(context)
    private val networks = Networks(context)
    val updates = Updates(context, scope, prefs) { visible && link == Link.Off }
    val camera = Camera(context, measured)
    val stream = Stream(scope, camera, measured, changed = ::tell, notice = ::notice)

    private var controlsState by mutableStateOf(Controls(lamps = prefs.getInt("lamps", 0)))
    var controls
        get() = controlsState
        private set(v) {
            if (v.lamps != controlsState.lamps) prefs.edit { putInt("lamps", v.lamps) }
            controlsState = v
        }
    private var linkState by mutableStateOf<Link>(Link.Off)
    var link
        get() = linkState
        private set(v) {
            linkState = v
            LiveService.show(context, v)
            look()
        }
    /** Camera to PC, in milliseconds. */
    var latency by mutableIntStateOf(0)
        private set
    var computers by mutableStateOf(emptyList<Computer>())
        private set
    /** Why the last try to connect failed. */
    var problem by mutableStateOf<String?>(null)
        private set
    /** Something changed by itself while live. */
    var note by mutableStateOf<String?>(null)
        private set
    /** The camera looks for the QR code of a PC. */
    var scanning by mutableStateOf(false)
        private set
    var scene by mutableStateOf(false)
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
    private var statsState by mutableStateOf(prefs.getBoolean("stats", false))
    /** The numbers of the stream on the live screen. */
    var stats
        get() = statsState
        set(v) {
            statsState = v
            prefs.edit { putBoolean("stats", v) }
        }
    private var catState by mutableStateOf(prefs.getBoolean("cat", true))
    /** The cat on the screens. */
    var cat
        get() = catState
        set(v) {
            catState = v
            prefs.edit { putBoolean("cat", v) }
            tell()
        }
    private var volumeState by mutableStateOf(prefs.getBoolean("volume", true))
    /** The volume buttons zoom while live. */
    var volumeZoom
        get() = volumeState
        set(v) {
            volumeState = v
            prefs.edit { putBoolean("volume", v) }
        }
    private var autoState by mutableStateOf(prefs.getBoolean("auto", false))
    /** Connect to the last computer when the app opens. */
    var auto
        get() = autoState
        set(v) {
            autoState = v
            prefs.edit { putBoolean("auto", v) }
        }
    private var idleState by mutableStateOf(prefs.getBoolean("idle", true))
    /** Go dark by itself after a minute without a touch while live. */
    var idleDark
        get() = idleState
        set(v) {
            idleState = v
            prefs.edit { putBoolean("idle", v) }
        }
    private var lockState by mutableStateOf(false)
    /** Keep the picture as it is now while the phone moves. Off again at the next start. */
    var lockTurn
        get() = lockState
        set(v) {
            lockState = v
            if (!v) turn = held
            tell()
        }
    private var mirrorState by mutableStateOf(prefs.getBoolean("mirror", false))
    /** For the computer. The preview of the front camera is always a mirror. */
    var mirror
        get() = mirrorState
        set(v) {
            mirrorState = v
            prefs.edit { putBoolean("mirror", v) }
            tell()
        }
    private var rotateState by mutableIntStateOf(prefs.getInt("rotate", 0))
    /** Degrees clockwise on top of the right way up, for mounts that fool the sensor. */
    var rotate
        get() = rotateState
        set(v) {
            rotateState = v.mod(360) / 90 * 90
            prefs.edit { putInt("rotate", rotateState) }
            tell()
        }
    private var qualityState by mutableStateOf(Quality.entries.getOrElse(prefs.getInt("quality", 1)) { Quality.Balanced })
    var quality
        get() = qualityState
        set(v) {
            qualityState = v
            prefs.edit { putInt("quality", v.ordinal) }
            stream.pick(v)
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

    /** A cable to a computer is in. */
    var plugged by mutableStateOf(false)
        private set
    /** The battery is low, and nothing charges it. */
    var tired by mutableStateOf(false)
        private set

    init {
        stream.pick(quality)
        camera.apply(controls)
        context.getSystemService(PowerManager::class.java).addThermalStatusListener {
            phone = phone.copy(thermal = it)
            stream.heat(it)
        }
        context.registerReceiver(object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) {
                val level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, 0) * 100 / i.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1)
                phone = phone.copy(battery = level, charging = i.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0)
                tired = level <= 15 && !phone.charging
            }
        }, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        // Hidden in the SDK, but every phone sends it. A charger is not "connected".
        ContextCompat.registerReceiver(context, object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) {
                plugged = i.getBooleanExtra("connected", false)
            }
        }, IntentFilter("android.hardware.usb.action.USB_STATE"), ContextCompat.RECEIVER_EXPORTED)
    }

    // ---- Camera ----

    private var pausedState by mutableStateOf(false)
    /** Live, but the camera is off. Other apps on the PC see a card. */
    var paused
        get() = pausedState
        set(v) {
            if (v == pausedState || v && link !is Link.Live) return
            pausedState = v
            Journal.add(if (v) "paused" else "goes on")
            if (v) controls = controls.copy(torch = false)
            stream.paused = v
            show()
            tell()
        }

    fun control(change: Controls.() -> Controls) {
        controls = controls.change()
        camera.apply(controls)
        tell()
    }

    private var looksState by mutableStateOf(
        try {
            Json.decodeFromString<List<Look>>(prefs.getString("looks", null) ?: "[]")
        } catch (_: IllegalArgumentException) {
            emptyList()
        },
    )
    var looks
        get() = looksState
        private set(v) {
            looksState = v
            prefs.edit { putString("looks", Json.encodeToString(v)) }
        }
    /** The look that is on now, until a control moves. */
    val worn get() = looks.find { it == look(it.name) }

    private fun look(name: String): Look? {
        val id = camera.side?.id ?: return null
        return controls.run { Look(name, id, zoom, ev, iso, shutter, focus, white, kelvin) }
    }

    /** A name that is there already gets the new look. */
    fun saveLook(name: String) {
        val new = look(name) ?: return
        looks = if (looks.any { it.name == name }) looks.map { if (it.name == name) new else it } else looks + new
    }

    fun dropLook(look: Look) {
        looks -= look
    }

    fun wear(look: Look) {
        val side = camera.sides.find { it.id == look.camera } ?: return
        if (side !== camera.side) use(side)
        control {
            copy(
                zoom = look.zoom.coerceIn(side.zoom), ev = look.ev, iso = look.iso, shutter = look.shutter,
                focus = look.focus, point = null, white = look.white, kelvin = look.kelvin,
            )
        }
    }

    fun flip() {
        camera.other?.let(::use)
    }

    fun use(side: Side) {
        stream.leave(side)
        camera.use(side)
        controls = Controls(zoom = side.factor, lamps = controls.lamps)
        camera.apply(controls)
        stream.apply()
        tell()
    }

    /** The next computer that is found and was the last one gets the picture. Once each time the app opens. */
    private var opened = true
    private var left = 0L

    /** The screen of the app is there. */
    var visible = false
        set(v) {
            field = v
            // A short look at another app is not a new start: the user may have disconnected on purpose.
            val now = SystemClock.elapsedRealtime()
            if (!v) left = now else if (now - left > 60_000) opened = true
            if (!v) scanning = false
            // The camera service of Android was starting again when Lenny looked.
            if (v && camera.sides.isEmpty()) camera.allowed()
            show()
            look()
        }
    /** The black screen: the preview costs heat and nobody sees it. */
    var dark by mutableStateOf(false)
        private set

    fun dark(on: Boolean) {
        dark = on
        show()
    }

    private fun show() {
        camera.visible(visible && !dark && !paused)
        if (visible || link != Link.Off) turns.enable() else turns.disable()
        scan(scanning)
    }

    /** From now on a drawn picture in place of the camera. For tests only. */
    fun scene() {
        scene = true
        camera.scene()
    }

    // ---- Which way is up ----

    /** Quarters clockwise that the phone is turned, by its sensor. Android's own rotation can be locked or belong to another app. */
    private var turn = 0
        set(v) {
            field = v
            tell()
        }
    /** The way it is held now, also while [lockTurn] holds [turn]. */
    private var held = 0
    private var turning: Job? = null
    private val turns = object : OrientationEventListener(context) {
        private var next = 0
        override fun onOrientationChanged(degrees: Int) {
            if (degrees == ORIENTATION_UNKNOWN) return // flat on a table
            val near = (degrees + 45) / 90 % 4
            val off = abs((degrees - near * 90 + 180).mod(360) - 180)
            if (near == next || off > 30) return
            next = near
            turning?.cancel()
            turning = scope.launch {
                delay(400) // on the way to another side
                held = near
                if (!lockTurn) turn = near
            }
        }
    }

    // ---- QR code ----

    private var scanner: Scanner? = null

    fun scan(on: Boolean) {
        scanning = on
        if (on) problem = null
        val running = scanner
        if (on == (running != null)) return
        if (on) {
            val s = Scanner { text ->
                try {
                    Computer.parse(text)?.let(::connect)
                } catch (e: Failed) {
                    scan(false)
                    problem = e.why.text
                }
            }
            scanner = s
            camera.feed(Feed(s.surface))
        } else {
            scanner = null
            camera.feed(null) { running?.close() }
        }
    }

    // ---- Finding computers ----

    private var looking: Job? = null

    /** Searches only while somebody waits for it. */
    private fun look() {
        val need = visible && link is Link.Off || (link as? Link.Live)?.lost == true
        if (need) {
            if (looking == null) looking = scope.launch { search() }
        } else {
            looking?.cancel()
            looking = null
        }
    }

    private suspend fun search() {
        val seen = LinkedHashMap<String, Pair<Computer, Long>>()
        while (true) {
            val found = coroutineScope {
                val cable = async(Dispatchers.IO) { networks.cable() }
                val near = withContext(Dispatchers.IO) { networks.search() }
                near + listOfNotNull(cable.await()?.let { Computer("", listOf(Computer.LOOPBACK), fingerprint = it) })
            }
            val now = System.nanoTime() / 1_000_000
            for ((print, same) in found.groupBy { it.fingerprint!! }) {
                val name = same.firstOrNull { it.name != "" }?.name ?: known().find { it.fingerprint == print }?.name ?: "Computer on the cable"
                // The cable first: it has the lowest delay.
                val hosts = same.flatMap { it.hosts }.distinct().sortedByDescending { if (it == Computer.LOOPBACK) 2 else if (networks.wired(it)) 1 else 0 }
                seen[print] = Computer(name, hosts, same.first().port, print, wired = networks.wired(hosts.first())) to now
            }
            seen.values.removeAll { now - it.second > 7000 }
            computers = seen.values.map { it.first }
            val last = known().lastOrNull()
            val ready = auto && opened && link == Link.Off && !guide && !scanning && (scene || context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED)
            if (ready && last != null) computers.find { it.same(last) }?.let(::connect)
            delay(1500)
        }
    }

    /** Computers that this phone is paired with. */
    private fun known(): List<Computer> = try {
        Json.decodeFromString(prefs.getString("computers", null) ?: "[]")
    } catch (_: IllegalArgumentException) {
        emptyList()
    }

    private fun remember(pc: Computer) =
        prefs.edit { putString("computers", Json.encodeToString(known().filterNot { it.same(pc) } + listOfNotNull(pc.takeIf { it.secret != null }))) }

    // ---- The link ----

    private var job: Job? = null
    private var connection: Connection? = null
    /** The link was closed to come back over USB. */
    private var toCable = false

    /** An address typed by hand, or a pasted link. */
    fun connect(text: String) = try {
        connect(Computer.typed(text))
    } catch (e: Failed) {
        problem = e.why.text
    }

    fun connect(to: Computer) {
        opened = false
        disconnect()
        scan(false)
        problem = null
        note = null
        latency = 0
        toCable = false
        link = Link.Connecting(to)
        job = scope.launch {
            val why = hold(to)
            problem = why.text
            stop()
        }
    }

    fun disconnect() {
        job?.cancel()
        connection?.let {
            it.end()
            // When the goodbye does not get through.
            scope.launch {
                delay(500)
                it.close()
            }
        }
        if (link !is Link.Off) stop()
    }

    private fun stop() {
        job = null
        connection = null
        stream.stop()
        paused = false
        controls = controls.copy(torch = false)
        camera.apply(controls)
        link = Link.Off
        show()
    }

    /** Stays connected until somebody ends it, and says why it ended. */
    private suspend fun hold(first: Computer): Why {
        var pc = first
        var live = false
        var tries = 0
        while (true) {
            val c = Connection(pc, networks::reach)
            connection = c
            val why = try {
                val welcome = withContext(Dispatchers.IO) {
                    c.open(::hello) { scope.launch { if (connection === c) link = Link.Connecting(pc, asked = true) } }
                }
                pc = c.found.copy(wired = networks.wired(c.found.hosts.first()))
                remember(pc)
                live = true
                tries = 0
                talk(c, pc, welcome)
            } catch (e: Failed) {
                e.why
            } catch (e: IOException) {
                Journal.add("link: ${e.javaClass.simpleName}")
                Why.Lost
            } finally {
                c.close()
                if (connection === c) stream.detach()
            }
            // The user disconnected: the error of the closed socket comes instead of the cancellation.
            currentCoroutineContext().ensureActive()
            Journal.add("link ended: $why${if (toCable) ", over to the cable" else ""}")
            if (toCable) {
                toCable = false
                pc = pc.copy(hosts = (listOf(Computer.LOOPBACK) + pc.hosts).distinct(), wired = true)
                continue
            }
            when (why) {
                Why.Denied -> { // The PC forgot this phone: ask again next time.
                    remember(pc.copy(secret = null))
                    return why
                }
                Why.User, Why.Version, Why.Expired, Why.Busy -> return why
                else -> if (!live) return why
            }
            link = Link.Live(pc, lost = true)
            delay(BACKOFF[tries.coerceAtMost(BACKOFF.size - 1)])
            // The camera and the encoder wait for a short gap only.
            if (++tries == 6) stream.stop()
            // It may have another address now.
            computers.find { it.same(pc) }?.let { pc = pc.copy(hosts = (it.hosts + pc.hosts).distinct(), port = it.port) }
        }
    }

    private fun hello(pc: Computer) = Message.Hello(
        PROTOCOL,
        prefs.getString("id", null) ?: UUID.randomUUID().toString().also { prefs.edit { putString("id", it) } },
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL,
        updates.version,
        pc.token,
        known().find { it.same(pc) }?.secret,
        networks.wired(pc.hosts.first()),
    )

    /** Until the link ends, which throws. */
    private suspend fun talk(c: Connection, pc: Computer, welcome: Message.Welcome): Nothing = coroutineScope {
        val video = withContext(Dispatchers.IO) { c.video(welcome.session) }
        ack = 0
        told = null
        toldHealth = null
        c.send(Message.Caps(camera.sides.map { it.info(stream.modes(it)) }))
        link = Link.Live(pc)
        turns.enable()
        val cable = pc.wired
        Journal.add("live over ${if (cable) "USB" else "the network"}, PC ${welcome.app} reads ${welcome.codecs}")
        stream.attach(video, welcome.codecs.mapNotNull { name -> Codec.entries.find { it.name.lowercase() == name } }, cable, c::close)
        tell()
        c.send(phone)
        launch {
            while (true) { // What the camera does on Auto, and if another app took it.
                delay(500)
                tell()
            }
        }
        if (!cable) launch {
            while (true) {
                delay(3000)
                // Charging: a cable may be there.
                if (phone.charging && withContext(Dispatchers.IO) { networks.cable() } == c.found.fingerprint) {
                    toCable = true
                    c.close()
                }
            }
        }
        withContext(Dispatchers.IO) {
            while (true) {
                val m = c.read()
                // Here and not on the main thread: the PC sets its clock by the time this takes.
                if (m is Message.Ping) c.send(Message.Pong(m.t1, System.nanoTime() / 1000))
                else withContext(Dispatchers.Main) { on(m) }
            }
        }
        error("unreachable")
    }

    private fun on(m: Message) {
        when (m) {
            is Message.Got -> {
                stream.got(m.seq, m.delayMs)
                latency = m.delayMs
            }
            is Message.Keyframe -> stream.keyframe()
            is Message.Set -> set(m)
            else -> {}
        }
    }

    private fun set(m: Message.Set) {
        m.camera?.let { id -> camera.sides.find { it.id == id && it !== camera.side }?.let(::use) }
        camera.side?.let { side ->
            var c = if (m.reset) Controls(zoom = controls.zoom) else controls
            m.zoom?.takeIf { it.isFinite() }?.let { c = c.copy(zoom = it.toFloat().coerceIn(side.zoom)) }
            for ((id, v) in m.controls) c = c.with(side, id, v, camera.iso, camera.shutter)
            m.point?.takeIf { side.tapFocus && it.x in 0.0..1.0 && it.y in 0.0..1.0 }?.let {
                c = c.copy(point = Offset(it.x.toFloat(), it.y.toFloat()).toFrame(stream.rotation, mirror), focus = null)
            }
            if (c != controls) control { c }
        }
        m.mirror?.let { mirror = it }
        m.rotate?.let { rotate = it }
        m.lockTurn?.let { lockTurn = it }
        m.paused?.let { paused = it }
        m.quality?.let { quality = it }
        m.mode?.let { stream.pick(it) }
        ack = m.req
        tell()
    }

    // ---- What the PC is told ----

    private var ack = 0
    private var told: Message.State? = null
    private var toldHealth: Health? = null
    private var phone = Message.Phone(0, false, 0)
        set(v) {
            if (v != field && link is Link.Live) connection?.send(v)
            field = v
        }

    private var telling = false

    /** Something may have changed. All changes of one moment go out as one state. */
    private fun tell() {
        val side = camera.side ?: return
        stream.rotation = ((side.orientation / 90 + (if (side.front) -turn else turn)) + rotate / 90).mod(4)
        stream.mirror = mirror
        if (telling) return
        telling = true
        scope.launch {
            telling = false
            send(side)
        }
    }

    private fun send(side: Side) {
        val c = connection?.takeIf { (link as? Link.Live)?.lost == false } ?: return
        val health = if (stream.tooHot) Health.TooHot else camera.health
        if (health != toldHealth) c.send(Message.Status(health))
        toldHealth = health
        val state = Message.State(
            ack = ack,
            camera = side.id,
            quality = stream.quality,
            mode = stream.mode,
            codec = stream.codec,
            kbps = stream.kbps,
            zoom = Math.round(controls.zoom * 1000.0) / 1000.0,
            pan = Point(0.5, 0.5),
            point = controls.point?.upright(stream.rotation, mirror)?.let { Point(it.x.toDouble(), it.y.toDouble()) },
            controls = side.values(controls, camera.iso, camera.shutter, camera.focus),
            off = controls.off(stream.fast),
            mirror = mirror,
            rotate = rotate,
            lockTurn = lockTurn,
            paused = paused,
            cat = cat,
        )
        if (state != told) c.send(state)
        told = state
    }

    private var noting: Job? = null

    private fun notice(code: String, text: String) {
        if (link is Link.Live) connection?.send(Message.Notice(code, text))
        note = text
        Journal.add("notice $code: $text")
        noting?.cancel()
        noting = scope.launch {
            delay(6000)
            note = null
        }
    }

    /** For an issue on GitHub. Without addresses, names of computers and keys. */
    fun report(): String {
        val private = known() + computers + listOfNotNull((link as? Link.Live)?.to, (link as? Link.Connecting)?.to)
        val state = when (val l = link) {
            is Link.Live -> "${if (l.lost) "lost" else "live"} over ${if (l.to.wired) "USB" else "the network"}, $latency ms"
            is Link.Connecting -> "connecting"
            Link.Off -> "off"
        }
        return """
            |Lenny ${updates.version}, Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT}), ${Build.MANUFACTURER} ${Build.MODEL}
            |${Build.DISPLAY}
            |Link: $state
            |Camera: ${camera.side?.id}, ${camera.health}, thermal ${phone.thermal}
            |Stream: ${stream.mode.label} ${stream.codec}, ${stream.kbps} kbit/s, ${if (stream.fast) "high speed" else "normal"}, quality ${stream.quality}, encoder ${stream.encoderName}
            |
            |${camera.report().replace("\n", "\n|")}
            |
        """.trimMargin() + "\n" + Journal.text(private.map { it.name } + private.mapNotNull { it.secret } + private.mapNotNull { it.fingerprint })
    }

    private companion object {
        val BACKOFF = longArrayOf(0, 250, 500, 1000, 2000)
    }
}
