package com.laranative.bridge

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.util.Log
import com.laranative.bridge.functions.connectionType
import org.json.JSONObject

/**
 * Tells the app when the phone goes online or offline, as the native event
 * `LaraNative\Network\Changed` with `{connected, type}`, so work waiting on the network, such as
 * an outbox, can go as soon as it's back instead of at its next retry.
 */
object NetworkWatcher {
    const val CHANGED = "LaraNative\\Network\\Changed"

    private var watching = false

    /** What the app was told last, to tell it only of changes. */
    private var told: Pair<Boolean, String>? = null

    @Synchronized
    fun start(context: Context) {
        if (watching) return
        val manager = context.applicationContext.getSystemService(ConnectivityManager::class.java) ?: return
        try {
            manager.registerDefaultNetworkCallback(
                object : ConnectivityManager.NetworkCallback() {
                    override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
                        val connected = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                        tell(connected, if (connected) connectionType(capabilities) else "none")
                    }

                    override fun onLost(network: Network) {
                        tell(false, "none")
                    }
                },
            )
            watching = true
        } catch (error: RuntimeException) {
            Log.w("NativeBridge", "Can't watch the network", error)
        }
    }

    @Synchronized
    private fun tell(connected: Boolean, type: String) {
        if (told == connected to type) return
        told = connected to type
        EventSink.send(CHANGED, JSONObject().put("connected", connected).put("type", type).toString())
    }
}
