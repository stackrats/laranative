package com.laranative.bridge.functions

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import org.json.JSONObject

/** `System.OpenAppSettings`: the app's page in the phone's settings, where the owner allows what it once refused. */
internal class AppSettings(private val activity: Activity) {
    fun open(): JSONObject {
        val page =
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.packageName, null))
        onMain { activity.startActivity(page) }
        return JSONObject()
    }
}
