package com.laranative.bridge.functions

import android.annotation.SuppressLint
import android.content.Context
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.os.BatteryManager
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.Settings
import android.webkit.WebView
import com.laranative.bridge.NativeError
import org.json.JSONObject

/**
 * `Device.*`: what the phone says about itself, its battery, its vibrator and its flashlight.
 * None needs the app's screen, so the app's background work may ask too.
 */
internal class Device(context: Context) {
    private val context = context.applicationContext

    /** `Device.GetId`: the `id` Android gives the app on this phone, which a factory reset changes. */
    @SuppressLint("HardwareIds")
    fun id(): JSONObject =
        JSONObject().put("id", Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID))

    /** `Device.GetInfo`: its name, model, system and web view, as `laranative::device::DeviceInfo` reads them. */
    fun info(): JSONObject = JSONObject()
        .put("name", Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL)
        .put("model", Build.MODEL)
        .put("platform", "android")
        .put("operatingSystem", "android")
        .put("osVersion", Build.VERSION.RELEASE)
        .put("manufacturer", Build.MANUFACTURER)
        .put("isVirtual", isEmulator())
        .put("webViewVersion", WebView.getCurrentWebViewPackage()?.versionName ?: JSONObject.NULL)

    /** `Device.GetBatteryInfo`: `batteryLevel`, from 0 to 1, and `isCharging`. */
    fun battery(): JSONObject {
        val battery = context.getSystemService(BatteryManager::class.java)
        val percent = battery?.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY) ?: Int.MIN_VALUE
        return JSONObject()
            .put("batteryLevel", if (percent in 0..100) percent / 100.0 else JSONObject.NULL)
            .put("isCharging", battery?.isCharging ?: JSONObject.NULL)
    }

    /** `Device.Vibrate`: a short buzz. */
    fun vibrate(): JSONObject {
        val vibrator = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            context.getSystemService(VibratorManager::class.java)?.defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            context.getSystemService(Vibrator::class.java)
        }
        if (vibrator?.hasVibrator() != true) throw NativeError("UNAVAILABLE", "This phone can't vibrate")
        vibrator.vibrate(VibrationEffect.createOneShot(300, VibrationEffect.DEFAULT_AMPLITUDE))
        return JSONObject()
    }

    /** `Device.Flashlight`: the flashlight `on`, or off. */
    fun flashlight(parameters: JSONObject): JSONObject = torch { parameters.optBoolean("on") }

    /** `Device.ToggleFlashlight`: the flashlight on, or off again: whether it's `on` now. */
    fun toggleFlashlight(): JSONObject = torch { on -> !on }

    /** Set the flashlight as [wanted] says, given whether it's on, and answer whether it's `on` now. */
    private fun torch(wanted: (Boolean) -> Boolean): JSONObject {
        val cameras = context.getSystemService(CameraManager::class.java)
            ?: throw NativeError("UNAVAILABLE", "This phone has no flashlight")
        val camera = try {
            // The one on the back, on a phone whose front camera has a flash too...
            val lit = cameras.cameraIdList.map { it to cameras.getCameraCharacteristics(it) }
                .filter { (_, camera) -> camera.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true }
            val back = lit.firstOrNull { (_, camera) ->
                camera.get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK
            }
            (back ?: lit.firstOrNull())?.first
        } catch (error: CameraAccessException) {
            throw NativeError("UNAVAILABLE", "The flashlight isn't available: ${error.message}")
        } ?: throw NativeError("UNAVAILABLE", "This phone has no flashlight")
        synchronized(Device) {
            val on = wanted(flashlight)
            try {
                cameras.setTorchMode(camera, on)
            } catch (error: CameraAccessException) {
                throw NativeError("UNAVAILABLE", "The flashlight is busy: ${error.message}")
            }
            flashlight = on
            return JSONObject().put("on", on)
        }
    }

    private fun isEmulator(): Boolean = Build.FINGERPRINT.startsWith("generic") ||
        Build.FINGERPRINT.contains("emulator") ||
        Build.HARDWARE in setOf("goldfish", "ranchu") ||
        Build.PRODUCT.startsWith("sdk") ||
        Build.PRODUCT.contains("emulator") ||
        Build.MODEL.startsWith("Android SDK built for")

    companion object {
        /** Whether the flashlight is on, as this app last set it. */
        private var flashlight = false
    }
}
