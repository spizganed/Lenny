package com.spizganed.lenny

import android.graphics.ImageFormat
import android.media.ImageReader
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer

/** Reads QR codes from the frames of the camera. [found] runs on the main thread, for each frame with a code. */
class Scanner(private val found: (String) -> Unit) {
    private val thread = HandlerThread("scan").apply { start() }
    private val main = Handler(Looper.getMainLooper())
    private val images = ImageReader.newInstance(1280, 720, ImageFormat.YUV_420_888, 2)
    @Volatile private var open = true
    val surface = images.surface!!

    init {
        images.setOnImageAvailableListener({ reader ->
            val image = reader.acquireLatestImage() ?: return@setOnImageAvailableListener
            val light = image.planes[0]
            val row = light.rowStride
            val data = ByteArray(light.buffer.remaining()).also(light.buffer::get)
            image.close()
            read(data, row, 1280, 720)?.let { text -> main.post { if (open) found(text) } }
        }, Handler(thread.looper))
    }

    fun close() {
        open = false
        thread.quitSafely()
        images.close()
    }

    companion object {
        /** [light] is the brightness of each pixel, [row] bytes for a line. */
        fun read(light: ByteArray, row: Int, w: Int, h: Int): String? = try {
            val source = PlanarYUVLuminanceSource(light, row, h, 0, 0, w, h, false)
            MultiFormatReader().decode(BinaryBitmap(HybridBinarizer(source)), HINTS).text
        } catch (_: NotFoundException) {
            null
        }

        private val HINTS = mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE), DecodeHintType.ALSO_INVERTED to true)
    }
}
