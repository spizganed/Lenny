package com.spizganed.lenny

import android.hardware.camera2.CameraMetadata
import kotlin.math.abs
import kotlin.math.roundToInt

// The camera as the PC sees it: a list of controls with numbers.

/** Presets for the colour of the light, with about the kelvin they stand for. */
val WHITES = listOf(
    Triple(CameraMetadata.CONTROL_AWB_MODE_INCANDESCENT, "Bulb", 2850),
    Triple(CameraMetadata.CONTROL_AWB_MODE_FLUORESCENT, "Tube", 4000),
    Triple(CameraMetadata.CONTROL_AWB_MODE_DAYLIGHT, "Daylight", 5500),
    Triple(CameraMetadata.CONTROL_AWB_MODE_CLOUDY_DAYLIGHT, "Cloudy", 6500),
    Triple(CameraMetadata.CONTROL_AWB_MODE_SHADE, "Shade", 7500),
)

private val Side.presets get() = WHITES.filter { it.first in whites }

val LAMPS = listOf(50, 60)

/** The longest exposure that still gives 30 pictures a second. */
private const val LONGEST = 33_333_333L

fun Side.info(modes: List<Mode>): CameraInfo {
    fun range(id: String, label: String, min: Number, max: Number, step: Double, log: Boolean = false) =
        Control(id, label, true, "range", min.toDouble(), max.toDouble(), step, log)
    val lens = if (factor == 1f) "" else " %.1f×".format(java.util.Locale.ROOT, factor)
    return CameraInfo(
        id = id,
        label = (if (front) "Front" else "Back") + lens,
        facing = if (front) Facing.Front else Facing.Back,
        stops = stops.map { it.tidy() },
        zoom = Span(zoom.start.tidy(), zoom.endInclusive.tidy()),
        pan = false,
        tapFocus = tapFocus,
        modes = modes,
        controls = buildList {
            ev?.let { add(range("ev", "Brightness", (it.lower * evStep).tidy(), (it.upper * evStep).tidy(), evStep.toDouble())) }
            iso?.let { add(range("iso", "ISO", it.lower, it.upper, 1.0, true)) }
            shutter?.let { add(range("shutter", "Shutter", (it.lower + 999) / 1000, minOf(it.upper, LONGEST) / 1000, 1.0, true)) }
            if (closest > 0) add(range("focus", "Focus", 0, closest.tidy(), 0.05))
            if (presets.isNotEmpty()) add(Control("white", "Colour", true, "choice", options = presets.map { it.second }))
            if (light != null) add(range("kelvin", "Colour temperature", White.RANGE.first, White.RANGE.last, 50.0, true))
            if (flicker) add(Control("lamps", "Lamp flicker", true, "choice", options = LAMPS.map { "$it Hz" }))
            if (torch) add(Control("torch", "Light", false, "toggle"))
            if (steadyLens || steadyCrop) add(Control("stabilize", "Steady picture", false, "toggle"))
        },
    )
}

/** A float in the shortest form: 0.6, not 0.6000000238418579. */
private fun Float.tidy() = (this * 1000.0).roundToInt() / 1000.0

/** [now]: what the camera uses on Auto. */
fun Side.values(c: Controls, nowIso: Int, nowShutter: Long, nowFocus: Float): Map<String, Value> = buildMap {
    if (ev != null) put("ev", Value(c.ev == 0, (c.ev * evStep).tidy()))
    if (iso != null) put("iso", Value(c.iso == null, (c.iso ?: nowIso).toDouble()))
    if (shutter != null) put("shutter", Value(c.shutter == null, ((c.shutter ?: nowShutter) / 1000).toDouble()))
    if (closest > 0) put("focus", Value(c.focus == null && c.point == null, (c.focus ?: nowFocus).tidy()))
    // The presets and kelvin are two ways to say the same.
    val auto = c.kelvin == null && c.white == CameraMetadata.CONTROL_AWB_MODE_AUTO
    val warmth = c.kelvin ?: WHITES.find { it.first == c.white }?.third ?: 5500
    if (presets.isNotEmpty()) put("white", Value(auto, presets.indexOf(presets.minBy { abs(it.third - warmth) }).toDouble()))
    if (light != null) put("kelvin", Value(auto, warmth.toDouble()))
    if (flicker) put("lamps", Value(c.lamps == 0, LAMPS.indexOf(c.lamps).coerceAtLeast(0).toDouble()))
    if (torch) put("torch", Value(false, if (c.torch) 1.0 else 0.0))
    if (steadyLens || steadyCrop) put("stabilize", Value(false, if (c.steady ?: steadyLens) 1.0 else 0.0))
}

/** One control set by the PC. Anything this camera does not have changes nothing. */
fun Controls.with(side: Side, id: String, v: Value, nowIso: Int, nowShutter: Long): Controls {
    if (!v.value.isFinite()) return this
    return when (id) {
        "ev" -> side.ev?.let {
            if (v.auto) copy(ev = 0) else copy(ev = (v.value / side.evStep).roundToInt().coerceIn(it.lower, it.upper), iso = null, shutter = null)
        }
        // They go manual together, from what Auto uses now: the picture does not jump.
        "iso" -> side.iso?.let {
            if (v.auto) copy(iso = null, shutter = null) else copy(iso = v.value.roundToInt().coerceIn(it.lower, it.upper), shutter = shutter ?: nowShutter, ev = 0)
        }
        "shutter" -> side.shutter?.let {
            if (v.auto) copy(iso = null, shutter = null)
            else copy(shutter = (v.value * 1000).toLong().coerceIn(it.lower, minOf(it.upper, LONGEST)), iso = iso ?: nowIso, ev = 0)
        }
        "focus" -> if (side.closest == 0f && !side.tapFocus) null
        else copy(focus = if (v.auto) null else v.value.toFloat().coerceIn(0f, side.closest), point = null)
        "white" -> if (v.auto) copy(white = CameraMetadata.CONTROL_AWB_MODE_AUTO, kelvin = null)
        else side.presets.getOrNull(v.value.toInt())?.let { copy(white = it.first, kelvin = null) }
        "kelvin" -> if (v.auto) copy(white = CameraMetadata.CONTROL_AWB_MODE_AUTO, kelvin = null)
        else side.light?.let { copy(kelvin = v.value.roundToInt().coerceIn(White.RANGE), white = CameraMetadata.CONTROL_AWB_MODE_AUTO) }
        "lamps" -> if (side.flicker) copy(lamps = if (v.auto) 0 else LAMPS.getOrElse(v.value.toInt()) { 0 }) else null
        "torch" -> copy(torch = v.value != 0.0 && side.torch)
        "stabilize" -> copy(steady = v.value != 0.0)
        else -> null
    } ?: this
}

/** What does nothing now. [fast]: the high speed session, which keeps most things on Auto. */
fun Controls.off(fast: Boolean) = when {
    fast -> listOf("iso", "shutter", "focus", "white", "kelvin")
    iso != null -> listOf("ev", "lamps")
    else -> emptyList()
}
