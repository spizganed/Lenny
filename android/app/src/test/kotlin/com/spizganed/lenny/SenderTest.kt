package com.spizganed.lenny

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

class SenderTest {
    private var now = 1L
    private var keys = 0
    private val gate = LinkedBlockingQueue<Unit>()
    private val written = LinkedBlockingQueue<Int>()
    private val sender = Sender({ now }, { keys++ }) { gate.take(); written += it[0].toInt() }

    private fun offer(key: Boolean = false) = sender.offer(key) { byteArrayOf(it.toByte()) }
    private fun next() = written.poll(2, TimeUnit.SECONDS)

    @Test fun aStuckLinkDropsAllAndStartsWithAKeyframe() {
        sender.rate = Rate(10_000_000, 1_000_000)
        val runner = thread { sender.run() }
        offer() // 0: nothing before the first keyframe
        offer(key = true) // 1
        repeat(3) { offer() } // 2, 3, 4
        repeat(2) { gate += Unit }
        assertEquals(1, next())
        assertEquals(2, next())
        Thread.sleep(50) // until the writer has 3
        now = 1000 // 3 is stuck
        while (sender.stuck() != 999L) Thread.sleep(1)
        offer() // 5 notices it: 3, 4 and 5 are lost
        assertEquals(1, keys) // no use while 3 fills the pipe
        assertTrue(sender.rate.now < 10_000_000)
        sender.got(3, 900)
        offer() // 6
        assertEquals(2, keys)
        offer(key = true) // 7
        repeat(5) { gate += Unit }
        assertEquals(3, next()) // was already on its way
        assertEquals(7, next())
        assertEquals(3, sender.count().lost) // 4, 5 and 6
        assertEquals(0, sender.count().lost)
        sender.close()
        runner.join(2000)
        assertTrue(!runner.isAlive)
    }

    @Test fun framesThatThePcDoesNotReportAreLate() {
        val runner = thread { sender.run() }
        repeat(10) { gate += Unit }
        offer(key = true)
        next()
        offer()
        next()
        while (sender.stuck() != 0L) Thread.sleep(1)
        now = 200
        sender.got(0, 20)
        assertEquals(0, keys)
        now = 300
        sender.got(0, 20)
        offer()
        assertEquals(0, keys)
        sender.got(1, 200)
        offer()
        assertEquals(1, keys)
        sender.close()
        runner.join()
    }

    @Test fun oneKeyframeForManyRequests() {
        repeat(5) { sender.keyframe() }
        assertEquals(1, keys)
        now = 600
        offer(key = true)
        sender.keyframe() // it is in the queue
        assertEquals(1, keys)
    }

    @Test fun rateDropsToWhatArrivesAndDoesNotRunIntoTheSameWall() {
        val rate = Rate(10_000_000, 1_000_000)
        for (t in 0L..1000 step 100) rate.got(t, 100_000, 20) // 8 Mbit/s
        rate.down(1000)
        assertEquals(8_160_000, rate.now) // six reports in half a second, 0.85 of that
        val wall = rate.now
        var t = 1000L
        while (rate.now == wall) { t += 100; rate.got(t, 100_000, 20) }
        assertTrue(t >= 5000)
        rate.down(t + 1000)
        assertTrue(rate.now <= wall)
        val end = t + 55_000
        while (t < end) { t += 100; rate.got(t, 100_000, 20); assertTrue(rate.now <= wall) }
        while (t < end + 30_000) { t += 100; rate.got(t, 100_000, 20) }
        assertEquals(10_000_000, rate.now)
    }

    @Test fun aGrowingDelayLowersTheRate() {
        val rate = Rate(10_000_000, 1_000_000)
        rate.got(0, 100_000, 20)
        for (t in 100L..400 step 100) rate.got(t, 100_000, 80)
        assertTrue(rate.now < 10_000_000)
    }
}
