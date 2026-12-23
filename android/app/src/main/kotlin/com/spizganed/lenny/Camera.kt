package com.spizganed.lenny

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.CaptureResult
import android.hardware.camera2.TotalCaptureResult
import android.hardware.camera2.params.MeteringRectangle
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.util.Range
import android.util.Size
import android.view.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import kotlin.math.hypot
import kotlin.math.roundToInt

/** One side of the phone. Its lenses are stops on one zoom range where the phone has a camera that joins them. */
class Side(
    val id: String,
    val front: Boolean,
    val chars: CameraCharacteristics,
    val stops: List<Float>,
    val zoom: ClosedFloatingPointRange<Float>,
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
    val torch = get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
    val whites = (get(CameraCharacteristics.CONTROL_AWB_AVAILABLE_MODES) ?: intArrayOf()).toSet()
}

/** What the user wants. `null` means Auto. */
data class Controls(
    val zoom: Float = 1f,
    val torch: Boolean = false,
    val ev: Int = 0,
    val iso: Int? = null,
    val shutter: Long? = null,
    val focus: Float? = null,
    /** In the picture as shown, 0 to 1. */
    val point: Offset? = null,
    val white: Int = CameraMetadata.CONTROL_AWB_MODE_AUTO,
) {
    val auto get() = this == Controls(zoom = zoom, torch = torch)
}

