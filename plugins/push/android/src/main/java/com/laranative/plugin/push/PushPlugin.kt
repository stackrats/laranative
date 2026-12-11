package com.laranative.plugin.push

import android.Manifest
import android.content.Context
import android.content.Intent
import android.os.Build
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import com.laranative.bridge.EventSink
import com.laranative.bridge.NativeError
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import com.laranative.bridge.Reply
import com.laranative.bridge.answerLater
import com.laranative.plugin.notifications.Reminders
import org.json.JSONObject

/** SharedPreferences backing store for push tokens rotated while the app isn't listening. */
private const val PUSH_PREFS = "laranative-push"
private const val PENDING_TOKEN = "pending_token"

/** The phone has a push token for the app, new or changed: its `token`. */
private const val PUSH_TOKEN = "LaraNative\\Push\\TokenGenerated"

/** A push arrived while the app was open: its `title`, `body` and `data`. */
private const val PUSH_RECEIVED = "LaraNative\\Notifications\\PushReceived"

/** A notification was tapped: a push's has no `id`, and its `data`. */
private const val PUSH_TAPPED = "LaraNative\\Notifications\\NotificationTapped"

/** Why there's no push token: the app hasn't its Firebase project. */
private const val NOT_CONFIGURED =
    "Push needs the app's Firebase project on Android: put its google-services.json in native/ and build the app again"

/**
 * Push, through Firebase Cloud Messaging, as Capacitor's push plugin does it: LaraNative's own
 * service and calls, so it works whether the app has a WebView or not. The app's Firebase project
 * comes with its google-services.json, which the build applies: without it, nothing here touches
 * Firebase, and registering says so.
 */
class PushPlugin : NativePlugin {
    private lateinit var plugin: PluginContext

    override fun register(plugin: PluginContext) {
        this.plugin = plugin
        plugin.function("Notifications.PushConfigured") { JSONObject().put("configured", configured(plugin.context)) }
        plugin.function("Notifications.RegisterForPush") {
            // Without the app's Firebase project there's no token to get, so the owner isn't asked
            // to allow notifications for nothing...
            if (!configured(plugin.context)) throw NativeError("NOT_CONFIGURED", NOT_CONFIGURED)
            val reminders = Reminders(plugin.context)
            // ...and pushes show as notifications, which the owner may have to allow first.
            if (Build.VERSION.SDK_INT >= 33 && !reminders.permitted()) {
                plugin.allows(Manifest.permission.POST_NOTIFICATIONS)
                if (!reminders.permitted()) {
                    throw NativeError("PERMISSION_DENIED", "Notifications are turned off for this app")
                }
            }
            answerLater { reply -> register(plugin.context, reply) }
        }
        plugin.function("Notifications.UnregisterForPush") {
            answerLater { reply -> unregister(plugin.context, reply) }
        }
    }

    /** A push's notification tapped while the app was closed, which opened it... */
    override fun onListening() {
        val prefs = plugin.context.getSharedPreferences(PUSH_PREFS, Context.MODE_PRIVATE)
        val pendingToken = prefs.getString(PENDING_TOKEN, null)
        if (!pendingToken.isNullOrEmpty()) {
            prefs.edit().remove(PENDING_TOKEN).apply()
            EventSink.send(PUSH_TOKEN, JSONObject().put("token", pendingToken))
        }
        tapped(plugin.activity.intent)
    }

    /** ...or brought it back. */
    override fun onNewIntent(intent: Intent) {
        tapped(intent)
    }

    /** Whether the app has its Firebase project, from google-services.json. */
    private fun configured(context: Context): Boolean =
        context.resources.getIdentifier("google_app_id", "string", context.packageName) != 0

    /** The app's push token, which the app's server sends pushes to. */
    private fun register(context: Context, reply: Reply) {
        if (!configured(context)) {
            reply.fail("NOT_CONFIGURED", NOT_CONFIGURED)
            return
        }
        val messaging = FirebaseMessaging.getInstance()
        messaging.isAutoInitEnabled = true
        messaging.token.addOnCompleteListener { task ->
            val token = if (task.isSuccessful) task.result else null
            if (token != null) {
                reply.answer(JSONObject().put("deviceToken", token))
            } else {
                reply.fail("PUSH_FAILED", "Firebase gave no push token: ${task.exception?.message}")
            }
        }
    }

    /** No more pushes: the token is deleted, and isn't made again until the app registers. */
    private fun unregister(context: Context, reply: Reply) {
        if (!configured(context)) {
            reply.answer()
            return
        }
        val messaging = FirebaseMessaging.getInstance()
        messaging.isAutoInitEnabled = false
        messaging.deleteToken().addOnCompleteListener { task ->
            if (task.isSuccessful) {
                reply.answer()
            } else {
                reply.fail("PUSH_FAILED", "Firebase kept the push token: ${task.exception?.message}")
            }
        }
    }

    /**
     * A push's notification, which the phone showed while the app was in the background, tapped:
     * the app opened with its data as the intent's extras. Sent once, as the app's other
     * notifications' taps are.
     */
    private fun tapped(intent: Intent?) {
        val extras = intent?.extras ?: return
        if (!extras.containsKey("google.message_id")) return
        val data = JSONObject()
        for (key in extras.keySet()) {
            if (key.startsWith("google.") || key.startsWith("gcm.") || key == "from" || key == "collapse_key") continue
            @Suppress("DEPRECATION")
            extras.get(key)?.let { data.put(key, it.toString()) }
        }
        intent.removeExtra("google.message_id")
        EventSink.send(PUSH_TAPPED, JSONObject().put("data", data))
    }
}

/**
 * Firebase's messages for the app: a new token, and pushes that arrive while it's open, which the
 * phone doesn't show by itself then, so this does. (In the background, the phone shows a push's
 * notification, and a tap on it opens the app: see [PushPlugin.onListening].)
 */
class PushMessagingService : FirebaseMessagingService() {
    override fun onNewToken(token: String) {
        super.onNewToken(token)
        if (EventSink.isListening) {
            EventSink.send(PUSH_TOKEN, JSONObject().put("token", token))
        } else {
            applicationContext
                .getSharedPreferences(PUSH_PREFS, Context.MODE_PRIVATE)
                .edit()
                .putString(PENDING_TOKEN, token)
                .apply()
        }
    }

    override fun onMessageReceived(message: RemoteMessage) {
        super.onMessageReceived(message)
        val data = JSONObject(message.data as Map<*, *>)
        val notification = message.notification
        val payload = JSONObject().put("data", data)
        notification?.title?.let { payload.put("title", it) }
        notification?.body?.let { payload.put("body", it) }
        EventSink.send(PUSH_RECEIVED, payload)

        if (notification != null) {
            // A push's notification has no id of the app's: a negative one, which Rust reads as none...
            val id = -1 - (System.currentTimeMillis() % Int.MAX_VALUE).toInt()
            Reminders(applicationContext).show(
                JSONObject()
                    .put("id", id)
                    .put("title", notification.title ?: "")
                    .put("body", notification.body ?: "")
                    .put("extra", data),
            )
        }
    }
}
