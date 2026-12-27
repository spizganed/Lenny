package com.spizganed.lenny

import android.util.Size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.IOException
import java.io.OutputStream
import java.nio.ByteBuffer
import kotlin.concurrent.thread

/**
 * Camera to encoder to PC. It picks the mode, watches that it really works,
 * and steps down when it does not. Main thread, except [send].
 */
class Stream(
    private val scope: CoroutineScope,
    private val camera: Camera,
    private val measured: Measured,
    /** Something in the state changed. */
    private val changed: () -> Unit,
    /** A change the user did not ask for. */
    private val notice: (code: String, text: String) -> Unit,
) {
    var mode by mutableStateOf(Mode(1920, 1080, 30))
        private set
    var codec by mutableStateOf(Codec.H264)
        private set
    /** The bitrate now, in kbit/s. */
    var kbps by mutableIntStateOf(0)
        private set
    /** Goes through the high speed session of the camera. */
    var fast by mutableStateOf(false)
        private set

    /** Second by second, the newest last. */
    var traffic by mutableStateOf(emptyList<Traffic>())
        private set
    /** Frames since the link is up. */
    var lost by mutableIntStateOf(0)
        private set

    /** Nothing is sent, and the camera is free, until it is false again. */
    var paused = false
        set(v) {
            if (field == v) return
            field = v
            apply()
        }

    var quality: Quality? = Quality.Balanced
        private set
    /** Picked by hand, in place of [quality]. */
    private var picked: Mode? = null
    /** Android's thermal status that counts now. It goes back only when the phone is cool again. */
    private var heat = 0
    /** Quarters clockwise to upright, and the mirror, for the next frame. */
    @Volatile var rotation = 0
    @Volatile var mirror = false

    private var codecs = listOf(Codec.H264)
    private var cable = false
    private val broken = mutableSetOf<Triple<String, Mode, Codec>>()
    private var good: Mode? = null
    private var on = false
    private var watch: Job? = null
    private var counting: Job? = null
    private val switching = Mutex()
    @Volatile private var encoder: Encoder? = null
    @Volatile private var sender: Sender? = null

    init {
        camera.onRefused = { feed, why ->
            encoder?.takeIf { it.surface === feed.surface }?.let { stepDown(it, why) }
        }
    }

    /** A link is up. [dead] is called when nothing goes out any more. */
    fun attach(video: OutputStream, codecs: List<Codec>, cable: Boolean, dead: () -> Unit) {
        this.codecs = codecs
        this.cable = cable
        val s = Sender(askKey = { encoder?.keyframe() }, write = { video.write(it) })
        sender = s
        thread(name = "video") {
            try {
                s.run()
            } catch (_: IOException) {
                dead()
            }
        }
        encoder?.let { s.rate = rate(it.mode, it.codec) }
        s.restart()
        on = true
        apply()
        watch?.cancel()
        watch = scope.launch { watch(s, dead) }
        lost = 0
        counting?.cancel()
        counting = scope.launch {
            while (true) {
                delay(1000)
                val now = s.count()
                traffic = (traffic + now).takeLast(SECONDS)
                lost += now.lost
            }
        }
    }

    fun detach() {
        watch?.cancel()
        counting?.cancel()
        traffic = emptyList()
        sender?.close()
        sender = null
    }

    /** Lets go of the encoder, and of the camera when no preview needs it. */
    fun stop() {
        on = false
        detach()
        apply()
    }

    fun pick(q: Quality) {
        quality = q
        picked = null
        good = null
        broken.clear()
        apply()
    }

    fun pick(m: Mode) {
        quality = null
        picked = m
        broken.clear()
        apply()
    }

    /** Before the camera changes: the next one may not have this mode. */
    fun leave(to: Side) {
        if (encoder == null || mode in modes(to)) return
        val old = encoder
        encoder = null
        camera.feed(null) { old?.release() }
    }

    fun heat(status: Int) {
        val now = if (status > heat) status else if (status <= COOL) 0 else return
        if (now == heat) return
        heat = now
        Journal.add("thermal $status")
        if (on && now >= SEVERE) notice("too_hot", if (now >= EMERGENCY) "The phone is too hot. The picture comes back when it is cooler." else "The phone is hot. The picture is smaller until it is cooler.")
        apply()
    }

    val encoderName get() = encoder?.name
    val tooHot get() = heat >= EMERGENCY

    fun keyframe() {
        sender?.keyframe()
    }

    /** Best first. */
    fun modes(side: Side): List<Mode> = side.sizes.flatMap { s ->
        listOf(60, 30).filter { it == 30 || full60(side, s) || side.fast(s) != null }.map { Mode(s.width, s.height, it) }
    }.filter { m -> Codec.entries.any { Encoder.claims(it, m) && !measured.bad(key(side, m, it)) } }

    /** 60 fps with every control, listed or measured. */
    private fun full60(side: Side, s: Size) = side.lists60(s) || s.height <= Camera.PREVIEW.height && measured.has60(side.id) == true

    private fun key(side: Side, m: Mode, c: Codec) = "mode ${side.id} ${m.w}x${m.h}@${m.fps} $c"

    private fun usable(side: Side, m: Mode) = codecs
        .filter { Encoder.claims(it, m) && Triple(side.id, m, it) !in broken && !measured.bad(key(side, m, it)) }
        // HEVC needs fewer bits for a large picture, H.264 is quicker.
        .sortedBy { (it == Codec.Hevc) != (m.h > 1080 || quality == Quality.Best) }

    private fun choose(side: Side): Pair<Mode, Codec>? {
        val all = modes(side).filter { usable(side, it).isNotEmpty() }.filter {
            heat < SEVERE || it.fps <= 30 && it.h <= if (heat >= CRITICAL) 720 else 1080
        }
        val full = all.filter { it.fps <= 30 || full60(side, Size(it.w, it.h)) }
        val mode = picked?.takeIf { it in all } ?: when (quality ?: Quality.Balanced) {
            Quality.Fast -> all.filter { it.h <= 1080 }.maxWithOrNull(compareBy({ it.fps }, { it.area }))
            Quality.Balanced -> full.filter { it.h <= 1080 }.maxWithOrNull(compareBy({ it.area }, { it.fps }))
            Quality.Best -> full.maxWithOrNull(compareBy({ it.area }, { it.fps }))
        } ?: all.firstOrNull() ?: return null
        return mode to usable(side, mode).first()
    }

    private fun rate(m: Mode, c: Codec): Rate {
        val quick = m.fps > 30
        val mbits = when {
            m.h > 1440 -> if (c == Codec.H264) (if (quick) 50 else 35) else if (quick) 35 else 22
            m.h > 1080 -> if (c == Codec.H264) (if (quick) 28 else 18) else if (quick) 18 else 12
            m.h > 720 -> if (c == Codec.H264) (if (quick) 16 else 10) else if (quick) 10 else 7
            else -> if (c == Codec.H264) (if (quick) 8 else 5) else if (quick) 6 else 4
        }
        var factor = when (quality) {
            Quality.Fast -> 0.75
            Quality.Best -> if (cable) 1.6 else 1.3
            else -> 1.0
        }
        if (heat >= MODERATE) factor *= 0.7
        val floor = (if (m.h > 1440) 6 else if (m.h > 1080) 4 else if (m.h > 720) 2 else 1) * 1_000_000
        return Rate((mbits * 1_000_000 * factor).toInt().coerceAtLeast(floor), floor)
    }

    /** Brings camera and encoder to what is wanted now. Calls while one is running wait and look again. */
    fun apply() {
        scope.launch {
            switching.withLock {
                while (true) if (switch()) break
            }
            changed()
        }
    }

    private suspend fun switch(): Boolean {
        val old = encoder
        val side = camera.side
        if (!on || paused || tooHot || side == null) {
            if (old == null) return true
            encoder = null
            camera.feed(null) { old?.release() }
            return true
        }
        val (m, c) = choose(side) ?: run {
            notice("no_mode", "This camera gives no video that the computer can read.")
            return true
        }
        val quick = side.fast(Size(m.w, m.h)).takeIf { m.fps > 30 && !full60(side, Size(m.w, m.h)) }
        val rate = rate(m, c)
        if (old == null || !old.alive || old.mode != m || old.codec != c || fast != (quick != null)) {
            suspend fun open(strict: Boolean) = withContext(Dispatchers.IO) { Encoder.open(c, m, rate.target, quick != null, strict, ::send) }
            // Both at once makes the shortest gap. But two large ones can be too much for the chip.
            val new = open(strict = old != null)
            if (new == null && old != null) {
                val gone = CompletableDeferred<Unit>()
                encoder = null
                camera.feed(null) { old.release { gone.complete(Unit) } }
                gone.await()
                return false
            }
            if (new == null) {
                failed(side, m, c)
                return false
            }
            encoder = new
            Journal.add("mode ${m.label} $c ${if (quick != null) "high speed" else "normal"}, ${rate.target / 1000} kbit/s, camera ${side.id}")
            camera.feed(Feed(new.surface, m.fps, quick)) { old?.release() }
        }
        if (sender?.rate?.target != rate.target) {
            sender?.rate = rate
        }
        val now = sender?.rate?.now ?: rate.now
        encoder?.bitrate(now)
        mode = m
        codec = c
        fast = quick != null
        kbps = now / 1000
        return true
    }

    /** On the encoder thread. */
    private fun send(from: Encoder, config: ByteBuffer?, data: ByteBuffer, ptsUs: Long) {
        if (from !== encoder) return
        val now = System.nanoTime() / 1000
        // Some phones stamp the frames with another clock.
        val pts = if (now - ptsUs in 0..1_000_000) ptsUs else now
        val (turns, mirror) = rotation to mirror
        sender?.offer(config != null) { seq ->
            val frame = videoPacket(data, false, config != null, mirror, turns, from.codec, seq, pts)
            // One write for both: one packet on the network, not two.
            if (config == null || !config.hasRemaining()) frame
            else videoPacket(config, true, false, mirror, turns, from.codec, seq, pts) + frame
        }
    }

    fun got(seq: Int, delay: Int) {
        val s = sender ?: return
        s.got(seq, delay)
        val now = s.rate.now / 1000
        if (now != kbps) {
            kbps = now
            encoder?.bitrate(now * 1000)
            changed()
        }
    }

    private fun failed(side: Side, m: Mode, c: Codec) {
        broken += Triple(side.id, m, c)
        // Heat makes good modes fail too.
        if (heat < MODERATE && !camera.scene) measured.failed(key(side, m, c))
    }

    private fun stepDown(e: Encoder, why: String) {
        val side = camera.side ?: return
        Journal.add("${e.mode} ${e.codec} failed: $why")
        failed(side, e.mode, e.codec)
        if (picked == e.mode && good != e.mode) picked = good
        val next = choose(side)
        if (next != null && next.first != e.mode) {
            notice("mode_fallback", "${e.mode.label} does not work here. Now ${next.first.label}.")
        }
        encoder = null
        camera.feed(null) { e.release() }
        apply()
    }

    /** A mode counts only when the frames come. Two bad windows in a row are not bad luck. */
    private suspend fun watch(s: Sender, dead: () -> Unit) {
        var last: Encoder? = null
        var frames = 0
        var ticks = 0
        var bad = 0
        var weakTold = false
        while (true) {
            delay(500)
            if (s.stuck() > Connection.DEAD_MS) return dead()
            if (s.rate.weak && !weakTold) {
                weakTold = true
                notice("weak_link", if (cable) "The computer cannot keep up. Pick Fast." else "The connection is weak. Move closer to the Wi-Fi router, or use a cable.")
            }
            val e = encoder ?: continue
            if (e !== last || camera.health != Health.Live || camera.moving) {
                last = e
                frames = e.frames.get()
                camera.longest.set(0)
                ticks = 0
                bad = 0
                continue
            }
            if (++ticks < 6 && e.alive) continue
            val n = e.frames.get() - frames
            frames += n
            val exposure = camera.longest.getAndSet(0)
            ticks = 0
            if (!e.alive || n == 0) {
                stepDown(e, "no frames")
            } else if (n < e.mode.fps * 3 * 0.85 && !camera.scene) {
                // In the dark some cameras expose longer than a frame lasts. That is slow by design, and no fault of the mode.
                if (exposure > 1_000_000_000L / e.mode.fps) bad = 0
                else if (++bad == 2) stepDown(e, "$n frames in 3 s, exposure ${exposure / 1_000_000} ms")
            } else {
                if (bad == 0 && good != e.mode && !camera.scene) camera.side?.let { measured.worked(key(it, e.mode, e.codec)) }
                bad = 0
                good = e.mode
            }
        }
    }

    companion object {
        /** The length of [traffic]. */
        const val SECONDS = 24
        // PowerManager.THERMAL_STATUS_*
        private const val COOL = 1
        private const val MODERATE = 2
        private const val SEVERE = 3
        private const val CRITICAL = 4
        private const val EMERGENCY = 5
    }
}
