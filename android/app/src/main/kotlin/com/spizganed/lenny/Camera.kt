package com.spizganed.lenny

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraConstrainedHighSpeedCaptureSession
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.CaptureResult
import android.hardware.camera2.TotalCaptureResult
import android.hardware.camera2.params.MeteringRectangle
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.MediaCodec
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.util.Range
import android.util.Size
import android.view.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.core.content.edit
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.hypot
import kotlin.math.roundToInt

/** One side of the phone. Its lenses are stops on one zoom range where the phone has a camera that joins them. */
class Side(
    val id: String,
    val front: Boolean,
    val chars: CameraCharacteristics,
    val stops: List<Float>,
    val zoom: ClosedFloatingPointRange<Float>,
    /** Zoom 1 of this camera, as the user counts it. Not 1 for a lens that Android gives only on its own. */
    val factor: Float = 1f,
) {
    private fun <T> get(key: CameraCharacteristics.Key<T>) = chars.get(key)
    private val manual = CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_MANUAL_SENSOR in
        (get(CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES) ?: intArrayOf())

    val evStep = get(CameraCharacteristics.CONTROL_AE_COMPENSATION_STEP)?.toFloat() ?: 0f
    val ev: Range<Int>? = get(CameraCharacteristics.CONTROL_AE_COMPENSATION_RANGE)?.takeIf { it.upper > it.lower && evStep > 0 }
    val iso: Range<Int>? = get(CameraCharacteristics.SENSOR_INFO_SENSITIVITY_RANGE)?.takeIf { manual }
    val shutter: Range<Long>? = get(CameraCharacteristics.SENSOR_INFO_EXPOSURE_TIME_RANGE)?.takeIf { manual }

    /** Closest focus in diopters. 0: the lens cannot move. */
    val closest = get(CameraCharacteristics.LENS_INFO_MINIMUM_FOCUS_DISTANCE)?.takeIf { manual } ?: 0f
    val tapFocus = (get(CameraCharacteristics.CONTROL_MAX_REGIONS_AF) ?: 0) > 0
    /** One camera that moves between lenses by its zoom. */
    val joined = CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_LOGICAL_MULTI_CAMERA in
        (get(CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES) ?: intArrayOf())
    val torch = get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
    val whites = (get(CameraCharacteristics.CONTROL_AWB_AVAILABLE_MODES) ?: intArrayOf()).toSet()
    val light = White.of(chars)
    val orientation = get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 90
    /** It can be told how fast the lamps flicker. On Auto it finds out by itself, or not. */
    val flicker = get(CameraCharacteristics.CONTROL_AE_AVAILABLE_ANTIBANDING_MODES)?.toList().orEmpty()
        .containsAll(listOf(CameraMetadata.CONTROL_AE_ANTIBANDING_MODE_50HZ, CameraMetadata.CONTROL_AE_ANTIBANDING_MODE_60HZ))
    /** The lens moves against the shake. The other way cuts the edges off, so it is off until asked for. */
    val steadyLens = CameraMetadata.LENS_OPTICAL_STABILIZATION_MODE_ON in
        (get(CameraCharacteristics.LENS_INFO_AVAILABLE_OPTICAL_STABILIZATION) ?: intArrayOf())
    val steadyCrop = !steadyLens && CameraMetadata.CONTROL_VIDEO_STABILIZATION_MODE_ON in
        (get(CameraCharacteristics.CONTROL_AVAILABLE_VIDEO_STABILIZATION_MODES) ?: intArrayOf())

    private val map = get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)!!
    private val rates = get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)?.toList().orEmpty()
    /** The sizes that a video can have. */
    val sizes = map.getOutputSizes(MediaCodec::class.java)?.toSet().orEmpty().let { all ->
        listOf(Size(3840, 2160), Size(2560, 1440), Camera.PREVIEW, Size(1280, 720)).filter { it in all }
    }

    /** The steadiest range that ends at [fps]. */
    fun rate(fps: Int) = rates.filter { it.upper == fps }.maxByOrNull { it.lower } ?: Range(fps, fps)

    fun lists60(size: Size) = Range(60, 60) in rates &&
        map.getOutputMinFrameDuration(MediaCodec::class.java, size).let { it in 1..16_800_000 }

    /** The way to 60 fps where the normal one stops at 30. The camera then allows few controls. */
    fun fast(size: Size): Range<Int>? = try {
        if (size != Camera.PREVIEW) null // both pictures must have the same size
        else map.getHighSpeedVideoFpsRangesFor(size).filter { it.lower == it.upper && it.upper >= 60 }.minByOrNull { it.upper }
    } catch (_: IllegalArgumentException) {
        null
    }
}

