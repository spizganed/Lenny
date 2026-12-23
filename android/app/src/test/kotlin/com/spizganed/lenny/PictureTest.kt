package com.spizganed.lenny

import androidx.compose.ui.geometry.Offset
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PictureTest {
    /** With the matrices of a Nothing Phone (3a) and gains computed on their own from the same formulas. */
    @Test fun whiteBalance() {
        fun m(vararg v: Int) = DoubleArray(9) { v[it] / 128.0 }
        val cal = m(128, 0, 0, 0, 128, 0, 0, 0, 125)
        val white = White(
            6504.0, 2856.0, m(93, -12, -13, -77, 189, 11, -17, 55, 54), m(143, -30, -44, -97, 238, -10, -9, 35, 80),
            cal, cal, m(96, 5, 22, 40, 92, -4, -7, -68, 180), m(88, -9, 45, 34, 73, 21, -15, -77, 198),
        )
        for ((kelvin, gains) in listOf(2856 to listOf(1.15, 1.0, 2.44), 5000 to listOf(1.82, 1.0, 1.47), 6500 to listOf(2.0, 1.0, 1.31))) {
            val (gain, matrix) = white.at(kelvin.toDouble())
            for (i in 0..2) {
                assertEquals("$kelvin K", gains[i], gain[i], 0.02)
                assertEquals(1.0, matrix.slice(i * 3..i * 3 + 2).sum(), 0.02) // white stays white
            }
        }
    }

    @Test fun pointsTurnWithThePicture() {
        // The top left of a frame that needs a quarter turn is the top right of the picture.
        assertEquals(Offset(1f, 0f), Offset(0f, 0f).upright(1, false))
        assertEquals(Offset(0f, 0f), Offset(0f, 0f).upright(1, true))
        val p = Offset(0.25f, 0.125f)
        for (turns in -4..4) for (mirror in listOf(false, true)) assertEquals(p, p.upright(turns, mirror).toFrame(turns, mirror))
    }

    @Test fun readsTheCode() {
        val link = "lenny://c?v=2&p=47474&f=47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU&h=192.0.2.20&t=q80AAAAAAAAAAAAAAAAAAA&n=Desk"
        val (w, h, row) = Triple(1280, 720, 1344)
        val code = QRCodeWriter().encode(link, BarcodeFormat.QR_CODE, 400, 400)
        for (inverted in listOf(false, true)) {
            val light = ByteArray(row * h) { i ->
                val (x, y) = i % row - 440 to i / row - 160
                if ((x in 0..399 && y in 0..399 && code[x, y]) != inverted) 30 else 200.toByte()
            }
            assertEquals(link, Scanner.read(light, row, w, h))
        }
        assertNull(Scanner.read(ByteArray(row * h), row, w, h))
    }

    @Test fun reportsHideAddressesAndNames() {
        assertEquals(
            "12:30:05.123 to <address> (port 47474) <address> <private> 2.0.0",
            Journal.scrub("12:30:05.123 to 192.0.2.44 (port 47474) fe80::1c2:3 Desk 2.0.0", listOf("Desk", "")),
        )
    }
}
