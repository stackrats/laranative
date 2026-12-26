package com.laranative.plugin.geolocation

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.location.Location
import android.location.LocationManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.core.content.ContextCompat
import androidx.core.location.LocationListenerCompat
import androidx.core.location.LocationManagerCompat
import androidx.core.location.LocationRequestCompat
import androidx.core.os.CancellationSignal
import com.laranative.bridge.NativeError
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import com.laranative.bridge.Reply
import com.laranative.bridge.answerLater
import org.json.JSONObject

private const val FINE = Manifest.permission.ACCESS_FINE_LOCATION
private const val COARSE = Manifest.permission.ACCESS_COARSE_LOCATION

/** The phone moved, while the app follows it: its `timestamp`, and its `coords`. */
private const val MOVED = "LaraNative\\Geolocation\\Moved"

/** How long a fix from GPS is worth more than a newer one from the network, in nanoseconds. */
private const val GPS_LASTS = 30_000_000_000

/** The longest between two positions, in milliseconds: a day. */
private const val MAX_INTERVAL = 86_400_000L

/**
 * Where the phone is, and where it goes while the app's open: `Geolocation.*`, with the system's
 * LocationManager.
 */
class GeolocationPlugin : NativePlugin {
    private lateinit var plugin: PluginContext

    /** The fixes under way, each ended by its time limit: ended now when the activity goes. */
    private val requests = mutableSetOf<Runnable>()
    private val handler = Handler(Looper.getMainLooper())

    /** How the app follows the phone, if it does: `Geolocation.Watch`'s parameters. On the main thread. */
    private var watch: JSONObject? = null

    /** ...and what hears where it goes, while the app's open. */
    private var following: LocationListenerCompat? = null

    override fun register(plugin: PluginContext) {
        this.plugin = plugin
        plugin.function("Geolocation.CheckPermissions") { permissions() }
        plugin.function("Geolocation.RequestPermissions") {
            if (!allowed()) plugin.ask(FINE, COARSE)
            permissions()
        }
        plugin.function("Geolocation.GetCurrentPosition") { parameters ->
            answerLater { reply -> plugin.onMain { current(plugin.context, parameters, reply) } }
        }
        plugin.function("Geolocation.Watch") { parameters ->
            plugin.onMain {
                unfollow()
                watch = null
                follow(parameters)
                watch = parameters
            }
            JSONObject()
        }
        plugin.function("Geolocation.StopWatching") {
            plugin.onMain {
                unfollow()
                watch = null
            }
            JSONObject()
        }
    }

    /** The owner's back: go on following the phone, unless they turned its location off meanwhile. */
    override fun onResume() {
        val parameters = watch ?: return
        if (following != null) return
        try {
            follow(parameters)
        } catch (_: NativeError) {
            // Tried again the next time they're back.
        }
    }

    override fun onPause() = unfollow()

    override fun onActivityEnded() {
        handler.post { requests.toList().forEach(Runnable::run) }
    }

    private fun allowed() = plugin.granted(FINE) || plugin.granted(COARSE)

    private fun permissions(): JSONObject = JSONObject()
        .put("location", if (plugin.granted(FINE)) "granted" else "denied")
        .put("coarseLocation", if (plugin.granted(COARSE)) "granted" else "denied")

    /** A fix, from the providers the app may use: a recent one, when `maximumAge` allows, or a new one. */
    @SuppressLint("MissingPermission")
    private fun current(context: Context, args: JSONObject, reply: Reply) {
        if (!allowed()) {
            reply.fail("PERMISSION_DENIED", "Location access is needed for this")
            return
        }
        val manager = context.getSystemService(LocationManager::class.java)
        if (manager == null) {
            reply.fail("POSITION_UNAVAILABLE", "Location services aren't available on this device")
            return
        }
        val fine = plugin.granted(FINE)
        val providers = buildList {
            if (fine && args.optBoolean("enableHighAccuracy", true)) add(LocationManager.GPS_PROVIDER)
            add(LocationManager.NETWORK_PROVIDER)
            if (fine && LocationManager.GPS_PROVIDER !in this) add(LocationManager.GPS_PROVIDER)
        }.filter { runCatching { manager.isProviderEnabled(it) }.getOrDefault(false) }
        val maxAge = args.optLong("maximumAge", 0)
        val cached = providers.mapNotNull { runCatching { manager.getLastKnownLocation(it) }.getOrNull() }
            .filter {
                maxAge > 0 && (SystemClock.elapsedRealtimeNanos() - it.elapsedRealtimeNanos) / 1_000_000 <= maxAge
            }
            .maxByOrNull { it.elapsedRealtimeNanos }
        if (cached != null) {
            reply.answer(json(cached))
            return
        }
        if (providers.isEmpty()) {
            reply.fail("LOCATION_DISABLED", "Turn on location services to use your current position")
            return
        }

        val main = ContextCompat.getMainExecutor(context)
        val cancellations = providers.map { CancellationSignal() }
        var pending = providers.size
        var finished = false
        lateinit var timeout: Runnable
        fun finish(location: Location?) {
            if (finished) return
            finished = true
            handler.removeCallbacks(timeout)
            requests.remove(timeout)
            cancellations.forEach { it.cancel() }
            if (location == null) {
                reply.fail("POSITION_UNAVAILABLE", "Couldn't get a location fix. You can try again outside.")
            } else {
                reply.answer(json(location))
            }
        }
        timeout = Runnable { finish(null) }
        requests.add(timeout)
        handler.postDelayed(timeout, args.optLong("timeout", 20_000).coerceIn(250, 60_000))
        providers.zip(cancellations).forEach { (provider, signal) ->
            try {
                LocationManagerCompat.getCurrentLocation(manager, provider, signal, main) { location ->
                    if (location != null) {
                        finish(location)
                    } else if (--pending == 0) {
                        finish(null)
                    }
                }
            } catch (_: IllegalArgumentException) {
                if (--pending == 0) finish(null)
            } catch (_: SecurityException) {
                if (--pending == 0) finish(null)
            }
        }
    }

