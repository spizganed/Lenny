package com.spizganed.lenny

import android.Manifest
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.spizganed.lenny.ui.ProvideTheme
import com.spizganed.lenny.ui.Screen
import com.spizganed.lenny.ui.Theme

class MainActivity : ComponentActivity() {
    private lateinit var app: App
    private var allowed by mutableStateOf(false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        app = (application as Lenny).app
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        onNewIntent(intent)
        // The picture turns with the phone at once, without Android's spin of a screenshot.
        window.attributes = window.attributes.apply { rotationAnimation = WindowManager.LayoutParams.ROTATION_ANIMATION_SEAMLESS }
        setContent {
            // Like a camera app: it turns with the phone, also when Android's own rotation is locked.
            LaunchedEffect(app.lockTurn) {
                requestedOrientation = if (app.lockTurn) ActivityInfo.SCREEN_ORIENTATION_LOCKED else ActivityInfo.SCREEN_ORIENTATION_FULL_SENSOR
            }
            LaunchedEffect(app.theme, app.link is Link.Live) {
                val light = app.theme == Theme.Light && app.link !is Link.Live
                val style = if (light) SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT) else SystemBarStyle.dark(Color.TRANSPARENT)
                enableEdgeToEdge(style, style)
            }
            // The notification shows that the camera is on when the app is not. Android asks only twice.
            LaunchedEffect(app.link is Link.Live) {
                if (app.link is Link.Live && !app.scene && Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
            }
            ProvideTheme(app.theme) { Screen(app, allowed) { requestPermissions(arrayOf(Manifest.permission.CAMERA), 0) } }
        }
    }

    /** Tests without a view of the room: `am start ... --ez scene true`. It stays on until the app ends. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (packageName.endsWith(".dev") && intent.getBooleanExtra("scene", false)) app.scene()
    }

    // Also after a change in Android's settings.
    override fun onResume() {
        super.onResume()
        val before = allowed
        allowed = checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
        if (allowed && !before) app.camera.allowed()
    }

    override fun onStart() {
        super.onStart()
        app.visible = true
    }

    override fun onStop() {
        app.visible = false
        super.onStop()
    }
}
