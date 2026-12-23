package com.spizganed.lenny

import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import android.view.Surface
import kotlin.concurrent.thread
import kotlin.math.abs

/**
 * A drawn, moving picture in place of the camera, for tests without a view of
 * the room. Like a sensor, it gives a picture that lies on its side.
 */
class Scene(val surface: Surface, fps: Int, private val orientation: Int) {
    @Volatile private var on = true
    private val start = System.nanoTime()
    private val drawer = thread(name = "scene") {
        var next = start
        while (on) {
            draw((System.nanoTime() - start) / 1e9f)
            next += 1_000_000_000L / fps
            val wait = next - System.nanoTime()
            if (wait > 0) Thread.sleep(wait / 1_000_000, (wait % 1_000_000).toInt()) else next = System.nanoTime()
        }
    }

    fun stop() {
        on = false
        drawer.join()
    }

    private fun draw(t: Float) {
        val c = try {
            surface.lockHardwareCanvas()
        } catch (_: RuntimeException) { // The encoder died.
            on = false
            return
        }
        val sideways = orientation % 180 != 0
        val (w, h) = if (sideways) c.height.toFloat() to c.width.toFloat() else c.width.toFloat() to c.height.toFloat()
        c.translate(c.width / 2f, c.height / 2f)
        c.rotate(-orientation.toFloat())
        c.translate(-w / 2, -h / 2)
        val p = Paint(Paint.ANTI_ALIAS_FLAG)
        p.shader = LinearGradient(0f, 0f, 0f, h, intArrayOf(0xFFBFD4E6.toInt(), 0xFFE9D8C3.toInt(), 0xFF8A6F5A.toInt()), null, Shader.TileMode.CLAMP)
        c.drawRect(0f, 0f, w, h, p)
        p.shader = null
        p.color = 0xFFD9A98A.toInt()
        c.drawCircle(w * abs(t / 2 % 2 - 1), h * 0.55f, w * 0.15f, p)
        p.color = Color.BLACK
        p.textSize = w * 0.12f
        c.drawText("Lenny %.2f".format(t), w * 0.1f, h * 0.2f, p)
        surface.unlockCanvasAndPost(c)
    }
}
