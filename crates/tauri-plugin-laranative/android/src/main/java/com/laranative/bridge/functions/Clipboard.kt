package com.laranative.bridge.functions

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import com.laranative.bridge.NativeError
import com.laranative.bridge.string
import org.json.JSONObject

/**
 * `Clipboard.WriteText` and `Clipboard.ReadText`: copying and pasting text. Android lets an app
 * read the clipboard while it's on screen, and shows the owner that it did.
 */
internal class Clipboard(context: Context) {
    private val context = context.applicationContext

    /** `Clipboard.WriteText`: copy `text`. */
    fun write(parameters: JSONObject): JSONObject {
        val text = parameters.string("text") ?: throw NativeError.invalid("text is required")
        onMain { clipboard().setPrimaryClip(ClipData.newPlainText("text", text)) }
        return JSONObject()
    }

    /** `Clipboard.ReadText`: the `text` copied last, empty when there's none. */
    fun read(): JSONObject {
        val text = onMain {
            clipboard().primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
        }
        return JSONObject().put("text", text.orEmpty())
    }

    private fun clipboard(): ClipboardManager = context.getSystemService(ClipboardManager::class.java)
        ?: throw NativeError("UNAVAILABLE", "This phone has no clipboard")
}