/** What the user wants. `null` means Auto. */
data class Controls(
    val zoom: Float = 1f,
    val torch: Boolean = false,
    val ev: Int = 0,
    val iso: Int? = null,
    val shutter: Long? = null,
    val focus: Float? = null,
    /** On the frame as the sensor gives it, 0 to 1. [upright] turns it for a screen. */
    val point: Offset? = null,
    val white: Int = CameraMetadata.CONTROL_AWB_MODE_AUTO,
    /** Colour of the light, in place of [white]. */
    val kelvin: Int? = null,
    /** `null`: only when the lens can do it without cutting the edges off. */
    val steady: Boolean? = null,
    /** 50 or 60 Hz, the power of the place. 0: Auto. It stays when the camera changes. */
    val lamps: Int = 0,
) {
    val auto get() = this == Controls(zoom = zoom, torch = torch, steady = steady, lamps = lamps)
}

/** A point of the sensor's frame in the picture after [turns] quarters clockwise, and then a mirror. */
fun Offset.upright(turns: Int, mirror: Boolean): Offset {
    var p = this
    repeat(turns.mod(4)) { p = Offset(1 - p.y, p.x) }
    return if (mirror) Offset(1 - p.x, p.y) else p
}

fun Offset.toFrame(turns: Int, mirror: Boolean) = (if (mirror) Offset(1 - x, y) else this).upright(-turns, false)

/** What the camera feeds besides the preview: the encoder, or the reader that looks for a QR code. */
class Feed(val surface: Surface, val fps: Int = 30, val fast: Range<Int>? = null)

/**
 * The camera, with up to two outputs in one session: the preview and a [Feed].
 * [update] brings it to what is wanted now; every change goes through it.
 */
