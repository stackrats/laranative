package com.laranative.bridge

import android.util.Log
import org.json.JSONObject
import java.util.concurrent.ConcurrentHashMap

/**
 * A bridge function, such as `Dialog.Alert`: what Laravel calls by name, LaraNative's own and
 * plugins' alike ([NativePlugin]). It gets the call's parameters and answers with JSON. What
 * happens later, such as a photo taken, comes back as an event, through [EventSink].
 *
 * Calls run off the main thread, one thread each, so a function may wait: for the main thread,
 * for the owner to answer a permission prompt, or for a library's callback ([answerLater]).
 */
fun interface NativeFunction {
    /** Do what's asked, and answer: a JSONObject, or a JSONArray. Throws [NativeError] when it can't. */
    fun call(parameters: JSONObject): Any
}

/** Why a bridge function couldn't do what it was asked: Rust gets the [code] and the message. */
class NativeError(val code: String, override val message: String) : Exception(message) {
    companion object {
        /** A parameter the call must have is missing, or isn't what the function takes. */
        fun invalid(message: String) = NativeError("INVALID_PARAMETERS", message)
    }
}

/** The bridge functions the app has, by name: LaraNative's own, and its plugins'. */
object NativeFunctions {
    private val functions = Registry<NativeFunction>("function")

    /** Register [function] as [name], for [owner], as [Registry.register] does. */
    internal fun register(name: String, owner: String, function: NativeFunction) =
        functions.register(name, owner, function)

    operator fun get(name: String): NativeFunction? = functions[name]
}

/** Who registers LaraNative's own functions: plugins register theirs under their own names. */
internal const val LARANATIVE = "LaraNative"

/**
 * Names, each with what its owner registered: LaraNative, or a plugin, by its name. A name is its
 * first owner's: LaraNative's own come first, then each plugin's, in order of the plugins' names, as
 * on iOS. Another owner's registration of a name that's taken is left out, and logged with both, so
 * which one runs never depends on how plugins happened to load. The owner may register its own name
 * again, as LaraNative's own are with a new activity.
 */
internal class Registry<T : Any>(private val what: String) {
    private class Registered<T>(val owner: String, val value: T)

    private val registered = ConcurrentHashMap<String, Registered<T>>()

    /** Register [value] as [name] for [owner]: whether it's kept. */
    fun register(name: String, owner: String, value: T): Boolean {
        var taken: String? = null
        registered.compute(name) { _, existing ->
            if (existing == null || existing.owner == owner) {
                Registered(owner, value)
            } else {
                taken = existing.owner
                existing
            }
        }
        taken?.let {
            Log.e("NativeBridge", "The $what `$name` is $it's, so $owner's is left out: they can't both have it")
        }
        return taken == null
    }

    operator fun get(name: String): T? = registered[name]?.value
}

/** The string at [key]: null when it's missing, or JSON's null. */
fun JSONObject.string(key: String): String? = if (isNull(key)) null else optString(key)

/** The string at [key], which the call must have, and not empty. */
fun JSONObject.required(key: String): String =
    string(key)?.takeIf { it.isNotEmpty() } ?: throw NativeError.invalid("$key is required")

/** The whole number at [key]: null when it's missing, or JSON's null. */
fun JSONObject.integer(key: String): Int? = if (isNull(key)) null else (opt(key) as? Number)?.toInt()
