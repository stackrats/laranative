package com.laranative.plugin.biometrics

import android.content.pm.PackageManager
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import com.laranative.bridge.Reply
import com.laranative.bridge.answerLater
import org.json.JSONObject

/** Fingerprints, faces, or the device's PIN: `Biometrics.*`, with AndroidX's BiometricPrompt. */
class BiometricsPlugin : NativePlugin {
    override fun register(plugin: PluginContext) {
        plugin.function("Biometrics.Status") { status(plugin.activity) }
        plugin.function("Biometrics.Prompt") { parameters ->
            answerLater { reply -> plugin.onMain { prompt(plugin.activity, parameters, reply) } }
        }
    }

    /** Whether a finger or face is enrolled, and which the phone has: 1 fingerprint, 2 face, 3 iris. */
    private fun status(activity: FragmentActivity): JSONObject {
        val present = BiometricManager.from(activity).canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_WEAK)
        val kind = when {
            activity.packageManager.hasSystemFeature(PackageManager.FEATURE_FINGERPRINT) -> 1
            activity.packageManager.hasSystemFeature(PackageManager.FEATURE_FACE) -> 2
            activity.packageManager.hasSystemFeature(PackageManager.FEATURE_IRIS) -> 3
            else -> 0
        }
        return JSONObject().put("isAvailable", present == BiometricManager.BIOMETRIC_SUCCESS).put("biometryType", kind)
    }

    /** Ask the owner to confirm, saying why. With `allowDeviceCredential`, the PIN will do. */
    private fun prompt(activity: FragmentActivity, args: JSONObject, reply: Reply) {
        if (activity.isFinishing || activity.isDestroyed) {
            reply.fail("unavailable", "The app's screen isn't available for authentication")
            return
        }
        val allowPin = args.optBoolean("allowDeviceCredential", true)
        val authenticators = BiometricManager.Authenticators.BIOMETRIC_WEAK or
            (if (allowPin) BiometricManager.Authenticators.DEVICE_CREDENTIAL else 0)
        val info = BiometricPrompt.PromptInfo.Builder()
            .setTitle(args.text("title") ?: activity.getString(R.string.laranative_biometrics_title))
            .setAllowedAuthenticators(authenticators)
        (args.text("subtitle") ?: args.text("reason"))?.let(info::setSubtitle)
        if (!allowPin) {
            info.setNegativeButtonText(
                args.text("cancelTitle") ?: activity.getString(com.laranative.bridge.R.string.laranative_cancel),
            )
        }

        val prompt =
            BiometricPrompt(
                activity,
                ContextCompat.getMainExecutor(activity),
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        reply.answer()
                    }

                    override fun onAuthenticationError(code: Int, message: CharSequence) {
                        val bridgeCode = when (code) {
                            BiometricPrompt.ERROR_NEGATIVE_BUTTON, BiometricPrompt.ERROR_USER_CANCELED -> "userCancel"
                            BiometricPrompt.ERROR_CANCELED -> "systemCancel"
                            else -> "unavailable"
                        }
                        reply.fail(bridgeCode, message.toString())
                    }
                },
            )
        try {
            prompt.authenticate(info.build())
        } catch (error: Exception) {
            reply.fail("unavailable", error.message ?: "Biometric authentication couldn't start")
        }
    }

    private fun JSONObject.text(name: String) = if (isNull(name)) null else optString(name).takeIf(String::isNotBlank)
}