class Camera(context: Context, private val measured: Measured) {
    private val manager = context.getSystemService(CameraManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val thread = HandlerThread("camera").apply { start() }
    private val work = Handler(thread.looper)

    /** Best first. A side can have more than one way in: a hidden camera may refuse to open. */
    private var routes: List<Side> = find()
    private val dead = ConcurrentHashMap.newKeySet<String>()

    var side by mutableStateOf(pick(front = false) ?: pick(front = true))
        private set
    /** The best camera on the other side of the phone. */
    val other get() = side?.let { pick(!it.front) }

    /** Main, front, then the lenses that no zoom reaches. */
    val sides get() = listOfNotNull(pick(false), pick(true)).let { it + extras(it) }

    /** False while the camera starts or changes sides. */
    var showing by mutableStateOf(false)
        private set
    var health by mutableStateOf(Health.Live)
        private set
    /** What the camera uses now. */
    var iso by mutableIntStateOf(100)
        private set
    var shutter by mutableLongStateOf(10_000_000L)
        private set
    var focus by mutableFloatStateOf(0f)
        private set

    /** No picture yet, and that is no fault of the mode. */
    val moving get() = !showing && !scene

    /** The feed does not work in this mode, but the camera itself does. On the main thread. */
    var onRefused: (Feed, String) -> Unit = { _, _ -> }

    // Camera thread only.
    private var device: CameraDevice? = null
    private var opened: Side? = null
    private var session: CameraCaptureSession? = null
    private var configured: List<Any?> = emptyList()
    private var texture: SurfaceTexture? = null
    private var surface: Surface? = null
    private var visible = false
    private var feed: Feed? = null
    private val retired = mutableListOf<() -> Unit>()
    private var controls = Controls()
    /** Callbacks of an older session or device have an older number. */
    private var turn = 0
    private var opening = 0
    /** The [turn] that gave a frame. */
    private var seen = -1
    private var refusals = 0
    private val proven = mutableSetOf<String>()
    private var test: MutableList<Long>? = null
    /** A drawn picture: what it does says nothing about the camera. */
    @Volatile var scene = false
        private set
    private var drawing: Scene? = null

    init {
        // Another app gave the camera back.
        manager.registerAvailabilityCallback(object : CameraManager.AvailabilityCallback() {
            override fun onCameraAvailable(id: String) {
                again()
            }
            override fun onCameraAccessPrioritiesChanged() {
                again()
            }
            private fun again() {
                if (device == null && health == Health.CameraBusy) update()
            }
        }, work)
    }

    private fun pick(front: Boolean) = routes.firstOrNull { it.front == front && it.factor == 1f && it.id !in dead }

    private fun extras(main: List<Side>) = routes.filter { lens ->
        lens.factor != 1f && lens.id !in dead && main.none { it.front == lens.front && it.joined && lens.factor > it.zoom.start * 0.93f }
    }.distinctBy { it.front to it.factor }

    /** The surface of the preview, `null` when it is gone. */
    fun preview(t: SurfaceTexture?) = work.post {
        texture = t
        surface = t?.let(::Surface)
        update()
    }

    /** The preview is on a screen that somebody can see. */
    fun visible(on: Boolean) = work.post {
        visible = on
        // A new look at the app is a new try.
        if (on && device == null) dead.clear()
        update()
    }

    /** [done] runs when the camera has let go of the last feed. */
    fun feed(f: Feed?, done: () -> Unit = {}) = work.post {
        feed = f
        retired += done
        update()
    }

    /** From now on a drawn picture. The camera never opens again in this process. */
    fun scene() = work.post {
        scene = true
        update()
    }

    /** Android hides some values, as the focus range, until the camera is allowed. */
    fun allowed() {
        routes = find()
        side = routes.find { it.id == side?.id } ?: pick(side?.front ?: false) ?: pick(true)
        work.post(::update)
    }

    fun use(to: Side) {
        side = to
        work.post(::update)
    }

    fun apply(c: Controls) = work.post {
        val focusAgain = c.point != null && c.point != controls.point
        controls = c
        // Only the newest of a burst (a pinch, a dial) goes to the camera.
        if (!work.hasMessages(0, this)) {
            work.postAtTime({ if (configured == wanted()) send(focusAgain) else update() }, this, SystemClock.uptimeMillis() + if (focusAgain) 0 else 12)
        }
    }

    private fun wanted() = listOf(surface?.takeIf { visible || it == configured.firstOrNull() }, feed?.surface, feed?.fast, controls.steady == true && side?.steadyCrop == true)

    private fun update() {
        if (scene) {
            if (opened != null) close()
            if (drawing?.surface !== feed?.surface) {
                drawing?.stop()
                drawing = feed?.let { Scene(it.surface, it.fps, side?.orientation ?: 90) }
            }
            return retire()
        }
        if (feed == null && (surface == null || !visible)) {
            close()
            return
        }
        when {
            opened !== side -> open()
            session == null -> {} // on its way; the callback looks again
            // The preview may be gone from a session that still has it: a new session would stop the picture for a moment.
            configured == wanted() || surface == null && configured.drop(1) == wanted().drop(1) -> {
                retire()
                send(false)
            }
            else -> configure()
        }
    }

    private fun retire() {
        retired.forEach { it() }
        retired.clear()
    }

    private fun close() {
        turn++
        opening++
        measured.trying(null)
        work.removeCallbacksAndMessages(this)
        main.post { showing = false }
        test = null
        session = null
        configured = emptyList()
        device?.close()
        device = null
        opened = null
        retire()
    }

    private fun after(ms: Long, block: () -> Unit) = work.postAtTime(block, this, SystemClock.uptimeMillis() + ms)

    @SuppressLint("MissingPermission")
    private fun open() {
        close()
        val side = side ?: return
        val mine = opening
        opened = side
        measured.trying("camera ${side.id}")
        // A camera that opens but gives no frames counts as broken too.
        after(3000) { fail("no frames") }
        try {
            manager.openCamera(side.id, work::post, object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) {
                    if (mine != opening) return camera.close()
                    device = camera
                    configure()
                }
                override fun onDisconnected(camera: CameraDevice) {
                    camera.close()
                    if (mine == opening) busy("another app took it")
                }
                override fun onError(camera: CameraDevice, error: Int) {
                    camera.close()
                    if (mine != opening) return
                    if (error in BUSY) busy("error $error") else fail("error $error")
                }
            })
        } catch (e: CameraAccessException) {
            if (e.reason in DENIED) busy(e.toString()) else fail(e.toString())
        } catch (e: SecurityException) { // Not allowed yet.
            Journal.add("camera: $e")
            close()
        } catch (e: RuntimeException) { // Vendors throw their own.
            fail(e.toString())
        }
    }

    /** A session with the outputs wanted now. The device stays open. */
    private fun configure() {
        val camera = device ?: return
        val f = feed
        val want = wanted()
        turn++
        val mine = turn
        work.removeCallbacksAndMessages(this)
        test = null
        after(3000) { fail("no frames") }
        try {
            session?.stopRepeating()
            session = null
            configured = want
            // The camera takes its size from here. A TextureView sets its own again, without a word, when the app comes back.
            texture?.setDefaultBufferSize(PREVIEW.width, PREVIEW.height)
            // The preview comes first: with the other order, some Samsung phones fail without a word.
            val outputs = listOfNotNull(want[0] as Surface?, f?.surface).map(::OutputConfiguration)
            val config = SessionConfiguration(
                if (f?.fast != null) SessionConfiguration.SESSION_HIGH_SPEED else SessionConfiguration.SESSION_REGULAR,
                outputs, work::post,
                object : CameraCaptureSession.StateCallback() {
                    override fun onConfigured(s: CameraCaptureSession) {
                        if (mine != turn) return
                        session = s
                        update()
                    }
                    override fun onConfigureFailed(s: CameraCaptureSession) {
                        if (mine == turn) refused("session refused")
                    }
                },
            )
            config.sessionParameters = request(camera).build()
            camera.createCaptureSession(config)
        } catch (e: Exception) {
            refused(e.toString())
        }
    }

    /** The preview surface may have gone at this moment, and its message is on the way. So look again before blaming the camera. */
    private fun refused(why: String) {
        if (refusals++ > 0) {
            refusals = 0
            return fail(why)
        }
        close()
        after(300, ::update)
    }

    private fun busy(why: String) {
        Journal.add("camera busy: $why")
        close()
        main.post { health = Health.CameraBusy }
        // The callback for a free camera does not come for every id. A try cannot take the camera from an app in front.
        after(5000) { if (health == Health.CameraBusy) update() }
    }

    private fun fail(why: String) {
        val side = opened ?: return
        Journal.add("camera ${side.id}: $why")
        if (seen == turn) { // It worked until now.
            if (test != null) measured.set60(side.id, false)
            close()
            after(1000, ::update)
            return
        }
        val f = feed
        if (f != null && side.id in proven) {
            // The camera is fine, this feed is not.
            feed = null
            close()
            update()
            main.post { onRefused(f, why) }
            return
        }
        close()
        dead += side.id
        measured.failed("camera ${side.id}")
        main.post {
            val next = pick(side.front)
            if (next != null) use(next) else health = Health.CameraFailed
        }
    }

    private fun request(camera: CameraDevice): CaptureRequest.Builder {
        val side = opened!!
        val c = controls
        val fps = feed?.fps ?: 30
        val b = camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD)
        b.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, if (test != null) Range(60, 60) else feed?.fast ?: side.rate(fps))
        val zoom = c.zoom.coerceIn(side.zoom) / side.factor
        if (Build.VERSION.SDK_INT >= 30) {
            b.set(CaptureRequest.CONTROL_ZOOM_RATIO, zoom)
        } else {
            val r = side.chars.get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE)!!
            val (w, h) = (r.width() / zoom).toInt() to (r.height() / zoom).toInt()
            val (x, y) = (r.width() - w) / 2 to (r.height() - h) / 2
            b.set(CaptureRequest.SCALER_CROP_REGION, android.graphics.Rect(x, y, x + w, y + h))
        }
        if (Build.VERSION.SDK_INT >= 34) {
            val zoomEarly = CameraMetadata.CONTROL_SETTINGS_OVERRIDE_ZOOM
            if (side.chars.get(CameraCharacteristics.CONTROL_AVAILABLE_SETTINGS_OVERRIDES)?.contains(zoomEarly) == true) {
                b.set(CaptureRequest.CONTROL_SETTINGS_OVERRIDE, zoomEarly)
            }
        }
        if (c.torch && side.torch) b.set(CaptureRequest.FLASH_MODE, CameraMetadata.FLASH_MODE_TORCH)
        if (side.steadyLens) {
            b.set(CaptureRequest.LENS_OPTICAL_STABILIZATION_MODE, if (c.steady != false) CameraMetadata.LENS_OPTICAL_STABILIZATION_MODE_ON else CameraMetadata.LENS_OPTICAL_STABILIZATION_MODE_OFF)
        } else if (side.steadyCrop) {
            b.set(CaptureRequest.CONTROL_VIDEO_STABILIZATION_MODE, if (c.steady == true) CameraMetadata.CONTROL_VIDEO_STABILIZATION_MODE_ON else CameraMetadata.CONTROL_VIDEO_STABILIZATION_MODE_OFF)
        }
        b.set(CaptureRequest.CONTROL_AE_EXPOSURE_COMPENSATION, c.ev)
        if (side.flicker && c.lamps != 0) {
            b.set(CaptureRequest.CONTROL_AE_ANTIBANDING_MODE, if (c.lamps == 50) CameraMetadata.CONTROL_AE_ANTIBANDING_MODE_50HZ else CameraMetadata.CONTROL_AE_ANTIBANDING_MODE_60HZ)
        }
        val point = c.point
        if (feed?.fast == null) { // The high speed session forces these to Auto.
            if (c.iso != null && c.shutter != null) {
                val frame = 1_000_000_000L / fps
                b.set(CaptureRequest.CONTROL_AE_MODE, CameraMetadata.CONTROL_AE_MODE_OFF)
                b.set(CaptureRequest.SENSOR_SENSITIVITY, c.iso)
                b.set(CaptureRequest.SENSOR_EXPOSURE_TIME, minOf(c.shutter, frame))
                b.set(CaptureRequest.SENSOR_FRAME_DURATION, frame)
            }
            if (c.kelvin != null && side.light != null) side.light.set(b, c.kelvin) else b.set(CaptureRequest.CONTROL_AWB_MODE, c.white)
            if (c.focus != null) {
                b.set(CaptureRequest.CONTROL_AF_MODE, CameraMetadata.CONTROL_AF_MODE_OFF)
                b.set(CaptureRequest.LENS_FOCUS_DISTANCE, c.focus)
                // Honor phones move the lens only when a request has a focus area.
                if (side.tapFocus) b.set(CaptureRequest.CONTROL_AF_REGIONS, arrayOf(region(side, Offset(0.5f, 0.5f), zoom)))
            }
        }
        if (c.focus == null && point != null && side.tapFocus) {
            b.set(CaptureRequest.CONTROL_AF_MODE, CameraMetadata.CONTROL_AF_MODE_AUTO)
            b.set(CaptureRequest.CONTROL_AF_REGIONS, arrayOf(region(side, point, zoom)))
        }
        return b
    }

    private fun send(focusNow: Boolean) {
        val camera = device ?: return
        val session = session ?: return
        try {
            val b = request(camera)
            surface?.takeIf { visible && it == configured[0] }?.let(b::addTarget)
            feed?.surface?.takeIf { it == configured[1] }?.let(b::addTarget)
            val fast = session as? CameraConstrainedHighSpeedCaptureSession
            if (fast != null) fast.setRepeatingBurst(fast.createHighSpeedRequestList(b.build()), results, work)
            else session.setRepeatingRequest(b.build(), results, work)
            if (focusNow && opened!!.tapFocus && controls.focus == null) {
                b.set(CaptureRequest.CONTROL_AF_TRIGGER, CameraMetadata.CONTROL_AF_TRIGGER_START)
                if (fast != null) fast.captureBurst(fast.createHighSpeedRequestList(b.build()), null, work)
                else session.capture(b.build(), null, work)
            }
        } catch (e: Exception) { // The camera went away between two calls. The state callback handles it.
            Journal.add("request: $e")
        }
    }

    /** A point of the frame on the sensor. From API 30 the array is the zoomed view itself. */
    private fun region(side: Side, p: Offset, zoom: Float): MeteringRectangle {
        val r = side.chars.get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE)!!
        val shrink = if (Build.VERSION.SDK_INT >= 30) 1f else 1 / zoom
        // The 16:9 picture is cut from the middle of the taller sensor.
        val tall = r.width() * PREVIEW.height.toFloat() / PREVIEW.width
        val cx = r.width() / 2 + (p.x - 0.5f) * r.width() * shrink
        val cy = r.height() / 2 + (p.y - 0.5f) * tall * shrink
        val s = (r.width() * 0.1f * shrink).roundToInt()
        return MeteringRectangle(
            (cx - s / 2).roundToInt().coerceIn(0, r.width() - s), (cy - s / 2).roundToInt().coerceIn(0, r.height() - s),
            s, s, MeteringRectangle.METERING_WEIGHT_MAX,
        )
    }

    private val results = object : CameraCaptureSession.CaptureCallback() {
        private var n = 0
        override fun onCaptureCompleted(s: CameraCaptureSession, request: CaptureRequest, r: TotalCaptureResult) {
            if (s !== session) return
            if (seen != turn) { // The first frame of this session.
                seen = turn
                refusals = 0
                work.removeCallbacksAndMessages(this@Camera)
                val id = opened!!.id
                proven += id
                measured.worked("camera $id")
                main.post {
                    showing = true
                    health = Health.Live
                    Journal.add("camera $id gives frames")
                }
                after(2000, ::startTest)
            }
            test?.let { times ->
                r.get(CaptureResult.SENSOR_TIMESTAMP)?.let(times::add)
                if (times.size == 45) endTest(times.drop(15))
            }
            if (n++ % 10 != 0) return
            val isoNow = r.get(CaptureResult.SENSOR_SENSITIVITY)
            val shutterNow = r.get(CaptureResult.SENSOR_EXPOSURE_TIME)
            val focusNow = r.get(CaptureResult.LENS_FOCUS_DISTANCE)
            main.post {
                isoNow?.let { iso = it }
                shutterNow?.let { shutter = it }
                focusNow?.let { focus = it }
            }
        }
    }

    // Some phones do 60 fps and do not say so. One second with the preview
    // tells, once for each camera. Never while live.

    private fun startTest() {
        val side = opened ?: return
        if (feed != null || !visible || side.lists60(PREVIEW) || measured.has60(side.id) != null || controls.iso != null) return
        measured.trying("60 ${side.id}")
        test = mutableListOf()
        send(false)
        val mine = turn
        after(4000) {
            if (mine == turn && test != null) {
                measured.set60(side.id, false)
                open() // it did not answer: start again
            }
        }
    }

    private fun endTest(times: List<Long>) {
        val step = times.zipWithNext { a, b -> b - a }.sorted()[times.size / 2]
        measured.set60(opened!!.id, step in 15_000_000..17_500_000)
        measured.trying(null)
        test = null
        work.removeCallbacksAndMessages(this)
        send(false)
    }

    /** Each camera in one line, for a bug report. */
    fun report() = routes.joinToString("\n") { s ->
        val c = s.chars
        val marks = listOfNotNull(
            "joined".takeIf { s.joined }, "manual".takeIf { s.iso != null }, "kelvin".takeIf { s.light != null },
            "focus".takeIf { s.closest > 0 }, "torch".takeIf { s.torch }, "steady lens".takeIf { s.steadyLens }, "steady crop".takeIf { s.steadyCrop },
            "BROKEN".takeIf { s.id in dead },
        )
        "camera ${s.id} ${if (s.front) "front" else "back"}, ${millimetres(c).roundToInt()} mm, level ${c.get(CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL)}, " +
            "zoom ${s.zoom.start} to ${s.zoom.endInclusive}, sizes ${s.sizes}, 60 fps: listed ${s.lists60(PREVIEW)}, measured ${measured.has60(s.id)}, " +
            "fast ${s.fast(PREVIEW)}, $marks"
    }

    private fun find(): List<Side> {
        measured.checkCrash()
        val listed = manager.cameraIdList.toList()
        // Phones leave good cameras out of the list. Asking by number finds them.
        val all = (listed + (0..9).map(Int::toString)).distinct().mapNotNull { id ->
            try {
                id to manager.getCameraCharacteristics(id)
            } catch (_: Exception) {
                null
            }
        }.toMap().filterValues { usable(it) }
        val main = listOf(CameraMetadata.LENS_FACING_BACK, CameraMetadata.LENS_FACING_FRONT)
            .associateWith { f -> listed.firstNotNullOfOrNull { id -> all[id]?.takeIf { it.get(CameraCharacteristics.LENS_FACING) == f } } }
        return all.map { (id, c) ->
            val facing = c.get(CameraCharacteristics.LENS_FACING)
            val parts = if (can(c, CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_LOGICAL_MULTI_CAMERA)) c.physicalCameraIds.mapNotNull { all[it] } else emptyList()
            // A single lens that is wider or longer than the main one of its side.
            val factor = main[facing]?.takeIf { parts.isEmpty() }?.let { nice(millimetres(c) / millimetres(it)) } ?: 1f
            val range = if (Build.VERSION.SDK_INT >= 30) c.get(CameraCharacteristics.CONTROL_ZOOM_RATIO_RANGE) else null
            val low = range?.lower ?: 1f
            val high = range?.upper ?: c.get(CameraCharacteristics.SCALER_AVAILABLE_MAX_DIGITAL_ZOOM) ?: 1f
            val lenses = parts.map { millimetres(it) / millimetres(c) }.filter { it > 1.4f && it <= high }.map(::nice)
            val stops = if (factor != 1f) listOf(1f) else
                listOfNotNull(low.takeIf { it < 0.95f }, 1f) + lenses.ifEmpty { listOfNotNull(2f.takeIf { it <= high }) }
            Side(
                id, facing == CameraMetadata.LENS_FACING_FRONT, c,
                stops.distinct().sorted().map { it * factor }, low * factor..high * factor, factor,
            )
        }.filter { it.id in listed || !measured.bad("camera ${it.id}") }
            .sortedWith(compareByDescending<Side> { it.stops.first() < 1f }.thenByDescending { it.id in listed })
    }

    private fun nice(ratio: Float) = when {
        ratio in 0.93f..1.07f -> 1f
        else -> listOf(2f, 3f, 5f, 10f).find { it / ratio in 0.93f..1.07f } ?: ((ratio * 10).roundToInt() / 10f)
    }

    private fun can(c: CameraCharacteristics, capability: Int) =
        capability in (c.get(CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES) ?: intArrayOf())

    private fun usable(c: CameraCharacteristics) =
        can(c, CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE) &&
            !can(c, CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_MONOCHROME) &&
            !can(c, CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_SYSTEM_CAMERA) &&
            c.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
                ?.getOutputSizes(SurfaceTexture::class.java)?.contains(PREVIEW) == true &&
            c.get(CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE) != null

    /** Focal length on 35 mm film. */
    private fun millimetres(c: CameraCharacteristics): Float {
        val s = c.get(CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE)!!
        return (c.get(CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS)?.firstOrNull() ?: 1f) * 43.27f / hypot(s.width, s.height)
    }

    companion object {
        val PREVIEW = Size(1920, 1080)
        private val BUSY = setOf(
            CameraDevice.StateCallback.ERROR_CAMERA_IN_USE, CameraDevice.StateCallback.ERROR_MAX_CAMERAS_IN_USE,
            CameraDevice.StateCallback.ERROR_CAMERA_DISABLED,
        )
        private val DENIED = setOf(
            CameraAccessException.CAMERA_IN_USE, CameraAccessException.MAX_CAMERAS_IN_USE, CameraAccessException.CAMERA_DISABLED,
        )
    }
}

