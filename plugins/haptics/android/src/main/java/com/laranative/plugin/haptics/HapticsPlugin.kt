package com.laranative.plugin.haptics

import android.content.Context
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import org.json.JSONObject

/**
 * Taps and buzzes, through the phone's vibrator: `Haptics.*`. The patterns are Tauri's haptics
 * plugin's (MIT or Apache 2.0), which LaraNative used before it had its own.
 */
class HapticsPlugin : NativePlugin {
    private class Pattern(val timings: LongArray, val amplitudes: IntArray)

    private var vibrator: Vibrator? = null

    override fun register(plugin: PluginContext) {
        vibrator = vibrator(plugin.context)
        plugin.function("Haptics.Impact") { impact(it) }
        plugin.function("Haptics.Notification") { notification(it) }
        plugin.function("Haptics.Selection") { play(Pattern(longArrayOf(0, 50), intArrayOf(0, 30))) }
        plugin.function("Haptics.Vibrate") { vibrate(it) }
    }

    /** A tap: `style` light, medium, heavy, soft or rigid. */
    private fun impact(parameters: JSONObject) = play(
        when (parameters.optString("style", "medium")) {
            "light", "soft" -> Pattern(longArrayOf(0, 50), intArrayOf(0, 30))
            "heavy" -> Pattern(longArrayOf(0, 60), intArrayOf(0, 70))
            else -> Pattern(longArrayOf(0, 43), intArrayOf(0, 50))
        },
    )

    /** How something went: `type` success, warning or error. */
    private fun notification(parameters: JSONObject) = play(
        when (parameters.optString("type", "success")) {
            "warning" -> Pattern(longArrayOf(0, 40, 120, 60), intArrayOf(0, 40, 0, 60))
            "error" -> Pattern(longArrayOf(0, 60, 100, 40, 80, 50), intArrayOf(0, 50, 0, 40, 0, 50))
            else -> Pattern(longArrayOf(0, 40, 100, 40), intArrayOf(0, 50, 0, 60))
        },
    )

    /** A buzz `duration` milliseconds long. */
    private fun vibrate(parameters: JSONObject): JSONObject {
        val duration = parameters.optLong("duration", 300).coerceIn(1, 5_000)
        vibrator?.vibrate(VibrationEffect.createOneShot(duration, VibrationEffect.DEFAULT_AMPLITUDE))
        return JSONObject()
    }

    private fun play(pattern: Pattern): JSONObject {
        val vibrator = vibrator ?: return JSONObject()
        if (vibrator.hasAmplitudeControl()) {
            vibrator.vibrate(VibrationEffect.createWaveform(pattern.timings, pattern.amplitudes, -1))
        } else {
            vibrator.vibrate(VibrationEffect.createWaveform(pattern.timings, -1))
        }
        return JSONObject()
    }

    private fun vibrator(context: Context): Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        (context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
    }
}
