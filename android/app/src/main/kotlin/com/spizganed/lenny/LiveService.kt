package com.spizganed.lenny

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.net.wifi.WifiManager
import android.os.Build
import android.os.PowerManager

/**
 * Keeps the process, the camera and the network awake while a computer is
 * connected. It must start while the app is on the screen: Android gives the
 * camera to no service that starts in the background. So it also stays through
 * a lost link.
 */
class LiveService : Service() {
    private lateinit var awake: PowerManager.WakeLock
    private lateinit var wifi: List<WifiManager.WifiLock>

    override fun onCreate() {
        awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "lenny:live").apply { acquire() }
        // The low delay works from Android 10, but only with the screen on. The other one is for a dark screen before Android 14.
        @Suppress("DEPRECATION")
        wifi = listOf(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, WifiManager.WIFI_MODE_FULL_HIGH_PERF).map { mode ->
            getSystemService(WifiManager::class.java).createWifiLock(mode, "lenny:$mode").apply {
                setReferenceCounted(false)
                try {
                    acquire()
                } catch (e: SecurityException) { // Some Galaxy S10.
                    Journal.add("wifi lock: $e")
                }
            }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
        val app = (application as Lenny).app
        if (intent?.action == END) app.disconnect()
        try {
            val type = if (Build.VERSION.SDK_INT >= 30) ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA else 0
            startForeground(1, notification(this, app.link), type)
        } catch (e: RuntimeException) { // Without the permission for the camera. Then there is no stream to keep.
            Journal.add("service: $e")
            stopSelf()
        }
        if (app.link is Link.Off) stopSelf()
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        awake.release()
        wifi.forEach { if (it.isHeld) it.release() }
    }

    override fun onBind(intent: Intent?) = null

    companion object {
        private const val END = "end"

        /** Starts, changes or stops with the link. */
        fun show(context: Context, link: Link) {
            val intent = Intent(context, LiveService::class.java)
            when (link) {
                Link.Off -> {
                    context.stopService(intent)
                    context.getSystemService(NotificationManager::class.java).cancel(1)
                }
                is Link.Connecting -> try {
                    // Not startForegroundService: that one kills the app when the link fails before the service runs.
                    context.startService(intent)
                } catch (e: IllegalStateException) { // In the background already.
                    Journal.add("service: $e")
                }
                is Link.Live -> context.getSystemService(NotificationManager::class.java).notify(1, notification(context, link))
            }
        }

        private fun notification(context: Context, link: Link): Notification {
            context.getSystemService(NotificationManager::class.java)
                .createNotificationChannel(NotificationChannel("live", "Live", NotificationManager.IMPORTANCE_LOW))
            val text = when (link) {
                Link.Off -> "Disconnected"
                is Link.Connecting -> "Connecting to ${link.to.name}"
                is Link.Live -> if (link.lost) "Connecting again to ${link.to.name}" else "Live on ${link.to.name}"
            }
            val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            val end = PendingIntent.getService(context, 0, Intent(context, LiveService::class.java).setAction(END), PendingIntent.FLAG_IMMUTABLE)
            return Notification.Builder(context, "live")
                .setSmallIcon(R.drawable.ic_video)
                .setContentTitle(text)
                .setContentIntent(open)
                .setOngoing(true)
                .setCategory(Notification.CATEGORY_SERVICE)
                .addAction(Notification.Action.Builder(Icon.createWithResource(context, R.drawable.ic_power), "Disconnect", end).build())
                .build()
        }
    }
}
