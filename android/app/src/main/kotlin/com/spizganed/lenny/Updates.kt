package com.spizganed.lenny

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.SharedPreferences
import android.content.pm.PackageInstaller
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.core.content.IntentCompat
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
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL

const val GITHUB = "https://github.com/spizganed/Lenny"
const val RELEASES = "$GITHUB/releases"

/** A newer Lenny. [notes] are plain text, [apk] is the address of the app. */
data class Release(val version: String, val notes: String, val apk: String)

sealed interface Update {
    data object Unknown : Update
    data object Looking : Update
    data object Newest : Update
    data class Found(val release: Release) : Update
    data object Failed : Update
}

/**
 * Asks GitHub once a day for a newer Lenny, and installs it. It sends only the name and version of the app.
 * Android takes an update only with the signature of the app that is there.
 * [calm]: Lenny is on the screen and not live. An update ends the app.
 */
class Updates(
    private val context: Context,
    private val scope: CoroutineScope,
    private val prefs: SharedPreferences,
    private val calm: () -> Boolean,
) {
    val version = context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty()
    var state by mutableStateOf<Update>(Update.Unknown)
        private set
    /** A dev build has another package name: Android refuses the release as its update. */
    val possible = !context.packageName.endsWith(".dev")
    private var dailyState by mutableStateOf(prefs.getBoolean("updates", true))
    var daily
        get() = dailyState
        set(v) {
            dailyState = v
            prefs.edit { putBoolean("updates", v) }
        }
    private var later by mutableStateOf(prefs.getString("later", null))
    /** Percent of the download. 100: Android installs it. */
    var progress by mutableStateOf<Int?>(null)
        private set
    /** Why the last update did not work. */
    var problem by mutableStateOf<String?>(null)
        private set
    /** What to tell the user about, until they put it off. */
    val news get() = (state as? Update.Found)?.release?.takeIf { it.version != later }

    init {
        ContextCompat.registerReceiver(context, object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) = installed(i)
        }, IntentFilter(ACTION), ContextCompat.RECEIVER_NOT_EXPORTED)
        if (possible) scope.launch {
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
        if (state == Update.Looking || progress != null) return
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

    fun install(release: Release) {
        if (progress != null) return
        progress = 0
        problem = null
        scope.launch {
            try {
                val session = withContext(Dispatchers.IO) { download(release.apk) }
                progress = 100
                while (!calm()) delay(500)
                session.use {
                    val done = Intent(ACTION).setPackage(context.packageName)
                    val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                    it.commit(PendingIntent.getBroadcast(context, 0, done, PendingIntent.FLAG_UPDATE_CURRENT or mutable).intentSender)
                }
            } catch (e: IOException) {
                stopped("The download stopped. Try again.", "$e")
            } catch (e: SecurityException) { // The session is gone.
                stopped("Android did not take the update. Try again.", "$e")
            }
        }
    }

    /** Straight into an install session of Android, no file of ours stays behind. */
    private fun download(url: String): PackageInstaller.Session {
        val installer = context.packageManager.packageInstaller
        installer.mySessions.forEach { runCatching { installer.abandonSession(it.sessionId) } }
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        params.setAppPackageName(context.packageName)
        if (Build.VERSION.SDK_INT >= 31) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        val session = installer.openSession(installer.createSession(params))
        try {
            open(url) { from, size ->
                session.openWrite("lenny.apk", 0, size).use { to ->
                    val buffer = ByteArray(64 * 1024)
                    var all = 0L
                    while (true) {
                        val n = from.read(buffer)
                        if (n < 0) break
                        to.write(buffer, 0, n)
                        all += n
                        if (size > 0) progress = (all * 99 / size).toInt()
                    }
                    session.fsync(to)
                }
            }
            return session
        } catch (e: IOException) {
            session.abandon()
            throw e
        }
    }

    /** Android asks, or says how it went. After a good update this app is gone. */
    private fun installed(i: Intent) {
        val text = i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE).orEmpty()
        when (i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                progress = null
                IntentCompat.getParcelableExtra(i, Intent.EXTRA_INTENT, Intent::class.java)
                    ?.let { context.startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            }
            PackageInstaller.STATUS_SUCCESS -> {}
            PackageInstaller.STATUS_FAILURE_ABORTED ->
                if ("VERIFICATION" in text) stopped("Google Play Protect stopped the update. Try again and allow it there.", text)
                else progress = null // The user said no.
            PackageInstaller.STATUS_FAILURE_STORAGE -> stopped("Not enough space on the phone.", text)
            PackageInstaller.STATUS_FAILURE_CONFLICT -> stopped("This Lenny has another signature. Remove it and install the new one.", text)
            else -> stopped("Android did not take the update.", text)
        }
    }

    private fun stopped(why: String, log: String) {
        Journal.add("update: $why $log")
        progress = null
        problem = why
    }

    private fun get(url: String) = open(url) { from, _ -> from.readBytes().decodeToString() }

    private fun <T> open(url: String, read: (InputStream, Long) -> T): T {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 15_000
        c.readTimeout = 15_000
        c.setRequestProperty("User-Agent", "Lenny/$version")
        try {
            return c.inputStream.use { read(it, c.contentLengthLong) }
        } finally {
            c.disconnect()
        }
    }

    companion object {
        private const val API = "https://api.github.com/repos/spizganed/Lenny"
        private const val ACTION = "com.spizganed.lenny.UPDATE"
        private const val DAY = 24 * 60 * 60 * 1000L
        private val json = Json { ignoreUnknownKeys = true }

        @Serializable
        private class Raw(
            @SerialName("tag_name") val tag: String,
            val draft: Boolean,
            val prerelease: Boolean,
            val body: String? = null,
            val assets: List<Asset>,
        ) {
            val apk get() = assets.find { it.name.endsWith(".apk") && it.url.startsWith("$RELEASES/download/") }?.url
        }

        @Serializable
        private class Asset(val name: String, @SerialName("browser_download_url") val url: String)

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
                .filter { !it.draft && !it.prerelease && it.apk != null }
                .mapNotNull { r -> parse(r.tag)?.let { it to r } }
                .filter { (v, _) -> v.last() == 1 && order.compare(v, mine) > 0 }
                .maxWithOrNull { a, b -> order.compare(a.first, b.first) }
                ?.let { (v, r) -> Release(v.take(3).joinToString("."), plain(r.body.orEmpty()), r.apk!!) }
        }

        /** Markdown without its marks. */
        private fun plain(body: String) =
            body.lines().joinToString("\n") { it.trim().trimStart('#').trimStart().replace("**", "").replace("`", "") }.trim()
    }
}