    /**
     * Send [MOVED] each time the phone's gone `distance` metres, and no more often than every
     * `interval` milliseconds, until [unfollow].
     */
    @SuppressLint("MissingPermission")
    private fun follow(parameters: JSONObject) {
        if (!allowed()) throw NativeError("PERMISSION_DENIED", "Location access is needed for this")
        val manager = plugin.context.getSystemService(LocationManager::class.java)
            ?: throw NativeError("POSITION_UNAVAILABLE", "Location services aren't available on this device")
        val accurate = plugin.granted(FINE) && parameters.optBoolean("enableHighAccuracy", true)
        val enabled = { provider: String -> runCatching { manager.isProviderEnabled(provider) }.getOrDefault(false) }
        val fused = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && enabled(LocationManager.FUSED_PROVIDER)
        // Android 12's own mix of the two, or, before it, both: the network's says where the phone is
        // while GPS is still finding out, or indoors.
        val providers = when {
            fused -> listOf(LocationManager.FUSED_PROVIDER)
            accurate -> listOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER).filter(enabled)
            else -> listOf(LocationManager.NETWORK_PROVIDER).filter(enabled)
        }
        if (providers.isEmpty()) {
            throw NativeError("LOCATION_DISABLED", "Turn on location services to follow your position")
        }
        val request = LocationRequestCompat.Builder(parameters.optLong("interval", 1_000).coerceIn(0, MAX_INTERVAL))
            .setMinUpdateDistanceMeters(parameters.optDouble("distance", 0.0).toFloat().coerceAtLeast(0f))
            .setQuality(
                if (accurate) {
                    LocationRequestCompat.QUALITY_HIGH_ACCURACY
                } else {
                    LocationRequestCompat.QUALITY_BALANCED_POWER_ACCURACY
                },
            )
            .build()
        var gps: Location? = null
        val listener = LocationListenerCompat { location ->
            if (location.provider == LocationManager.GPS_PROVIDER) gps = location
            val better = gps
            val rough = better != null && location.provider == LocationManager.NETWORK_PROVIDER &&
                location.elapsedRealtimeNanos - better.elapsedRealtimeNanos < GPS_LASTS
            if (!rough) plugin.send(MOVED, json(location))
        }
        following = listener
        for (provider in providers) {
            try {
                LocationManagerCompat.requestLocationUpdates(
                    manager,
                    provider,
                    request,
                    listener,
                    Looper.getMainLooper(),
                )
            } catch (_: IllegalArgumentException) {
                // No such provider on this phone, after all: the other goes on.
            }
        }
    }

    /** Stop following the phone, until [follow]. */
    private fun unfollow() {
        val listener = following ?: return
        following = null
        val manager = plugin.context.getSystemService(LocationManager::class.java) ?: return
        LocationManagerCompat.removeUpdates(manager, listener)
    }

    private fun json(location: Location): JSONObject {
        val coords = JSONObject()
            .put("latitude", location.latitude)
            .put("longitude", location.longitude)
            .put("accuracy", location.accuracy.toDouble())
            .put("altitude", if (location.hasAltitude()) location.altitude else JSONObject.NULL)
            .put("speed", if (location.hasSpeed()) location.speed.toDouble() else JSONObject.NULL)
            .put("heading", if (location.hasBearing()) location.bearing.toDouble() else JSONObject.NULL)
        return JSONObject().put("timestamp", location.time).put("coords", coords)
    }
}
