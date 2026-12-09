package com.laranative.plugin.scanner

import android.Manifest
import com.laranative.bridge.NativeError
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import com.laranative.bridge.answerLater
import org.json.JSONObject

private const val CAMERA = Manifest.permission.CAMERA

/**
 * QR codes and barcodes, read with the camera: `Scanner.*`, with CameraX and ML Kit's barcode
 * reader. The camera covers the app until a code is read or the scan ends: the owner cancels it,
 * with its button or the back button, two minutes pass, or `Scanner.Cancel` is called.
 */
class ScannerPlugin : NativePlugin {
    private lateinit var plugin: PluginContext

    /** The scan under way, if any. */
    @Volatile
    private var scan: Scan? = null

    override fun register(plugin: PluginContext) {
        this.plugin = plugin
        plugin.function("Scanner.CheckPermissions") { permission() }
        plugin.function("Scanner.RequestPermissions") {
            plugin.allows(CAMERA)
            permission()
        }
        plugin.function("Scanner.Scan") {
            if (!plugin.granted(CAMERA)) {
                throw NativeError("UNAVAILABLE", "The camera is unavailable or permission was denied")
            }
            answerLater { reply ->
                plugin.onMain {
                    if (scan != null) {
                        reply.fail("BUSY", "A scan is already open")
                    } else {
                        scan = Scan(plugin.activity, reply) { scan = null }.also { it.start() }
                    }
                }
            }
        }
        plugin.function("Scanner.Cancel") {
            plugin.onMain { scan?.cancel() }
            JSONObject()
        }
    }

    /** The activity under the camera is going: so is the scan. */
    override fun onActivityEnded() {
        plugin.activity.runOnUiThread { scan?.cancel() }
    }

    private fun permission() = JSONObject().put("camera", if (plugin.granted(CAMERA)) "granted" else "denied")
}
