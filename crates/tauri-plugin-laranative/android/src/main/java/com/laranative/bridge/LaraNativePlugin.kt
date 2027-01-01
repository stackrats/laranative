package com.laranative.bridge

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.util.Log
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.view.WindowCompat
import androidx.fragment.app.FragmentActivity
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.laranative.bridge.screens.NativeScreens
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.Executors

@InvokeArg
class ListenArgs {
    lateinit var channel: Channel
}

/**
 * Runs bridge functions for Rust. Rust calls `call` with a function's name and parameters, and
 * `listen` once with a channel that events go back through.
 */
@TauriPlugin(
    permissions = [
        Permission(strings = ["android.permission.ACCESS_LOCAL_NETWORK"], alias = "localNetwork"),
    ],
)
class LaraNativePlugin(activity: Activity) : Plugin(activity) {
    @Volatile
    private var activity = activity

    init {
        Https.start(activity)
        // The functions every app has, and the plugins', which register theirs (NativePlugin)...
        (activity as? FragmentActivity)?.let {
            registerNativeFunctions(it)
            NativePlugins.start(it)
        } ?: Log.e(TAG, "The activity isn't a FragmentActivity, so no bridge functions are registered")
    }

    /** The app's web view, to read what each page asks of the system bars. */
    private var webView: WebView? = null

    /** Native screens, drawn over the web view while the page holds one. */
    private val screens by lazy { NativeScreens(activity) { webView } }

    override fun load(webView: WebView) {
        super.load(webView)
        this.webView = webView
        // A page that finished before the plugin had its webview, as on a slow phone's cold start,
        // missed its `viewPage`: it gets its native screen now...
        webView.post { if (webView.progress == 100 && webView.url != null) screens.matchPage() }
    }

    /**
     * A change Android restarts the activity for, such as a new font size, gives the app a new web
     * view, at its first page. Tauri doesn't load plugins into that one, but tells them of the pages
     * it opens: it goes back to the page the last one showed, with the native screens over it.
     */
    override fun onWebViewHistoryChanged(webView: WebView) {
        val last = this.webView ?: return
        if (webView !== last) {
            this.webView = webView
            (webView.context as? AppCompatActivity)?.let {
                follow(it)
                webBack.remove()
                it.onBackPressedDispatcher.addCallback(it, webBack)
            }
            screens.reattach(activity, last.url)
            last.destroy()
        } else {
            screens.pageOpened()
        }
        webBack.isEnabled = webView.canGoBack()
    }

