package com.laranative.bridge.functions

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.laranative.bridge.R

/**
 * A foreground service that keeps the app alive while it works out of sight: while the camera app
 * is open over it ([CameraService]), and while the microphone records, the screen locked or not
 * ([RecordingService]). Android may stop an app in the background to free memory, and a photo or
 * a recording would go with it. The phone shows a notification while one runs.
 */
abstract class KeepAlive : Service() {
    /** What the notification says (a string resource, in the phone's language), and its icon. */
    protected abstract val doing: Int
    protected abstract val icon: Int

    /** Start, in the foreground, with [notification]: each service as its type asks. */
    protected abstract fun foreground(notification: Notification)

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val notifications = getSystemService(NotificationManager::class.java)
        notifications?.createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                getString(R.string.laranative_camera_and_microphone),
                NotificationManager.IMPORTANCE_LOW,
            ),
        )
        val app = packageManager.getLaunchIntentForPackage(packageName)?.let {
            PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE)
        }
        try {
            foreground(
                NotificationCompat.Builder(this, CHANNEL)
                    .setSmallIcon(icon)
                    .setContentTitle(applicationInfo.loadLabel(packageManager))
                    .setContentText(getString(doing))
                    .setContentIntent(app)
                    .setOngoing(true)
                    .build(),
            )
        } catch (error: Exception) {
            Log.w("NativeBridge", "${javaClass.simpleName} couldn't start in foreground", error)
            stopSelf()
        }
        return START_NOT_STICKY
    }

    companion object {
        private const val CHANNEL = "laranative.keep-alive"
        const val CAMERA_NOTIFICATION = 7_201
        const val RECORDING_NOTIFICATION = 7_202

        /** Start [service], while the app is on screen: whether it started. */
        fun start(context: Context, service: Class<out KeepAlive>): Boolean = try {
            ContextCompat.startForegroundService(context, Intent(context, service))
            true
        } catch (error: Exception) {
            Log.w("NativeBridge", "${service.simpleName} couldn't start", error)
            false
        }

        fun stop(context: Context, service: Class<out KeepAlive>) {
            context.stopService(Intent(context, service))
        }
    }
}

/**
 * Keeps the app alive while the camera app is open over it: a short foreground service, which
 * needs no permission of its own, and which Android ends after a few minutes.
 */
class CameraService : KeepAlive() {
    override val doing = R.string.laranative_camera_open
    override val icon = android.R.drawable.ic_menu_camera

    override fun foreground(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(CAMERA_NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE)
        } else {
            startForeground(CAMERA_NOTIFICATION, notification)
        }
    }

    override fun onTimeout(startId: Int) {
        stopSelf()
    }
}

/**
 * Keeps the microphone recording while the app's out of sight, as with the screen locked: Android
 * lets an app use it then only from a foreground service of the microphone's type, started while
 * the app was on screen. Since Android 14 that needs FOREGROUND_SERVICE_MICROPHONE, which
 * `laranative plugin add microphone` declares.
 */
class RecordingService : KeepAlive() {
    override val doing = R.string.laranative_recording
    override val icon = android.R.drawable.ic_btn_speak_now

    override fun foreground(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            startForeground(RECORDING_NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(RECORDING_NOTIFICATION, notification)
        }
    }
}