/** What this phone turned out to do, kept until the next system update. */
class Measured(context: Context) {
    private val prefs = context.getSharedPreferences("measured", Context.MODE_PRIVATE)

    init {
        if (prefs.getString("system", null) != Build.FINGERPRINT) prefs.edit { clear().putString("system", Build.FINGERPRINT) }
    }

    /** Broken for good only after three failures: one can be bad luck. */
    fun bad(what: String) = prefs.getInt(what, 0) >= 3
    fun failed(what: String) = prefs.edit { putInt(what, prefs.getInt(what, 0) + 1) }
    fun worked(what: String) {
        trying(null)
        if (what in prefs) prefs.edit { remove(what) }
    }

    /** `null`: not measured yet. */
    fun has60(id: String) = if ("60 $id" in prefs) prefs.getBoolean("60 $id", false) else null
    fun set60(id: String, yes: Boolean) = prefs.edit { putBoolean("60 $id", yes) }

    /** Written before a try that can kill the app, so that it does not die at each start. */
    fun trying(what: String?) {
        if (what != null) prefs.edit(commit = true) { putString("trying", what) } else if ("trying" in prefs) prefs.edit { remove("trying") }
    }

    fun checkCrash() {
        val what = prefs.getString("trying", null) ?: return
        if (what.startsWith("60 ")) set60(what.drop(3), false) else failed(what)
        trying(null)
    }
}