    /**
     * Goes back in the new web view. Tauri's own goes back in the first, and only its activity has it.
     * Screens that take the back button are added after it, so they come first.
     */
    private val webBack = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() {
            webView?.goBack()
        }
    }

    /** Work with `activity` from now on, if it's the app's own, restarted. */
    private fun follow(activity: AppCompatActivity) {
        if (this.activity === activity || this.activity.javaClass != activity.javaClass) return
        this.activity = activity
        registerNativeFunctions(activity)
        // With a web view, the screens wait for the new one, which takes the whole window...
        if (webView == null) screens.reattach(activity)
        NativePlugins.activityChanged(activity)
    }

    /**
     * Light or dark icons in the status and navigation bars, as the page asks with its
     * `color-scheme` or `theme-color` meta tag; without either, as the system's theme. Rust calls
     * it as each page loads.
     */
    @Command
    fun matchSystemBars(invoke: Invoke) {
        activity.runOnUiThread {
            val webView = webView ?: return@runOnUiThread invoke.resolve()
            webView.evaluateJavascript(PAGE_SCHEME_SCRIPT) { result ->
                val dark = when (result?.trim('"')) {
                    "dark" -> true

                    "light" -> false

                    else -> (activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
                        Configuration.UI_MODE_NIGHT_YES
                }
                WindowCompat.getInsetsController(activity.window, activity.window.decorView).apply {
                    isAppearanceLightStatusBars = !dark
                    isAppearanceLightNavigationBars = !dark
                }
                invoke.resolve()
            }
        }
    }

    /** A page loaded: show the native screen it holds, or the page itself. Rust calls it as each page loads. */
    @Command
    fun viewPage(invoke: Invoke) {
        activity.runOnUiThread {
            screens.matchPage()
            invoke.resolve()
        }
    }

    @Command
    fun viewConnection(invoke: Invoke) {
        val status = invoke.getArgs()
        activity.runOnUiThread {
            invoke.resolve(JSObject().put("visible", screens.connectionChanged(status)))
        }
    }

    /** The app's answer to a tap on a native screen: a screen to show. */
    @Command
    fun viewShow(invoke: Invoke) {
        val args = invoke.getArgs()
        val screen = JSONObject((args.optJSONObject("screen") ?: JSONObject()).toString())
        activity.runOnUiThread {
            if (screens.isCurrent(args.optString("from"), args.optInt("request"))) {
                screens.show(
                    screen,
                    args.optString("url", "/"),
                    args.optString("navigation", "push"),
                    args.optString("from"),
                    args.optBoolean("refresh_parent"),
                    args.optString("section"),
                )
            }
            invoke.resolve()
        }
    }

    /** The app's answer to a tap on a native screen: its form's fields didn't validate. */
    @Command
    fun viewErrors(invoke: Invoke) {
        val args = invoke.getArgs()
        val message = if (args.isNull("message")) null else args.optString("message")
        activity.runOnUiThread {
            if (screens.isCurrent(args.optString("screen"), args.optInt("request"))) {
                screens.errors(args.optString("screen"), message, args.optJSONObject("errors") ?: JSONObject())
            }
            invoke.resolve()
        }
    }

    /**
     * The app's answer to a tap on a native screen: it failed, with the app's message or none (and
     * its HTTP status), from no screen when the request came from none, such as for the first.
     */
    @Command
    fun viewFailed(invoke: Invoke) {
        val args = invoke.getArgs()
        activity.runOnUiThread {
            if (screens.isCurrent(args.optString("screen"), args.optInt("request"))) {
                screens.failed(
                    if (args.isNull("screen")) null else args.optString("screen"),
                    if (args.isNull("message")) null else args.optString("message"),
                    args.optInt("status"),
                    args.optString("url", "/"),
                )
            }
            invoke.resolve()
        }
    }

    /** The app's answer to a tap on a native screen: a page, or a website. */
    @Command
    fun viewWeb(invoke: Invoke) {
        val args = invoke.getArgs()
        activity.runOnUiThread {
            if (screens.isCurrent(args.optString("screen"), args.optInt("request"))) {
                screens.web(args.optString("screen"), args.optString("url"))
            }
            invoke.resolve()
        }
    }

    /** The app's listeners have handled a native event: native screens that reload on it do. */
    @Command
    fun viewEvent(invoke: Invoke) {
        val name = invoke.getArgs().optString("event")
        activity.runOnUiThread {
            screens.event(name)
            invoke.resolve()
        }
    }

    /** The app's answer to a tap on a native screen: done, with nothing to show. */
    @Command
    fun viewIdle(invoke: Invoke) {
        val args = invoke.getArgs()
        activity.runOnUiThread {
            if (screens.isCurrent(args.optString("screen"), args.optInt("request"))) {
                screens.idle(args.optString("screen"))
            }
            invoke.resolve()
        }
    }

    /**
     * A bridge function, LaraNative's own or a plugin's, by its `name`, with its `parameters`: its
     * answer, or its error's message and code. Every function Rust calls comes this way. Each runs on
     * a thread of its own, so it may wait (for the owner to answer a permission prompt, or to finish
     * with a picker) without holding up Rust's.
     */
    @Command
    fun call(invoke: Invoke) {
        val args = invoke.getArgs()
        val name = args.optString("name")
        val function = NativeFunctions[name]
            ?: return invoke.reject("There's no bridge function `$name` on Android", "FUNCTION_NOT_FOUND")
        val parameters = args.optJSONObject("parameters") ?: JSONObject()

        calls.execute {
            try {
                when (val answer = function.call(parameters)) {
                    is JSONArray -> invoke.resolveObject(plain(answer))
                    else -> invoke.resolve(JSObject(answer.toString()))
                }
            } catch (error: NativeError) {
                invoke.reject(error.message, error.code)
            } catch (error: Exception) {
                Log.e(TAG, "$name failed", error)
                invoke.reject("Unexpected error: ${error.message}", "UNKNOWN_ERROR")
            }
        }
    }

    /**
     * Whether the app may reach devices on the local network, such as a dev server on the same
     * Wi-Fi, asking the person when the system hasn't decided yet.
     *
     * Android 17 blocks an app's local network traffic, silently, until it holds
     * ACCESS_LOCAL_NETWORK, and some phones (OPPO's ColorOS, for one) apply that before Android
     * 17. So this asks whenever the system defines the permission, whatever its version. Settings
     * shows it as "Nearby devices". The app must declare the permission in its manifest.
     */
    @Command
    fun localNetworkAccess(invoke: Invoke) {
        if (!systemDefines(LOCAL_NETWORK_PERMISSION) || getPermissionState("localNetwork") == PermissionState.GRANTED) {
            invoke.resolve(JSObject().put("granted", true))
            return
        }

        requestPermissionForAlias("localNetwork", invoke, "localNetworkAnswered")
    }

    @PermissionCallback
    private fun localNetworkAnswered(invoke: Invoke) {
        invoke.resolve(JSObject().put("granted", getPermissionState("localNetwork") == PermissionState.GRANTED))
    }

    private fun systemDefines(permission: String): Boolean = try {
        activity.packageManager.getPermissionInfo(permission, 0)
        true
    } catch (error: PackageManager.NameNotFoundException) {
        false
    }

    @Command
    fun listen(invoke: Invoke) {
        EventSink.attach(invoke.parseArgs(ListenArgs::class.java).channel)
        NetworkWatcher.start(activity)
        activity.runOnUiThread {
            AppWatcher.start()
            // What plugins kept for when Rust listens, such as the notification tap that opened the app...
            NativePlugins.listening()
            // With no web view (`--native-only`), the deep-link plugin never starts, as it starts
            // with the web view: the link that opened the app comes this way instead...
            if (webView == null) forwardLink(activity.intent)
        }
        invoke.resolve()
    }

    /** A link that opened the app, for Rust to open as the deep-link plugin's links open. */
    private fun forwardLink(intent: Intent?) {
        val url = intent?.takeIf { it.action == Intent.ACTION_VIEW }?.data?.toString() ?: return
        EventSink.send(LINK_OPENED, JSONObject().put("url", url).toString())
    }

    override fun onNewIntent(intent: Intent) {
        NativePlugins.newIntent(intent)
        // ...and the links that arrive while it runs.
        if (webView == null) forwardLink(intent)
    }

    override fun onResume(activity: AppCompatActivity) {
        follow(activity)
        SystemUi.keepPrivate(activity.window)
        NativePlugins.resumed()
    }

    override fun onPause(activity: AppCompatActivity) {
        NativeAudio.stop()
        NativePlugins.paused()
    }

    override fun onDestroy(activity: AppCompatActivity) {
        if (activity !== this.activity) return
        NativeAudio.stop()
        NativePlugins.activityEnded()
    }

    companion object {
        private const val TAG = "NativeBridge"

        /** The threads bridge functions run on: as many as there are calls under way. */
        private val calls = Executors.newCachedThreadPool()
        private const val LOCAL_NETWORK_PERMISSION = "android.permission.ACCESS_LOCAL_NETWORK"

        /**
         * Whether the page is dark or light, by its meta tags: "dark", "light", or "" when it doesn't
         * say. The same script runs on iOS.
         */
        private val PAGE_SCHEME_SCRIPT = """
            (() => {
              const meta = (name) =>
                (document.querySelector(`meta[name="${'$'}{name}"]`)?.content || '').trim().toLowerCase();
              const schemes = meta('color-scheme')
                .split(/[\s,]+/)
                .filter((word) => word === 'dark' || word === 'light');
              if (schemes.length === 1) return schemes[0];
              const color = meta('theme-color');
              if (!color) return '';
              const probe = document.createElement('i');
              probe.style.color = color;
              document.documentElement.appendChild(probe);
              const channels = (getComputedStyle(probe).color.match(/[\d.]+/g) || []).map(Number);
              probe.remove();
              if (channels.length < 3) return '';
              const [red, green, blue] = channels;
              return 0.299 * red + 0.587 * green + 0.114 * blue < 128 ? 'dark' : 'light';
            })()
        """.trimIndent()
    }
}

/** A link that opened the app, sent to Rust in a build with no web view: its `url`. */
const val LINK_OPENED = "LaraNative\\Links\\Opened"

/** [array] as lists and maps, which Tauri writes as JSON. */
private fun plain(array: JSONArray): List<Any?> = (0 until array.length()).map { plain(array.opt(it)) }

private fun plain(value: Any?): Any? = when (value) {
    is JSONArray -> plain(value)
    is JSONObject -> value.keys().asSequence().associateWith { plain(value.opt(it)) }
    JSONObject.NULL -> null
    else -> value
}
