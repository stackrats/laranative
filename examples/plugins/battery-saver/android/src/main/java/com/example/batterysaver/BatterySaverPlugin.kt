package com.example.batterysaver

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.PowerManager
import androidx.core.content.ContextCompat
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import org.json.JSONObject

/** The phone started or stopped saving its battery: `{on}`. */
private const val CHANGED = "BatterySaver\\Changed"

/**
 * Whether the phone is saving its battery (Battery Saver): `BatterySaver.Status`, and [CHANGED]
 * when that changes. Its library's `META-INF/services/com.laranative.bridge.NativePlugin` names
 * this class, so the bridge finds it.
 */
class BatterySaverPlugin : NativePlugin {
    override fun register(plugin: PluginContext) {
        val context = plugin.context
        val power = context.getSystemService(PowerManager::class.java)
        plugin.function("BatterySaver.Status") { JSONObject().put("on", power.isPowerSaveMode) }

        // ...and the event, as the phone starts or stops saving.
        val changed = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                plugin.send(CHANGED, JSONObject().put("on", power.isPowerSaveMode))
            }
        }
        ContextCompat.registerReceiver(
            context,
            changed,
            IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
    }
}
