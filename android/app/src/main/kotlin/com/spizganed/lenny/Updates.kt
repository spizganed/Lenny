package com.spizganed.lenny

import android.content.SharedPreferences
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

const val GITHUB = "https://github.com/spizganed/Lenny"
const val RELEASES = "$GITHUB/releases"

/** A newer Lenny. [notes] are plain text, [page] is on the web. */
data class Release(val version: String, val notes: String, val page: String)

sealed interface Update {
    data object Unknown : Update
    data object Looking : Update
    data object Newest : Update
    data class Found(val release: Release) : Update
    data object Failed : Update
}

/** Asks GitHub once a day for a newer Lenny. It sends only the name and version of the app. */
class Updates(private val scope: CoroutineScope, private val prefs: SharedPreferences, val version: String) {
    var state by mutableStateOf<Update>(Update.Unknown)
        private set
    private var dailyState by mutableStateOf(prefs.getBoolean("updates", true))
    var daily
        get() = dailyState
        set(v) {
            dailyState = v
            prefs.edit { putBoolean("updates", v) }
        }
    private var later by mutableStateOf(prefs.getString("later", null))
    /** What to tell the user about, until they put it off. */
    val news get() = (state as? Update.Found)?.release?.takeIf { it.version != later }

    init {
        scope.launch {
            while (true) {
                val gone = System.currentTimeMillis() - prefs.getLong("looked", 0)
                // A clock that went back counts too.
                if (daily && gone !in 0..<DAY) look()
                delay(60 * 60 * 1000)
            }
        }
    }

    fun later() {
        later = news?.version ?: return
        prefs.edit { putString("later", later) }
    }

    fun look() {
        if (state == Update.Looking) return
        state = Update.Looking
        scope.launch {
            state = try {
                withContext(Dispatchers.IO) { newest(get("$API/releases?per_page=30"), version) }?.let(Update::Found) ?: Update.Newest
            } catch (e: IOException) {
                failed(e)
            } catch (e: SerializationException) {
                failed(e)
            }
            // After a failure too: no network is no reason to ask each hour.
            prefs.edit { putLong("looked", System.currentTimeMillis()) }
        }
    }

    private fun failed(e: Exception): Update {
        Journal.add("update: $e")
        return Update.Failed
    }

    private fun get(url: String): String {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 15_000
        c.readTimeout = 15_000
        c.setRequestProperty("User-Agent", "Lenny/$version")
        try {
            return c.inputStream.use { it.readBytes().decodeToString() }
        } finally {
            c.disconnect()
        }
    }

    companion object {
        private const val API = "https://api.github.com/repos/spizganed/Lenny"
        private const val DAY = 24 * 60 * 60 * 1000L
        private val json = Json { ignoreUnknownKeys = true }

        @Serializable
        private class Raw(
            @SerialName("tag_name") val tag: String,
            val draft: Boolean,
            val prerelease: Boolean,
            val body: String? = null,
            @SerialName("html_url") val page: String,
        )

        /** `2.1.0`, `v2.1.0` or `2.1.0-rc.1`. The last number: a pre-release comes before its release. */
        private fun parse(version: String): List<Int>? {
            val numbers = version.removePrefix("v").substringBefore('-').split('.').map { it.toIntOrNull() ?: return null }
            return if (numbers.size == 3) numbers + (if ('-' in version) 0 else 1) else null
        }

        /** Not `releases/latest`: that one can be a late fix of the v1 line, and would hide the newest v2. */
        fun newest(list: String, current: String): Release? {
            val order = Comparator<List<Int>> { a, b -> a.indices.map { a[it].compareTo(b[it]) }.find { it != 0 } ?: 0 }
            val mine = parse(current) ?: return null
            return json.decodeFromString<List<Raw>>(list)
                .filter { !it.draft && !it.prerelease }
                .mapNotNull { r -> parse(r.tag)?.let { it to r } }
                .filter { (v, _) -> v.last() == 1 && order.compare(v, mine) > 0 }
                .maxWithOrNull { a, b -> order.compare(a.first, b.first) }
                ?.let { (v, r) -> Release(v.take(3).joinToString("."), plain(r.body.orEmpty()), if (r.page.startsWith(RELEASES)) r.page else RELEASES) }
        }

        /** Markdown without its marks. */
        private fun plain(body: String) =
            body.lines().joinToString("\n") { it.trim().trimStart('#').trimStart().replace("**", "").replace("`", "") }.trim()
    }
}
