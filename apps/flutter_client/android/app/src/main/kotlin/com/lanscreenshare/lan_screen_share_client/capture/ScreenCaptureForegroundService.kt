package com.lanscreenshare.lan_screen_share_client.capture

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.projection.MediaProjection
import android.os.Build
import android.os.IBinder
import android.view.Surface
import androidx.core.content.ContextCompat

/**
 * Android 14-16 (API 34-36) compliant ForegroundService for screen capture (ADR-007 § 3.3).
 *
 * Enforces strict separation between `mediaProjection` and `microphone` FGS types
 * and reuses a single [VirtualDisplay] across orientation changes via `resize` + `setSurface`.
 */
class ScreenCaptureForegroundService : Service() {
    private var mediaProjection: MediaProjection? = null
    private var virtualDisplay: VirtualDisplay? = null

    companion object {
        private const val CHANNEL_ID = "lanscreenshare_capture"
        private const val NOTIFICATION_ID = 5001
        const val EXTRA_INCLUDE_MIC = "include_microphone"

        fun resolveForegroundServiceTypes(
            context: Context,
            microphoneRequested: Boolean
        ): Int {
            var types = ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
            if (canIncludeMicrophone(context, microphoneRequested)) {
                types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            }
            return types
        }

        private fun canIncludeMicrophone(context: Context, microphoneRequested: Boolean): Boolean {
            if (!microphoneRequested) return false
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return false
            return ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.RECORD_AUDIO
            ) == PackageManager.PERMISSION_GRANTED
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ensureNotificationChannel()
        val includeMic = intent?.getBooleanExtra(EXTRA_INCLUDE_MIC, false) ?: false
        val serviceTypes = resolveForegroundServiceTypes(this, includeMic)
        val notification = buildNotification()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIFICATION_ID, notification, serviceTypes)
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
        return START_NOT_STICKY
    }

    data class VirtualDisplaySpec(val width: Int, val height: Int, val densityDpi: Int)

    fun attachOrResizeVirtualDisplay(
        projection: MediaProjection,
        spec: VirtualDisplaySpec,
        surface: Surface
    ) {
        mediaProjection = projection
        val existing = virtualDisplay
        if (existing != null) {
            existing.resize(spec.width, spec.height, spec.densityDpi)
            existing.surface = surface
            return
        }
        virtualDisplay = projection.createVirtualDisplay(
            "LanScreenShareCapture",
            spec.width,
            spec.height,
            spec.densityDpi,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            surface,
            null,
            null
        )
    }

    override fun onDestroy() {
        virtualDisplay?.release()
        virtualDisplay = null
        mediaProjection?.stop()
        mediaProjection = null
        super.onDestroy()
    }

    private fun ensureNotificationChannel() {
        val manager = getSystemService(NotificationManager::class.java)
        val channel = NotificationChannel(
            CHANNEL_ID,
            "LanScreenShare Capture",
            NotificationManager.IMPORTANCE_LOW
        )
        manager.createNotificationChannel(channel)
    }

    private fun buildNotification(): Notification {
        return Notification.Builder(this, CHANNEL_ID)
            .setContentTitle("LanScreenShare")
            .setContentText("Compartiendo pantalla en la red local")
            .setSmallIcon(android.R.drawable.presence_video_online)
            .setOngoing(true)
            .build()
    }
}
