package com.laranative.bridge.functions

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import org.json.JSONObject

/** `Network.Status`: whether the phone is online, and how. Needs no screen, so background work may ask. */
internal class Network(context: Context) {
    private val context = context.applicationContext

    /**
     * The phone's connection now: `connected`; its `type`, `wifi`, `cellular`, `ethernet` or
     * `unknown`; whether data costs (`isExpensive`, a metered network); and whether the owner asked
     * to save data (`isConstrained`, Data Saver).
     */
    fun status(): JSONObject {
        val manager = context.getSystemService(ConnectivityManager::class.java)
        val capabilities = manager?.let { it.getNetworkCapabilities(it.activeNetwork) }
            ?.takeIf { it.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) }
        return JSONObject()
            .put("connected", capabilities != null)
            .put("type", capabilities?.let(::connectionType) ?: "unknown")
            .put(
                "isExpensive",
                capabilities?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == false,
            )
            .put(
                "isConstrained",
                manager?.restrictBackgroundStatus == ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED,
            )
    }
}

/** How a network reaches the internet: `wifi`, `cellular`, `ethernet` or `unknown`. */
internal fun connectionType(capabilities: NetworkCapabilities): String = when {
    capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
    capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "cellular"
    capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "ethernet"
    else -> "unknown"
}
