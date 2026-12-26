package com.laranative.bridge.functions

import android.app.Activity
import android.content.DialogInterface
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import com.google.android.material.snackbar.Snackbar
import com.laranative.bridge.EventSink
import com.laranative.bridge.NativeError
import com.laranative.bridge.R
import com.laranative.bridge.SystemUi
import com.laranative.bridge.required
import com.laranative.bridge.string
import org.json.JSONObject

/** A button of an alert was tapped: its `index` and `label`, and the alert's `id`. */
private const val BUTTON_PRESSED = "LaraNative\\Dialog\\ButtonPressed"

/** Where an alert's buttons go, in reading order: one is positive, two negative and positive. */
private val PLACES =
    listOf(DialogInterface.BUTTON_NEUTRAL, DialogInterface.BUTTON_NEGATIVE, DialogInterface.BUTTON_POSITIVE)

/** `Dialog.Alert` and `Dialog.Toast`: alerts with buttons, and short messages. */
internal class Dialogs(private val activity: Activity) {
    /**
     * `Dialog.Alert`: `title` and `message`, with `buttons` (an "OK", in the phone's language, when
     * there are none). It answers once the alert is on screen. The owner closes it with one of its
     * buttons, which sends [BUTTON_PRESSED] with the alert's `id`.
     */
    fun alert(parameters: JSONObject): JSONObject {
        val title = parameters.string("title").orEmpty()
        val message = parameters.string("message").orEmpty()
        val id = parameters.string("id")
        val list = parameters.optJSONArray("buttons")
        val buttons = (0 until (list?.length() ?: 0)).map { list!!.optString(it) }
            .ifEmpty { listOf(activity.getString(R.string.laranative_ok)) }
        val pressed = { index: Int ->
            val payload = JSONObject().put("index", index).put("label", buttons[index]).put("id", id ?: JSONObject.NULL)
            EventSink.send(BUTTON_PRESSED, payload)
        }

        onMain {
            if (activity.isFinishing || activity.isDestroyed) {
                throw NativeError("UNAVAILABLE", "The app's screen isn't available for an alert")
            }
            val alert = AlertDialog.Builder(activity).setCancelable(false)
            if (buttons.size <= PLACES.size) {
                if (title.isNotEmpty()) alert.setTitle(title)
                if (message.isNotEmpty()) alert.setMessage(message)
                buttons.zip(PLACES.takeLast(buttons.size)).forEachIndexed { index, (label, place) ->
                    val tapped = DialogInterface.OnClickListener { _, _ -> pressed(index) }
                    when (place) {
                        DialogInterface.BUTTON_NEUTRAL -> alert.setNeutralButton(label, tapped)
                        DialogInterface.BUTTON_NEGATIVE -> alert.setNegativeButton(label, tapped)
                        else -> alert.setPositiveButton(label, tapped)
                    }
                }
            } else {
                // More, as a list, which takes the message's place: it goes under the title.
                alert.setCustomTitle(heading(title, message))
                alert.setItems(buttons.toTypedArray()) { _, index -> pressed(index) }
            }
            try {
                val shown = alert.create()
                shown.window?.let(SystemUi::keepPrivate)
                shown.show()
                // The labels as the app wrote them, where Material's theme would capitalise them.
                PLACES.forEach { shown.getButton(it)?.isAllCaps = false }
            } catch (error: Exception) {
                throw NativeError("UNAVAILABLE", "The alert couldn't be shown: ${error.message}")
            }
        }
        return JSONObject()
    }

    /** `Dialog.Toast`: `message`, briefly, at the bottom of the screen; for longer with `duration` "long". */
    fun toast(parameters: JSONObject): JSONObject {
        val message = parameters.required("message")
        val length = if (parameters.string("duration") == "long") Snackbar.LENGTH_LONG else Snackbar.LENGTH_SHORT
        onMain {
            if (activity.isFinishing || activity.isDestroyed) {
                throw NativeError("UNAVAILABLE", "The app's screen isn't available for a toast")
            }
            val root = activity.findViewById<View>(android.R.id.content)
                ?: throw NativeError("UNAVAILABLE", "The app's screen isn't available for a toast")
            try {
                Snackbar.make(root, message, length).show()
            } catch (error: Exception) {
                throw NativeError("UNAVAILABLE", "The toast couldn't be shown: ${error.message}")
            }
        }
        return JSONObject()
    }

    /** A title with a message under it, for an alert whose buttons are a list. */
    private fun heading(title: String, message: String): View {
        val space = (24 * activity.resources.displayMetrics.density).toInt()
        return LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(space, space, space, space / 3)
            if (title.isNotEmpty()) {
                addView(
                    TextView(activity).apply {
                        text = title
                        setTextAppearance(android.R.style.TextAppearance_Material_Title)
                    },
                )
            }
            if (message.isNotEmpty()) {
                addView(
                    TextView(activity).apply {
                        text = message
                        setTextAppearance(android.R.style.TextAppearance_Material_Body1)
                        setPadding(0, space / 3, 0, 0)
                    },
                )
            }
        }
    }
}
