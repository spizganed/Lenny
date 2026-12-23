package com.spizganed.lenny

import android.content.Context
import android.util.Log
import java.io.File
import java.time.LocalDateTime
import java.time.temporal.ChronoUnit
import java.util.concurrent.Executors

/** What happened, for a bug report: the last lines in memory, and two files that outlive the app. */
object Journal {
    private const val LINES = 150
    private const val FILE_MAX = 128 * 1024
    private val lines = ArrayDeque<String>()
    private val disk = Executors.newSingleThreadExecutor()
    private var dir: File? = null
    private val now get() = File(dir, "log.txt")
    private val old get() = File(dir, "log.old.txt")
    private val crash get() = File(dir, "crash.txt")

    fun start(context: Context) {
        dir = context.filesDir
        runCatching { (read(old) + read(now)).takeLast(LINES).let { synchronized(lines) { lines += it } } }
        val next = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, e ->
            runCatching { crash.writeText("${time()} in ${thread.name}\n${e.stackTraceToString()}".take(8000)) }
            next?.uncaughtException(thread, e)
        }
        add("--- start ---")
    }

    fun add(text: String) {
        Log.i("lenny", text)
        val line = "${time()} $text"
        synchronized(lines) {
            lines += line
            while (lines.size > LINES) lines.removeFirst()
        }
        if (dir == null) return
        disk.execute {
            runCatching {
                if (now.length() > FILE_MAX) now.renameTo(old)
                now.appendText(line + "\n")
            }
        }
    }

    /** The log and the last crash, without addresses and without the [private] words. */
    fun text(private: List<String>): String {
        val all = "Last crash:\n${read(crash).joinToString("\n").ifEmpty { "none" }}\n\nLog:\n" + synchronized(lines) { lines.joinToString("\n") }
        return scrub(all, private)
    }

    fun scrub(text: String, private: List<String>) = private.filter { it.length > 1 }
        .fold(text) { t, word -> t.replace(word, "<private>") }
        .replace(Regex("""\b\d{1,3}(\.\d{1,3}){3}\b"""), "<address>")
        // IPv6. Times as 12:30:05 have only two colons.
        .replace(Regex("""\b[0-9a-fA-F]{0,4}(:[0-9a-fA-F]{0,4}){3,7}\b|[0-9a-fA-F]{1,4}::[0-9a-fA-F:]*"""), "<address>")

    private fun read(f: File) = if (f.exists()) f.readLines() else emptyList()
    private fun time() = LocalDateTime.now().truncatedTo(ChronoUnit.MILLIS).toString().replace('T', ' ')
}
