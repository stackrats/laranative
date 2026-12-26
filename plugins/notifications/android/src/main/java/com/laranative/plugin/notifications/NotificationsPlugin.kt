package com.laranative.plugin.notifications

import android.Manifest
import android.content.Intent
import android.os.Build
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import org.json.JSONArray
import org.json.JSONObject

/**
 * Notifications now, later, or every day or week, even with the app closed: `Notifications.*`,
 * with the phone's AlarmManager and notifications ([Reminders]). A tap on one opens the app, and is
 * sent as `LaraNative\Notifications\NotificationTapped` once Rust listens, with the `extra` it was
 * shown with.
 */
class NotificationsPlugin : NativePlugin {
    private lateinit var plugin: PluginContext
    private val reminders by lazy { Reminders(plugin.context) }

    override fun register(plugin: PluginContext) {
        this.plugin = plugin
        // Stopping the app in the phone's settings takes its alarms: opening it sets them again.
        reminders.rescheduleAll()
        plugin.function("Notifications.Show") { parameters ->
            reminders.show(parameters)
            JSONObject()
        }
        plugin.function("Notifications.Cancel") { parameters ->
            val ids = parameters.getJSONArray("notifications")
            for (index in 0 until ids.length()) reminders.cancel(ids.getInt(index))
            JSONObject()
        }
        plugin.function("Notifications.Pending") { JSONArray(reminders.pending()) }
        plugin.function("Notifications.CheckPermissions") { permission() }
        plugin.function("Notifications.RequestPermissions") {
            if (Build.VERSION.SDK_INT >= 33 && !reminders.permitted()) {
                plugin.allows(Manifest.permission.POST_NOTIFICATIONS)
            }
            permission()
        }
        // Android's launcher shows a dot for the app's notifications by itself, with no count for an
        // app to set...
        plugin.function("Notifications.SetBadge") { JSONObject().put("supported", false) }
    }

    /** The tap that opened the app, now Rust listens. */
    override fun onListening() {
        reminders.tap(plugin.activity.intent)
    }

    /** ...and those while it's open. */
    override fun onNewIntent(intent: Intent) {
        reminders.tap(intent)
    }

    private fun permission() = JSONObject().put("permissionState", if (reminders.permitted()) "granted" else "denied")
}
