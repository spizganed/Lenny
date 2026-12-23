package com.spizganed.lenny

import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.ColorSpaceTransform
import android.hardware.camera2.params.RggbChannelVector
import android.util.Rational

/** Light of a colour temperature, from the matrices that the maker measured for this sensor. Row by row, 3 × 3. */
class White(
    /** Colour temperature of the light each set of matrices was measured in. */
    private val t1: Double,
    private val t2: Double,
    private val color1: DoubleArray,
    private val color2: DoubleArray,
    private val calibration1: DoubleArray,
    private val calibration2: DoubleArray,
    private val forward1: DoubleArray,
    private val forward2: DoubleArray,
) {
    /** Gains for red, green and blue, and the matrix from the sensor to sRGB. */
    fun at(kelvin: Double): Pair<DoubleArray, DoubleArray> {
        val w = ((1 / kelvin - 1 / t1) / (1 / t2 - 1 / t1)).coerceIn(0.0, 1.0)
        fun mix(a: DoubleArray, b: DoubleArray) = DoubleArray(9) { a[it] * (1 - w) + b[it] * w }
        // How the sensor sees white in this light.
        val white = apply(times(mix(calibration1, calibration2), mix(color1, color2)), xyz(kelvin))
        val top = white.max()
        return DoubleArray(3) { top / white[it] } to times(D50_TO_SRGB, mix(forward1, forward2))
    }

    /** Kim et al., 1667 to 25000 K. */
    private fun xyz(t: Double): DoubleArray {
        val x = if (t <= 4000) -0.2661239e9 / (t * t * t) - 0.2343589e6 / (t * t) + 0.8776956e3 / t + 0.179910
        else -3.0258469e9 / (t * t * t) + 2.1070379e6 / (t * t) + 0.2226347e3 / t + 0.240390
        val y = when {
            t <= 2222 -> -1.1063814 * x * x * x - 1.34811020 * x * x + 2.18555832 * x - 0.20219683
            t <= 4000 -> -0.9549476 * x * x * x - 1.37418593 * x * x + 2.09137015 * x - 0.16748867
            else -> 3.0817580 * x * x * x - 5.87338670 * x * x + 3.75112997 * x - 0.37001483
        }
        return doubleArrayOf(x / y, 1.0, (1 - x - y) / y)
    }

    private fun apply(m: DoubleArray, v: DoubleArray) = DoubleArray(3) { r -> (0..2).sumOf { m[r * 3 + it] * v[it] } }
    private fun times(a: DoubleArray, b: DoubleArray) = DoubleArray(9) { i -> (0..2).sumOf { a[i / 3 * 3 + it] * b[it * 3 + i % 3] } }

    fun set(b: CaptureRequest.Builder, kelvin: Int) {
        val (gain, matrix) = at(kelvin.toDouble())
        b.set(CaptureRequest.CONTROL_AWB_MODE, CameraMetadata.CONTROL_AWB_MODE_OFF)
        b.set(CaptureRequest.COLOR_CORRECTION_MODE, CameraMetadata.COLOR_CORRECTION_MODE_TRANSFORM_MATRIX)
        b.set(CaptureRequest.COLOR_CORRECTION_GAINS, RggbChannelVector(gain[0].toFloat(), gain[1].toFloat(), gain[1].toFloat(), gain[2].toFloat()))
        b.set(CaptureRequest.COLOR_CORRECTION_TRANSFORM, ColorSpaceTransform(Array(9) { Rational((matrix[it] * 10_000).toInt(), 10_000) }))
    }

    companion object {
        val RANGE = 2300..10_000
        private val D50_TO_SRGB = doubleArrayOf(
            3.1338561, -1.6168667, -0.4906146, -0.9787684, 1.9161415, 0.0334540, 0.0719453, -0.2289914, 1.4052427,
        )

        /** `null`: the maker did not publish the matrices, or does not let apps set them. */
        fun of(c: CameraCharacteristics): White? {
            fun matrix(key: CameraCharacteristics.Key<ColorSpaceTransform>) =
                c.get(key)?.let { m -> DoubleArray(9) { m.getElement(it % 3, it / 3).toDouble() } }
            val can = c.get(CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES) ?: return null
            if (CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_MANUAL_POST_PROCESSING !in can) return null
            if (CameraMetadata.CONTROL_AWB_MODE_OFF !in (c.get(CameraCharacteristics.CONTROL_AWB_AVAILABLE_MODES) ?: return null)) return null
            return White(
                temperature(c.get(CameraCharacteristics.SENSOR_REFERENCE_ILLUMINANT1)) ?: return null,
                temperature(c.get(CameraCharacteristics.SENSOR_REFERENCE_ILLUMINANT2)?.toInt()) ?: return null,
                matrix(CameraCharacteristics.SENSOR_COLOR_TRANSFORM1) ?: return null,
                matrix(CameraCharacteristics.SENSOR_COLOR_TRANSFORM2) ?: return null,
                matrix(CameraCharacteristics.SENSOR_CALIBRATION_TRANSFORM1) ?: return null,
                matrix(CameraCharacteristics.SENSOR_CALIBRATION_TRANSFORM2) ?: return null,
                matrix(CameraCharacteristics.SENSOR_FORWARD_MATRIX1) ?: return null,
                matrix(CameraCharacteristics.SENSOR_FORWARD_MATRIX2) ?: return null,
            )
        }

        /** The lights that sensors are measured in. */
        private fun temperature(illuminant: Int?) = when (illuminant) {
            CameraMetadata.SENSOR_REFERENCE_ILLUMINANT1_STANDARD_A, CameraMetadata.SENSOR_REFERENCE_ILLUMINANT1_TUNGSTEN -> 2856.0
            CameraMetadata.SENSOR_REFERENCE_ILLUMINANT1_D50 -> 5003.0
            CameraMetadata.SENSOR_REFERENCE_ILLUMINANT1_D55, CameraMetadata.SENSOR_REFERENCE_ILLUMINANT1_DAYLIGHT -> 5503.0
            CameraMetadata.SENSOR_REFERENCE_ILLUMINANT1_D65 -> 6504.0
            CameraMetadata.SENSOR_REFERENCE_ILLUMINANT1_D75 -> 7504.0
            else -> null
        }
    }
}
