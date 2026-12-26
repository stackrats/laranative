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
import java.time.DateTimeException
import java.time.DayOfWeek
import java.time.Instant
import java.time.LocalTime
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.format.DateTimeParseException
import java.time.temporal.TemporalAdjusters
import java.util.UUID

private const val FIRE = "com.laranative.bridge.REMINDER"
private const val FIRE_AWAKE = "com.laranative.bridge.REMINDER_AWAKE"
private const val OPEN = "com.laranative.bridge.OPEN_REMINDER"
private const val CHANNEL = "laranative-reminders"
private const val TAPPED = "LaraNative\\Notifications\\NotificationTapped"
private const val MINUTE = 60_000L
private const val HOUR = 60 * MINUTE

/**
 * The app's notifications: shown now, at a time, or every day or week, by AlarmManager, with the
 * phone's own notifications, and kept until they show, or for good when they come round again. The
 * push plugin shows a push that arrives while the app is open with it, too.
 */
class Reminders(private val context: Context) {
    private val prefs = context.getSharedPreferences(CHANNEL, Context.MODE_PRIVATE)
    private val alarms = context.getSystemService(AlarmManager::class.java)

    fun permitted() = NotificationManagerCompat.from(context).areNotificationsEnabled()

    fun show(notification: JSONObject) {
        val id = notification.getInt("id")
        val record = notification.toString()
        val every = every(notification)
        if (every != null) {
            val at = try {
                next(every, System.currentTimeMillis())
            } catch (_: DateTimeException) {
                throw NativeError.invalid("schedule.every isn't a time of day there is: $every")
            }
            prefs.edit().putString("pending.$id", record).apply()
            scheduleAlarm(id, at)
            return
        }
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
        if (at != null && at > System.currentTimeMillis()) {
            prefs.edit().putString("pending.$id", record).apply()
            scheduleAlarm(id, at)
        } else {
            cancel(id)
            publish(notification)
        }
    }

    /**
     * Show the reminder [id] at [at]. Only clocks and calendars may ask Android for that very
     * moment, so there are two alarms, and whichever goes off first shows it: one within ten
     * minutes, which waits while the phone's deep asleep, and one that doesn't wait for that, but
     * that Android may take up to an hour over.
     */
    private fun scheduleAlarm(id: Int, at: Long) {
        prefs.edit().putLong("due.$id", at).apply()
        if (Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms()) {
            try {
                alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, alarm(id, FIRE))
                return
            } catch (_: SecurityException) {
                // The setting may have changed since the permission check.
            }
        }
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, alarm(id, FIRE))
        alarms.setWindow(AlarmManager.RTC_WAKEUP, at, 10 * MINUTE, alarm(id, FIRE_AWAKE))
    }

    private fun cancelAlarms(id: Int) {
        alarms.cancel(alarm(id, FIRE))
        alarms.cancel(alarm(id, FIRE_AWAKE))
        prefs.edit().remove("due.$id").apply()
    }

    private fun alarm(id: Int, action: String): PendingIntent = PendingIntent.getBroadcast(
        context,
        id,
        Intent(context, ReminderReceiver::class.java).setAction(action).putExtra("id", id),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /**
     * Set the alarms again for what's pending: Android forgets them when the phone restarts, the app
     * is updated, or the owner stops it, and one that comes round again is due at another moment
     * when the phone's clock or time zone changes. One that was due meanwhile shows now, though one
     * that comes round again only within the hour: after that, its next time is soon enough.
     */
    fun rescheduleAll() {
        val now = System.currentTimeMillis()
        val entries = prefs.all.filterKeys { it.startsWith("pending.") }
        for ((key, value) in entries) {
            val record = runCatching { JSONObject(value.toString()) }.getOrNull() ?: continue
            val id = runCatching { record.getInt("id") }.getOrNull() ?: continue
            val every = every(record)
            if (every != null) {
                val due = prefs.getLong("due.$id", Long.MAX_VALUE)
                scheduleAlarm(id, next(every, now))
                if (now - due in 0..HOUR) publish(record)
                continue
            }
            val raw = record.optJSONObject("schedule")?.optJSONObject("at")?.optString("date").orEmpty()
            val at = runCatching { OffsetDateTime.parse(raw).toInstant().toEpochMilli() }.getOrNull()
            if (at == null) {
                prefs.edit().remove(key).apply()
            } else if (at > now) {
                scheduleAlarm(id, at)
            } else {
                prefs.edit().remove(key).apply()
                cancelAlarms(id)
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
        cancelAlarms(id)
        NotificationManagerCompat.from(context).cancel(id)
        prefs.edit().remove("pending.$id").remove("tap.$id").apply()
    }

    /** One of the reminder [id]'s alarms went off: show it, unless its other one has. */
    fun delivered(id: Int) {
        val record = JSONObject(prefs.getString("pending.$id", null) ?: return)
        val every = every(record)
        if (every != null) {
            // (The clock may have been put right by a moment since the alarm was set.)
            val now = System.currentTimeMillis()
            val due = prefs.getLong("due.$id", now)
            if (due > now + MINUTE) return
            scheduleAlarm(id, next(every, maxOf(now, due)))
        } else {
            prefs.edit().remove("pending.$id").apply()
            cancelAlarms(id)
        }
        publish(record)
    }

    /** When [notification] comes round again: `hour`, `minute`, and for a weekly one its `weekday`. */
    private fun every(notification: JSONObject): JSONObject? =
        notification.optJSONObject("schedule")?.optJSONObject("every")

    /**
     * The next time after [after] that [every] says, by the clock on the phone, as AlarmManager takes
     * it. The one day a year that skips it has it an hour later, and the one that has it twice, once.
     */
    private fun next(every: JSONObject, after: Long): Long {
        val now = Instant.ofEpochMilli(after).atZone(ZoneId.systemDefault())
        val time = LocalTime.of(every.optInt("hour", -1), every.optInt("minute", -1))
        val weekday = if (every.isNull("weekday")) null else DayOfWeek.of(every.optInt("weekday"))
        val today = now.toLocalDate()
        val first = if (weekday == null) today else today.with(TemporalAdjusters.nextOrSame(weekday))
        val next = first.atTime(time).atZone(now.zone).takeIf { it.isAfter(now) }
            ?: first.plusDays(if (weekday == null) 1 else 7).atTime(time).atZone(now.zone)
        return next.toInstant().toEpochMilli()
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
        if ((intent.action == FIRE || intent.action == FIRE_AWAKE) && intent.hasExtra("id")) {
            Reminders(context).delivered(intent.getIntExtra("id", 0))
        }
    }
}

/**
 * Sets the alarms again when the phone restarts, the app is updated, or the phone's clock or time
 * zone changes.
 */
class ReminderBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action in RESCHEDULE) Reminders(context.applicationContext).rescheduleAll()
    }

    private companion object {
        val RESCHEDULE = setOf(
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_MY_PACKAGE_REPLACED,
            Intent.ACTION_TIMEZONE_CHANGED,
            Intent.ACTION_TIME_CHANGED,
        )
    }
}
