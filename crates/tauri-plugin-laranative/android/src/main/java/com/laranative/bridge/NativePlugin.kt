package com.laranative.bridge

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.util.Log
import android.view.View
import androidx.activity.result.contract.ActivityResultContract
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import app.tauri.plugin.Channel
import app.tauri.plugin.JSObject
import com.laranative.bridge.functions.allows
import com.laranative.bridge.functions.asks
import com.laranative.bridge.functions.granted
import com.laranative.bridge.functions.launch
import org.json.JSONObject
import java.util.ServiceConfigurationError
import java.util.ServiceLoader
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * A plugin: native code an app includes only when it uses it, LaraNative's own (the scanner,
 * notifications, maps...) or anyone else's. Each is an Android library of its own, in a crate of
 * its own, `laranative-plugin-<name>`, which the app's `native/Cargo.toml` depends on: Tauri's
 * build includes the library in the app's, and the bridge finds the plugin as the app starts,
 * through the library's `src/main/resources/META-INF/services/com.laranative.bridge.NativePlugin`,
 * which names its class. The bridge makes one, with its constructor that takes nothing, and it
 * registers its functions; take the library out, and the plugin's gone, with nothing left that
 * names it.
 *
 * ```kotlin
 * class BatterySaverPlugin : NativePlugin {
 *     override fun register(plugin: PluginContext) {
 *         plugin.function("BatterySaver.Status") { JSONObject().put("on", saving(plugin.context)) }
 *     }
 * }
 * ```
 *
 * Its functions are called by name, as LaraNative's own are, from Rust (`laranative::call`) and Go
 * (`laranative.Call`), each on a thread of its own. The rest has defaults that do nothing.
 *
 * What it registers is its own: a function or a part of native screens that's LaraNative's, or
 * registered by a plugin that came before it, is left out, and the log says whose it is. The
 * bridge registers plugins in order of their names (from the app's manifest, which `laranative`
 * writes; its class's name otherwise), as iOS does, so the same one wins on both.
 */
interface NativePlugin {
    /** Register the plugin's functions, and any parts of native screens it draws. Called once, as the app starts. */
    fun register(plugin: PluginContext)

    /**
     * Rust listens for events now, or the app's activity was replaced while it did: send what came
     * before, such as the notification tap in the activity's intent that opened the app.
     */
    fun onListening() {}

    /** The app's activity has a new intent, such as a notification tapped while the app was open. */
    fun onNewIntent(intent: Intent) {}

    fun onResume() {}

    fun onPause() {}

    /** The activity the plugin works with is going, or replaced: end what's under way on it, such as a scan. */
    fun onActivityEnded() {}
}

/** What a plugin works with: the app, its activity, and the bridge's registry, events and prompts. */
class PluginContext internal constructor(
    /** The plugin's name, as `laranative plugin add` has it, such as `battery-saver`. */
    val name: String,
) {
    /** The app's activity, now: it can change while the app runs, so don't keep it. */
    val activity: FragmentActivity get() = NativePlugins.activity

    /** The app itself, which outlives its activities. */
    val context: Context get() = NativePlugins.activity.applicationContext

    /**
     * Register [function] as the bridge function [name], such as `BatterySaver.Status`: false, and
     * left out, when it's LaraNative's or another plugin's.
     */
    fun function(name: String, function: NativeFunction): Boolean = NativeFunctions.register(name, this.name, function)

    /** Draw native screens' nodes of [type], such as `map`, with [component]: false when they're another's. */
    fun component(type: String, component: NativeComponent): Boolean = NativeComponents.register(type, name, component)

    /** Send the event [event] with [payload], to the app's listeners. */
    fun send(event: String, payload: JSONObject) = EventSink.send(event, payload)

    /** Run [block] on the main thread and wait for it, as a function, off it, must for the screen. */
    fun <T> onMain(block: () -> T): T = com.laranative.bridge.functions.onMain(block)

    /** Whether the app has [permission]. */
    fun granted(permission: String): Boolean = context.granted(permission)

    /**
     * Whether the app may use [permission], asking the owner first when it hasn't been asked. Waits
     * for the answer, so call it from a function, off the main thread.
     */
    fun allows(permission: String): Boolean = activity.allows(permission)

    /** [permissions], asked together as [allows] asks one: each, and whether it's granted. */
    fun ask(vararg permissions: String): Map<String, Boolean> = activity.asks(permissions.toList())

    /** Start what [contract] makes of [input], such as another app's screen, and hear its result once. On the main thread. */
    fun <I, O> launch(contract: ActivityResultContract<I, O>, input: I, done: (O) -> Unit) =
        activity.launch(contract, input, done)
}

/**
 * Answer a call from a callback, as an Android library's answers come: [start] gets a [Reply] to
 * answer once, from any thread, and the call waits for it. A function runs on a thread of its own,
 * so waiting holds up nothing else; a reply that never comes ends the call after 15 minutes.
 */
fun answerLater(start: (Reply) -> Unit): Any {
    val reply = Reply()
    start(reply)
    return reply.await()
}

/** A call's answer, which a callback gives: the first counts. */
class Reply internal constructor() {
    private val answers = LinkedBlockingQueue<Result<Any>>(1)

    /** Answer with [value]: a JSONObject, or a JSONArray. */
    fun answer(value: Any = JSONObject()) {
        answers.offer(Result.success(value))
    }

    /** Fail, with the [code] and [message] Rust gets. */
    fun fail(code: String, message: String) {
        answers.offer(Result.failure(NativeError(code, message)))
    }

    internal fun await(): Any = (
        answers.poll(15, TimeUnit.MINUTES)
            ?: Result.failure(NativeError("TIMEOUT", "The phone didn't answer in time"))
        ).getOrThrow()
}

/**
 * A part of native screens that a plugin draws, such as a map: the screen JSON's nodes of its type,
 * as a view of its own. The bridge sizes it, rounds its corners, and keeps it while its node is on
 * screen.
 */
interface NativeComponent {
    /** How tall it is: a [ComponentSize.Height], or a [ComponentSize.Aspect] of its width. */
    fun size(node: JSONObject): ComponentSize

    /** The view for [node], made once for its place on the screen. */
    fun create(scope: ComponentScope, node: JSONObject): View

    /** [node] is shown again, perhaps changed: show what it says now. */
    fun update(view: View, node: JSONObject, scope: ComponentScope) {}

    /** The view leaves the screen: let go of what it holds, such as a player. */
    fun dispose(view: View) {}
}

/** How tall a plugin's part of a screen is. */
sealed class ComponentSize {
    /** So many density-independent pixels. */
    data class Height(val dp: Double) : ComponentSize()

    /** Its width over its height, such as 16/9. */
    data class Aspect(val ratio: Double) : ComponentSize()
}

/** Where a plugin's part of a screen is: its context, the screen's lifecycle, and its node's taps. */
class ComponentScope(val context: Context, val lifecycle: Lifecycle, private val perform: (JSONObject) -> Unit) {
    /** Do what a node's `on` says, as a tap on one of LaraNative's own does. */
    fun perform(action: JSONObject) = perform.invoke(action)
}

/** The parts of native screens that plugins draw, by node type: each the first plugin's to register it. */
object NativeComponents {
    private val components = Registry<NativeComponent>("component")

    internal fun register(type: String, owner: String, component: NativeComponent) =
        components.register(type, owner, component)

    operator fun get(type: String): NativeComponent? = components[type]
}

/** The app's plugins, as the bridge finds them, and what they hear of the app's life. */
internal object NativePlugins {
    private const val TAG = "NativeBridge"

    @Volatile
    lateinit var activity: FragmentActivity
        private set

    private var plugins: List<NativePlugin>? = null

    /**
     * Find the app's plugins, and register them in order of their names, once: the bridge has
     * started, with [activity], and LaraNative's own functions are registered.
     */
    fun start(activity: FragmentActivity) = synchronized(this) {
        this.activity = activity
        if (plugins != null) return@synchronized
        val loaded = mutableListOf<NativePlugin>()
        val loader = ServiceLoader.load(NativePlugin::class.java, NativePlugin::class.java.classLoader).iterator()
        while (true) {
            try {
                if (!loader.hasNext()) break
                loaded.add(loader.next())
            } catch (error: ServiceConfigurationError) {
                Log.e(TAG, "A plugin couldn't start", error)
            }
        }
        val names = names(activity)
        val named = loaded.map { (names[it.javaClass.name] ?: it.javaClass.name) to it }.sortedBy { it.first }
        val found = mutableListOf<NativePlugin>()
        for ((name, plugin) in named) {
            try {
                plugin.register(PluginContext(name))
                found.add(plugin)
            } catch (error: Exception) {
                Log.e(TAG, "The plugin $name couldn't register", error)
            }
        }
        Log.d(TAG, "Plugins: ${named.joinToString { it.first }.ifEmpty { "none" }}")
        plugins = found
    }

    /**
     * Which plugin each `NativePlugin` class is, by its class's name, as `laranative` writes it in
     * the app's manifest (`name:class,name:class`): none for an app built otherwise.
     */
    private fun names(activity: FragmentActivity): Map<String, String> = try {
        @Suppress("DEPRECATION")
        val info = activity.packageManager.getApplicationInfo(activity.packageName, PackageManager.GET_META_DATA)
        info.metaData?.getString(PLUGIN_NAMES).orEmpty().split(',').mapNotNull { entry ->
            val (name, type) = entry.split(':', limit = 2).takeIf { it.size == 2 } ?: return@mapNotNull null
            type.trim() to name.trim()
        }.toMap()
    } catch (error: Exception) {
        Log.w(TAG, "The app's plugins' names couldn't be read", error)
        emptyMap()
    }

    /** The `<meta-data>` with the app's plugins' names. */
    private const val PLUGIN_NAMES = "com.laranative.bridge.plugins"

    /** The app's activity is a new one: what's under way on the old one ends. */
    fun activityChanged(activity: FragmentActivity) {
        each { it.onActivityEnded() }
        this.activity = activity
        if (EventSink.channel != null) listening()
    }

    fun listening() = each { it.onListening() }

    fun newIntent(intent: Intent) = each { it.onNewIntent(intent) }

    fun resumed() = each { it.onResume() }

    fun paused() = each { it.onPause() }

    fun activityEnded() = each { it.onActivityEnded() }

    private fun each(hook: (NativePlugin) -> Unit) {
        for (plugin in plugins.orEmpty()) {
            try {
                hook(plugin)
            } catch (error: Exception) {
                Log.e(TAG, "${plugin.javaClass.name} failed", error)
            }
        }
    }
}

/** Where events go: the channel Rust listens on. Plugins' services, which have no [PluginContext], send theirs here. */
object EventSink {
    private const val MAX_PENDING = 64
    private val lock = Any()
    private val pending = ArrayDeque<JSObject>()

    @Volatile
    internal var channel: Channel? = null
        private set

    /** Whether Rust is currently listening for events. */
    val isListening: Boolean get() = channel != null

    internal fun attach(channel: Channel) {
        val replay: List<JSObject>
        synchronized(lock) {
            this.channel = channel
            replay = pending.toList()
            pending.clear()
        }
        replay.forEach { channel.send(it) }
    }

    fun send(event: String, payload: JSONObject) = send(event, payload.toString())

    fun send(event: String, payloadJson: String) {
        val payload = try {
            JSONObject(payloadJson)
        } catch (error: Exception) {
            JSONObject().put("value", payloadJson)
        }
        val message = JSObject().put("event", event).put("payload", payload)
        val target = synchronized(lock) {
            val current = channel
            if (current == null) {
                if (pending.size >= MAX_PENDING) pending.removeFirst()
                pending.addLast(message)
            }
            current
        }
        target?.send(message)
    }
}
