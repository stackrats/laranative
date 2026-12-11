package com.laranative.bridge.functions

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import androidx.browser.customtabs.CustomTabsIntent
import com.laranative.bridge.NativeError
import com.laranative.bridge.required
import org.json.JSONObject

/** `Browser.*`: links opened in the phone's browser, or in a browser over the app. */
internal class Browser(private val activity: Activity) {
    /** `Browser.Open`: `url` in the app that opens it, the phone's browser for a website. */
    fun open(parameters: JSONObject): JSONObject {
        val url = Uri.parse(parameters.required("url"))
        if (!isSafeExternalUrl(url)) {
            throw NativeError.invalid("The URL scheme `${url.scheme.orEmpty()}` isn't allowed")
        }
        start { activity.startActivity(Intent(Intent.ACTION_VIEW, url)) }
        return JSONObject()
    }

    /** `Browser.OpenInApp`: `url` in a browser tab over the app (a Custom Tab), which the owner closes to come back. */
    fun openInApp(parameters: JSONObject): JSONObject {
        val url = website(parameters)
        start { tab().launchUrl(activity, url) }
        return JSONObject()
    }

    /**
     * `Browser.OpenAuth`: a sign-in page, whose redirect comes back to the app as a deep link, in
     * the same tab as [openInApp]. The tab opens in the app's own task, and the app's activity
     * takes its links in that task (`singleTask`, as Tauri's apps have it), which closes the tab.
     */
    fun openAuth(parameters: JSONObject): JSONObject = openInApp(parameters)

    private fun tab() = CustomTabsIntent.Builder().setShowTitle(true).build()

    private fun website(parameters: JSONObject): Uri {
        val url = Uri.parse(parameters.required("url"))
        val scheme = url.scheme?.lowercase()
        if (scheme != "https" && scheme != "http") throw NativeError.invalid("$url isn't a website's address")
        return url
    }

    private fun start(open: () -> Unit) = try {
        onMain(open)
    } catch (error: ActivityNotFoundException) {
        throw NativeError("UNAVAILABLE", "No app on this phone opens it")
    }
}

private val SAFE_EXTERNAL_SCHEMES = setOf("https", "http", "mailto", "tel", "geo", "sms")

/** Whether [uri] uses a safe scheme for external `Intent.ACTION_VIEW` launches. */
internal fun isSafeExternalUrl(uri: Uri): Boolean = uri.scheme?.lowercase() in SAFE_EXTERNAL_SCHEMES
