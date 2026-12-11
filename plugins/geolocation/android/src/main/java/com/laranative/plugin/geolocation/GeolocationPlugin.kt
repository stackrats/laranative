package com.laranative.plugin.geolocation

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.location.Location
import android.location.LocationManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.core.content.ContextCompat
import androidx.core.location.LocationManagerCompat
import androidx.core.os.CancellationSignal
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import com.laranative.bridge.Reply
import com.laranative.bridge.answerLater
import org.json.JSONObject

private const val FINE = Manifest.permission.ACCESS_FINE_LOCATION
private const val COARSE = Manifest.permission.ACCESS_COARSE_LOCATION

/** Where the phone is: `Geolocation.*`, with the system's LocationManager. */
class GeolocationPlugin : NativePlugin {
    private lateinit var plugin: PluginContext

    /** The fixes under way, each ended by its time limit: ended now when the activity goes. */
    private val requests = mutableSetOf<Runnable>()
    private val handler = Handler(Looper.getMainLooper())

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
    }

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
