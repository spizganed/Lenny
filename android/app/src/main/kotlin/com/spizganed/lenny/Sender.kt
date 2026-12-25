package com.spizganed.lenny

/**
 * The bitrate the link can carry. It drops to what really arrives, and climbs
 * back slowly. Times are milliseconds of any clock.
 */
class Rate(val target: Int, private val floor: Int) {
    var now = target
        private set
    /** At the floor for 5 s: the user should know. */
    val weak get() = lowSince != 0L && clock - lowSince > 5000

    private var clock = 0L
    private var lowSince = 0L
    private var changed = Long.MIN_VALUE / 2
    /** Before the last step up, and when that was. */
    private var before = target
    private var stepped = Long.MIN_VALUE / 2
    /** A step up that failed is not tried again for a minute. */
    private var ceiling = target
    private var ceilingUntil = 0L
    private var slowSince = 0L
    private val arrived = ArrayDeque<Pair<Long, Int>>()
    private val delays = ArrayDeque<Pair<Long, Int>>()

    /** Reported by the PC: [bytes] more are there, the last frame was [delay] ms old. */
    fun got(t: Long, bytes: Int, delay: Int) {
        clock = t
        arrived += t to bytes
        delays += t to delay
        while (arrived.first().first < t - 500) arrived.removeFirst()
        while (delays.first().first < t - 10_000) delays.removeFirst()
        if (delay <= delays.minOf { it.second } + 40) slowSince = 0
        else if (slowSince == 0L) slowSince = t
        else if (t - slowSince >= 300) down(t)
        if (t > ceilingUntil) ceiling = target
        if (now < ceiling && t - changed >= 4000) {
            before = now
            stepped = t
            set(t, minOf(now + target / 10, ceiling))
        }
    }

    fun down(t: Long) {
        clock = t
        if (t - stepped < 10_000) {
            ceiling = before
            ceilingUntil = t + 60_000
        }
        if (t - changed < 1000) return
        // A still picture needs few bytes: what arrived is then less than what fits, so never below half.
        val fits = arrived.sumOf { it.second } * 8L * 2
        set(t, maxOf((fits * 0.85).toInt(), now / 2).coerceAtMost((now * 0.9).toInt()))
    }

    private fun set(t: Long, rate: Int) {
        now = rate.coerceIn(floor, target)
        changed = t
        slowSince = 0
        if (now > floor || floor == target) lowSince = 0 else if (lowSince == 0L) lowSince = t
    }
}

/** [lost]: encoded, but too late to send. */
data class Traffic(val bytes: Long, val frames: Int, val lost: Int)

/**
 * Encoded frames on their way to the PC. Old frames never pile up: when one
 * waits too long all are dropped, because each needs the one before it, and
 * the picture starts again with a keyframe.
 */
class Sender(
    private val now: () -> Long = { System.nanoTime() / 1_000_000 },
    private val askKey: () -> Unit,
    private val write: (ByteArray) -> Unit,
) {
    private class Frame(val seq: Int, val key: Boolean, val bytes: ByteArray, val at: Long) {
        /** A keyframe is many times larger. Counting it as late would only ask for the next one. */
        fun late(t: Long, limit: Long) = t - at > if (key) limit + 350 else limit
    }

    private val lock = Object()
    private val queue = ArrayDeque<Frame>()
    private var writing: Frame? = null
    /** 0: no write is running. */
    private var writeStart = 0L
    /** Written, not yet reported by the PC. */
    private val out = ArrayDeque<Frame>()
    private var seq = 0
    private var waitKey = true
    /** The last frame that left. After a drop nothing follows until the PC has it: a keyframe behind a full pipe would be late too. */
    private var left = -1
    private var drain = -1
    private var drainEnd = Long.MIN_VALUE / 2
    private var asked = Long.MIN_VALUE / 2
    private var closed = false
    private var frames = 0
    private var bytes = 0L
    private var lost = 0

    var rate = Rate(1, 1)
        set(v) = synchronized(lock) { field = v }

    /** `null`: no packet is needed now, a keyframe has to come first. */
    fun offer(key: Boolean, packet: (seq: Int) -> ByteArray) = synchronized(lock) {
        val n = seq++
        val t = now()
        if ((writing ?: queue.firstOrNull())?.late(t, 150) == true) late(t)
        if (waitKey && (!key || t < drainEnd)) {
            if (left >= 0) lost++ // Before the first one nothing is missing.
            return@synchronized ask(t)
        }
        waitKey = false
        queue += Frame(n, key, packet(n), t)
        lock.notifyAll()
    }

    /** The PC has [last], and it was [delay] ms old. */
    fun got(last: Int, delay: Int) = synchronized(lock) {
        val t = now()
        var bytes = 0
        while (out.isNotEmpty() && out.first().seq - last <= 0) bytes += out.removeFirst().bytes.size
        rate.got(t, bytes, delay)
        if (last - drain >= 0) drainEnd = t
        // Between phone and PC there are more queues, as the one of adb. Reports come each 100 ms.
        if (!waitKey && out.firstOrNull()?.late(t, 250) == true) late(t)
    }

    private fun late(t: Long) {
        writing = null // it goes on, but nobody waits for it
        lost += queue.size
        queue.clear()
        out.clear()
        waitKey = true
        rate.down(t)
        drain = left
        drainEnd = t + 2000
    }

    private fun ask(t: Long) {
        if (t - asked < 500 || t < drainEnd) return
        asked = t
        askKey()
    }

    /** The PC asks for a keyframe. One that is on its way will do. */
    fun keyframe() = synchronized(lock) {
        if (writing?.key != true && queue.none { it.key }) ask(now())
    }

    /** The PC cannot use the next frames without a keyframe. */
    fun restart() = synchronized(lock) {
        waitKey = true
        ask(now())
    }

    /** What went out and what did not since the last call. */
    fun count() = synchronized(lock) {
        Traffic(bytes, frames, lost).also {
            bytes = 0
            frames = 0
            lost = 0
        }
    }

    /** Milliseconds that one write has been stuck. */
    fun stuck() = synchronized(lock) { if (writeStart == 0L) 0 else now() - writeStart }

    /** The thread that writes. It ends with [close], or with the error of [write]. */
    fun run() {
        while (true) {
            val frame = synchronized(lock) {
                writing?.let { out += it }
                writing = null
                writeStart = 0
                while (queue.isEmpty() && !closed) lock.wait()
                if (closed) return
                queue.removeFirst().also {
                    writing = it
                    writeStart = now()
                    left = it.seq
                    frames++
                    bytes += it.bytes.size
                }
            }
            write(frame.bytes)
        }
    }

    fun close() = synchronized(lock) {
        closed = true
        lock.notifyAll()
    }
}