/** Camera to a preview surface. The encoder will be a second output of the same session. */
class Camera(context: Context) {
    private val manager = context.getSystemService(CameraManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val thread = HandlerThread("camera").apply { start() }
    private val work = Handler(thread.looper)

    /** Best first. A side can have more than one way in: a hidden camera may refuse to open. */
    private var routes: List<Side> = find()
    private val dead = mutableSetOf<String>()

    var side by mutableStateOf(pick(front = false) ?: pick(front = true))
        private set
    val hasOther get() = side?.let { pick(!it.front) } != null

    /** False while the camera starts or changes sides. */
    var showing by mutableStateOf(false)
        private set
    /** What the automatic exposure uses now. */
    var autoIso by mutableStateOf(100)
        private set
    var autoShutter by mutableStateOf(10_000_000L)
        private set

    // Camera thread only.
    private var device: CameraDevice? = null
    private var session: CameraCaptureSession? = null
    private var surface: Surface? = null
    private var controls = Controls()
    private var turn = 0

    private fun pick(front: Boolean) = routes.firstOrNull { it.front == front && it.id !in dead }

    fun start(surface: Surface) = work.post {
        this.surface = surface
        open()
    }

    fun stop() = work.post {
        close()
        surface = null
    }

    /** The app left the screen, or is back. */
    fun pause() = work.post { close() }

    fun resume() = work.post { if (device == null) open() }

    fun release() {
        stop()
        thread.quitSafely()
    }

    /** Android hides some values, as the focus range, until the camera is allowed. */
    fun allowed() {
        routes = find()
        side = pick(side?.front ?: false) ?: pick(true)
    }

    fun flip() {
        side = pick(!(side ?: return).front) ?: return
        work.post { open() }
    }

    fun apply(c: Controls) = work.post {
        val focusAgain = c.point != null && c.point != controls.point
        controls = c
        // Only the newest of a burst (a pinch, a dial) goes to the camera.
        if (!work.hasMessages(0, this)) {
            work.postAtTime({ send(focusAgain) }, this, SystemClock.uptimeMillis() + if (focusAgain) 0 else 12)
        }
    }

    private fun close() {
        turn++
        work.removeCallbacksAndMessages(this)
        main.post { showing = false }
        session = null
        device?.close()
        device = null
    }

    @SuppressLint("MissingPermission")
    private fun open() {
        close()
        val side = side ?: return
        val out = surface ?: return
        val mine = turn
        // A camera that opens but gives no frames counts as broken too.
        work.postAtTime({ if (mine == turn) fail(side, "no frames") }, this, SystemClock.uptimeMillis() + 3000)
        try {
            manager.openCamera(side.id, work::post, object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) {
                    if (mine != turn) return camera.close()
                    device = camera
                    try {
                        camera.createCaptureSession(SessionConfiguration(
                            SessionConfiguration.SESSION_REGULAR, listOf(OutputConfiguration(out)), work::post,
                            object : CameraCaptureSession.StateCallback() {
                                override fun onConfigured(s: CameraCaptureSession) {
                                    if (mine != turn) return
                                    session = s
                                    send(false)
                                }
                                override fun onConfigureFailed(s: CameraCaptureSession) {
                                    if (mine == turn) fail(side, "session refused")
                                }
                            },
                        ))
                    } catch (e: Exception) {
                        fail(side, e.toString())
                    }
                }
                // Another app took it. MainActivity opens it again on resume.
                override fun onDisconnected(camera: CameraDevice) {
                    if (mine == turn) close() else camera.close()
                }
                override fun onError(camera: CameraDevice, error: Int) {
                    camera.close()
                    if (mine == turn) fail(side, "error $error")
                }
            })
        } catch (e: Exception) {
            fail(side, e.toString())
        }
    }

    private fun fail(side: Side, why: String) {
        Log.w("lenny", "camera ${side.id}: $why")
        close()
        dead += side.id
        val next = pick(side.front) ?: return
        main.post {
            this.side = next
            work.post { open() }
        }
    }

    private fun send(focusNow: Boolean) {
        val camera = device ?: return
        val session = session ?: return
        val side = side ?: return
        val c = controls
        try {
            val b = camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD)
            b.addTarget(surface ?: return)
            b.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, Range(30, 30))
            val zoom = c.zoom.coerceIn(side.zoom)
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
            if (c.iso != null && c.shutter != null) {
                b.set(CaptureRequest.CONTROL_AE_MODE, CameraMetadata.CONTROL_AE_MODE_OFF)
                b.set(CaptureRequest.SENSOR_SENSITIVITY, c.iso)
                b.set(CaptureRequest.SENSOR_EXPOSURE_TIME, c.shutter)
                b.set(CaptureRequest.SENSOR_FRAME_DURATION, maxOf(c.shutter, 33_333_333L))
            } else {
                b.set(CaptureRequest.CONTROL_AE_EXPOSURE_COMPENSATION, c.ev)
            }
            if (c.torch && side.torch) b.set(CaptureRequest.FLASH_MODE, CameraMetadata.FLASH_MODE_TORCH)
            b.set(CaptureRequest.CONTROL_AWB_MODE, c.white)
            if (c.focus != null) {
                b.set(CaptureRequest.CONTROL_AF_MODE, CameraMetadata.CONTROL_AF_MODE_OFF)
                b.set(CaptureRequest.LENS_FOCUS_DISTANCE, c.focus)
            } else if (c.point != null && side.tapFocus) {
                b.set(CaptureRequest.CONTROL_AF_MODE, CameraMetadata.CONTROL_AF_MODE_AUTO)
                b.set(CaptureRequest.CONTROL_AF_REGIONS, arrayOf(region(side, c.point, zoom)))
            }
            session.setRepeatingRequest(b.build(), results, work)
            if (focusNow && side.tapFocus && c.focus == null) {
                b.set(CaptureRequest.CONTROL_AF_TRIGGER, CameraMetadata.CONTROL_AF_TRIGGER_START)
                session.capture(b.build(), null, work)
            }
        } catch (e: Exception) { // The camera went away between two calls. The state callback handles it.
            Log.w("lenny", "request: $e")
        }
    }

    /** A point of the upright picture on the sensor. From API 30 the array is the zoomed view itself. */
    private fun region(side: Side, p: Offset, zoom: Float): MeteringRectangle {
        val r = side.chars.get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE)!!
        val x = if (side.front) 1 - p.x else p.x // the front picture is a mirror
        val (u, v) = when (side.chars.get(CameraCharacteristics.SENSOR_ORIENTATION)) {
            90 -> p.y to 1 - x
            180 -> 1 - x to 1 - p.y
            270 -> 1 - p.y to x
            else -> x to p.y
        }
        val shrink = if (Build.VERSION.SDK_INT >= 30) 1f else 1 / zoom
        // The 16:9 picture is cut from the middle of the taller sensor.
        val tall = r.width() * PREVIEW.height.toFloat() / PREVIEW.width
        val cx = r.width() / 2 + (u - 0.5f) * r.width() * shrink
        val cy = r.height() / 2 + (v - 0.5f) * tall * shrink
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
            if (!showing) {
                work.removeCallbacksAndMessages(this@Camera)
                main.post { showing = true }
            }
            if (n++ % 10 != 0 || controls.iso != null) return
            val iso = r.get(CaptureResult.SENSOR_SENSITIVITY) ?: return
            val shutter = r.get(CaptureResult.SENSOR_EXPOSURE_TIME) ?: return
            main.post {
                autoIso = iso
                autoShutter = shutter
            }
        }
    }

    private fun find(): List<Side> {
        val listed = manager.cameraIdList.toList()
        // Phones leave good cameras out of the list. Asking by number finds them.
        val all = (listed + (0..9).map(Int::toString)).distinct().mapNotNull { id ->
            try {
                id to manager.getCameraCharacteristics(id)
            } catch (_: Exception) {
                null
            }
        }.toMap().filterValues { usable(it) }
        return all.map { (id, c) ->
            val parts = if (joined(c)) c.physicalCameraIds.mapNotNull { all[it] } else emptyList()
            val range = if (Build.VERSION.SDK_INT >= 30) c.get(CameraCharacteristics.CONTROL_ZOOM_RATIO_RANGE) else null
            val low = range?.lower ?: 1f
            val high = range?.upper ?: c.get(CameraCharacteristics.SCALER_AVAILABLE_MAX_DIGITAL_ZOOM) ?: 1f
            val lenses = parts.map { millimetres(it) / millimetres(c) }.filter { it > 1.4f && it <= high }
                .map { r -> listOf(2f, 3f, 5f, 10f).find { it / r in 0.93f..1.07f } ?: ((r * 10).roundToInt() / 10f) }
            val stops = (listOfNotNull(low.takeIf { it < 0.95f }, 1f) + lenses.ifEmpty { listOfNotNull(2f.takeIf { it <= high }) })
            Side(id, c.get(CameraCharacteristics.LENS_FACING) == CameraMetadata.LENS_FACING_FRONT, c, stops.distinct().sorted(), low..high)
        }.sortedWith(compareByDescending<Side> { it.stops.first() < 1f }.thenByDescending { it.id in listed })
    }

    private fun joined(c: CameraCharacteristics) = CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_LOGICAL_MULTI_CAMERA in
        (c.get(CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES) ?: intArrayOf())

    private fun usable(c: CameraCharacteristics) =
        CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE in
            (c.get(CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES) ?: intArrayOf()) &&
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
    }
}
