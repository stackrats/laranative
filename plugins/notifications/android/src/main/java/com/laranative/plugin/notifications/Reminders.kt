package com.laranative.plugin.notifications

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import com.laranative.bridge.EventSink
import com.laranative.bridge.NativeError
import org.json.JSONObject
import java.time.OffsetDateTime
import java.time.format.DateTimeParseException
import java.util.UUID

private const val FIRE = "com.laranative.bridge.REMINDER"
private const val OPEN = "com.laranative.bridge.OPEN_REMINDER"
private const val CHANNEL = "laranative-reminders"
private const val TAPPED = "LaraNative\\Notifications\\NotificationTapped"

/**
 * The app's notifications: shown now, or at a time, by AlarmManager, with the phone's own
 * notifications, and kept until they show. The push plugin shows a push that arrives while the app
 * is open with it, too.
 */
class Reminders(private val context: Context) {
    private val prefs = context.getSharedPreferences(CHANNEL, Context.MODE_PRIVATE)
    private val alarms = context.getSystemService(AlarmManager::class.java)

    fun permitted() = NotificationManagerCompat.from(context).areNotificationsEnabled()

    fun show(notification: JSONObject) {
        val id = notification.getInt("id")
        val scheduleAt = notification.optJSONObject("schedule")?.optJSONObject("at")
        val at = if (scheduleAt != null && !scheduleAt.isNull("date")) {
            val raw = scheduleAt.optString("date")
            try {
                OffsetDateTime.parse(raw).toInstant().toEpochMilli()
            } catch (_: DateTimeParseException) {
                throw NativeError.invalid("schedule.at.date isn't a valid ISO-8601 date: $raw")
            }
        } else {
            null
        }
        val record = notification.toString()
        if (at != null && at > System.currentTimeMillis()) {
            prefs.edit().putString("pending.$id", record).apply()
            scheduleAlarm(id, at)
        } else {
            cancel(id)
            publish(notification)
        }
    }

    private fun scheduleAlarm(id: Int, at: Long) {
        val intent = Intent(context, ReminderReceiver::class.java).setAction(FIRE).putExtra("id", id)
        val pending = PendingIntent.getBroadcast(
            context,
            id,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        if (Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms()) {
            try {
                alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pending)
                return
            } catch (_: SecurityException) {
                // The setting may have changed since the permission check.
            }
        }
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pending)
    }

    /** Re-register pending scheduled alarms after device reboot or app update. */
    fun rescheduleAll() {
        val now = System.currentTimeMillis()
        val entries = prefs.all.filterKeys { it.startsWith("pending.") }
        for ((key, value) in entries) {
            val record = runCatching { JSONObject(value.toString()) }.getOrNull() ?: continue
            val id = runCatching { record.getInt("id") }.getOrNull() ?: continue
            val raw = record.optJSONObject("schedule")?.optJSONObject("at")?.optString("date").orEmpty()
            val at = runCatching { OffsetDateTime.parse(raw).toInstant().toEpochMilli() }.getOrNull()
            if (at == null) {
                prefs.edit().remove(key).apply()
            } else if (at > now) {
                scheduleAlarm(id, at)
            } else {
                prefs.edit().remove(key).apply()
                publish(record)
            }
        }
    }

    fun pending() = prefs.all.filterKeys { it.startsWith("pending.") }.values.mapNotNull { value ->
        runCatching {
            val record = JSONObject(value.toString())
            mapOf("id" to record.getInt("id"), "title" to record.getString("title"), "body" to record.optString("body"))
        }.getOrNull()
    }

    fun cancel(id: Int) {
        val intent = Intent(context, ReminderReceiver::class.java).setAction(FIRE).putExtra("id", id)
        val pending = PendingIntent.getBroadcast(
            context,
            id,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_NO_CREATE,
        )
        if (pending != null) alarms.cancel(pending)
        NotificationManagerCompat.from(context).cancel(id)
        prefs.edit().remove("pending.$id").remove("tap.$id").apply()
    }

    fun delivered(id: Int) {
        val raw = prefs.getString("pending.$id", null) ?: return
        prefs.edit().remove("pending.$id").apply()
        publish(JSONObject(raw))
    }

    fun tap(intent: Intent?): Boolean {
        if (intent?.action != OPEN || !intent.hasExtra("id")) return false
        val id = intent.getIntExtra("id", 0)
        val nonce = intent.getStringExtra("nonce") ?: return false
        if (prefs.getString("tap.$id", null) != nonce) return false
        prefs.edit().remove("tap.$id").apply()
        val extra = runCatching { JSONObject(intent.getStringExtra("extra") ?: "{}") }.getOrDefault(JSONObject())
        EventSink.send(TAPPED, JSONObject().put("id", id).put("data", extra).toString())
        return true
    }

    @android.annotation.SuppressLint("MissingPermission")
    private fun publish(notification: JSONObject) {
        if (!permitted() ||
            (
                Build.VERSION.SDK_INT >= 33 &&
                    androidx.core.content.ContextCompat.checkSelfPermission(
                        context,
                        Manifest.permission.POST_NOTIFICATIONS,
                    ) !=
                    android.content.pm.PackageManager.PERMISSION_GRANTED
                )
        ) {
            return
        }
        val manager = context.getSystemService(NotificationManager::class.java)
        // Named in the phone's language, again each time, as it may have changed...
        val name = context.getString(R.string.laranative_reminders)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_DEFAULT))
        val id = notification.getInt("id")
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return
        val nonce = UUID.randomUUID().toString()
        prefs.edit().putString("tap.$id", nonce).apply()
        launch.action = OPEN
        launch.putExtra("id", id).putExtra("nonce", nonce)
            .putExtra("extra", notification.optJSONObject("extra")?.toString() ?: "{}")
        val tap = PendingIntent.getActivity(
            context,
            id,
            launch,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val title = notification.getString("title")
        val body = notification.optString("body")
        val smallIcon = context.applicationInfo.icon.takeIf { it != 0 } ?: android.R.drawable.ic_dialog_info
        val message = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(smallIcon)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(tap)
            .setAutoCancel(true)
            .build()
        manager.notify(id, message)
    }
}

/** Shows a scheduled notification when its alarm goes off. */
class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == FIRE && intent.hasExtra("id")) {
            Reminders(context).delivered(intent.getIntExtra("id", 0))
        }
    }
}

/** Reschedules pending reminders after device reboot or app replacement. */
class ReminderBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED ||
            intent.action == Intent.ACTION_MY_PACKAGE_REPLACED
        ) {
            Reminders(context.applicationContext).rescheduleAll()
        }
    }
}
