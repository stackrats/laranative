package com.laranative.bridge

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.net.Uri
import android.provider.CalendarContract
import android.provider.ContactsContract
import android.provider.OpenableColumns
import android.view.Window
import android.view.WindowManager
import androidx.activity.result.ActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.fragment.app.FragmentActivity
import com.laranative.bridge.functions.SharedFiles
import com.laranative.bridge.functions.launch
import com.laranative.bridge.functions.mimeType
import com.laranative.bridge.functions.onMain
import com.laranative.bridge.functions.pickedFolder
import com.laranative.bridge.functions.safeFileIn
import com.laranative.bridge.functions.shareable
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * The phone's own pickers and screens, which the owner uses and the app hears back from: the file
 * picker (`File.Pick`), the contact picker (`Contacts.Pick`), and the calendar's screen for a new
 * event (`Calendar.Add`). None needs a permission: the app sees only what the owner picks or adds.
 * And another app's screen for a file (`File.Open`), and the app's own window: kept awake
 * (`System.KeepAwake`), held upright or sideways (`System.Orientation`), and kept private
 * (`System.PrivacyScreen`). Each is a bridge function like any other, which waits on its own thread
 * for the owner to finish.
 */
internal class SystemUi(private val activity: FragmentActivity) {
    /** `File.Pick`: the files picked, copied into the app's storage; none, when there are none. */
    fun pickFiles(parameters: JSONObject): Any {
        val list = parameters.optJSONArray("types")
        val types = (0 until (list?.length() ?: 0)).map { list!!.optString(it) }.filter { it.isNotEmpty() }
        val result = result(filePicker(types, parameters.optBoolean("multiple")))
        val uris = if (result.resultCode == Activity.RESULT_OK) picked(result.data) else emptyList()
        return try {
            JSONObject().put("files", files(activity, uris))
        } catch (error: Exception) {
            throw NativeError("FILE_FAILED", "The file couldn't be copied: ${error.message}")
        }
    }

    /**
     * `File.Open`: the file at `path`, in the owner's app for its kind, over this one. Only a file
     * that's [shareable], which that app may read, and not change.
     */
    fun openFile(parameters: JSONObject): Any {
        val path = parameters.required("path")
        val file = shareable(activity, path)
            ?: throw NativeError("NOT_FOUND", "There's no file of the app's to open at $path")
        val uri = try {
            SharedFiles.uri(activity, file)
        } catch (error: Exception) {
            throw NativeError("FILE_FAILED", "${file.name} couldn't be opened: ${error.message}")
        }
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, mimeType(file))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        view.clipData = ClipData.newRawUri(file.name, uri)
        onMain {
            try {
                activity.startActivity(view)
            } catch (error: ActivityNotFoundException) {
                throw NativeError("UNAVAILABLE", "There's no app on this phone that opens ${file.name}")
            }
        }
        return JSONObject()
    }

    /** `Contacts.Pick`: the contact picked, with its name and a phone number or an email address; none. */
    fun pickContact(parameters: JSONObject): Any {
        val email = parameters.optString("detail") == "email"
        val (kind, column) = if (email) {
            ContactsContract.CommonDataKinds.Email.CONTENT_TYPE to ContactsContract.CommonDataKinds.Email.ADDRESS
        } else {
            ContactsContract.CommonDataKinds.Phone.CONTENT_TYPE to ContactsContract.CommonDataKinds.Phone.NUMBER
        }
        val result = result(Intent(Intent.ACTION_PICK).setType(kind))
        val uri = result.data?.data?.takeIf { result.resultCode == Activity.RESULT_OK }
        // The picker lets the app read the contact's name and `column`...
        val contact = uri?.let {
            activity.contentResolver.query(
                it,
                arrayOf(ContactsContract.Contacts.DISPLAY_NAME, column),
                null,
                null,
                null,
            )
        }?.use { cursor ->
            if (cursor.moveToFirst()) {
                JSONObject().put("name", cursor.getString(0).orEmpty()).put("value", cursor.getString(1).orEmpty())
            } else {
                null
            }
        }
        return JSONObject().put("contact", contact ?: JSONObject.NULL)
    }

    /**
     * `Calendar.Add`: the calendar's screen for the event, filled in, for the owner to add. Android's
     * calendars don't say whether the owner saved it, so the answer is that the screen `opened`.
     */
    fun addEvent(parameters: JSONObject): Any {
        val intent = newEvent(parameters)
        onMain {
            try {
                activity.startActivity(intent)
            } catch (error: ActivityNotFoundException) {
                throw NativeError("UNAVAILABLE", "There's no calendar app on this phone to add it to")
            }
        }
        return JSONObject().put("outcome", "opened")
    }

    /** `System.KeepAwake`: the screen kept on while the app's open, or let sleep again. */
    fun keepAwake(parameters: JSONObject): Any {
        val on = parameters.optBoolean("on")
        onMain {
            if (on) {
                activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            } else {
                activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            }
        }
        return JSONObject()
    }

    /** `System.Orientation`: the app held upright or sideways (as the owner's rotation lock allows), or let turn. */
    fun orientation(parameters: JSONObject): Any {
        val orientation = parameters.optString("orientation")
        onMain {
            activity.requestedOrientation = when (orientation) {
                "portrait" -> ActivityInfo.SCREEN_ORIENTATION_USER_PORTRAIT
                "landscape" -> ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE
                else -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
            }
        }
        return JSONObject()
    }

    /**
     * `System.PrivacyScreen`: the app left out of screenshots, screen recordings and the list of
     * recent apps, or let be seen again.
     */
    fun privacyScreen(parameters: JSONObject): Any {
        val on = parameters.optBoolean("on")
        onMain {
            hidden = on
            if (on) keepPrivate(activity.window) else activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        return JSONObject()
    }

    /** Show [intent]'s screen over the app, and wait for the owner to finish with it. */
    private fun result(intent: Intent): ActivityResult = answerLater { reply ->
        onMain {
            try {
                activity.launch(ActivityResultContracts.StartActivityForResult(), intent) { reply.answer(it) }
            } catch (error: ActivityNotFoundException) {
                reply.fail("UNAVAILABLE", "There's no app on this phone for it")
            }
        }
    } as ActivityResult

    companion object {
        /** Whether the app asked for its screens to be private (`System.PrivacyScreen`). */
        private var hidden = false

        /** Keep a new [window], the app's or an alert's, private if the app is. On the main thread. */
        fun keepPrivate(window: Window) {
            if (hidden) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }

        /** The file picker, for `types` (MIME types, any when there are none), one file or several. */
        fun filePicker(types: List<String>, multiple: Boolean): Intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = types.singleOrNull() ?: "*/*"
            if (types.size > 1) putExtra(Intent.EXTRA_MIME_TYPES, types.toTypedArray())
            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple)
        }

        /** The files the picker answered with: one, or, picked together, several. */
        fun picked(data: Intent?): List<Uri> {
            val clip = data?.clipData
            if (clip != null) return (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
            return listOfNotNull(data?.data)
        }

        /**
         * Copy a picked file into the app's storage, where it's the app's to keep: its path, name, type
         * and size, as `laranative::file::PickedFile` reads them.
         */
        fun keep(context: Context, uri: Uri): JSONObject {
            val resolver = context.contentResolver
            var name = "file"
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) name = cursor.getString(0) ?: name
            }
            // Its own folder, so files with the same name don't meet...
            val folder = File(pickedFolder(context), "${System.currentTimeMillis()}-${uri.hashCode().toUInt()}")
            folder.mkdirs()
            val file = safeFileIn(folder, name, "file")
            resolver.openInputStream(uri)?.use { input -> file.outputStream().use { input.copyTo(it) } }
                ?: throw IllegalStateException("${file.name} couldn't be read")
            return JSONObject()
                .put("path", file.absolutePath)
                .put("name", file.name)
                .put("mime_type", resolver.getType(uri) ?: "application/octet-stream")
                .put("size", file.length())
        }

        fun files(context: Context, uris: List<Uri>): JSONArray = JSONArray().apply {
            uris.forEach { put(keep(context, it)) }
        }

        /** The calendar's screen for a new event, filled in from `Calendar.Add`'s parameters. */
        fun newEvent(event: JSONObject): Intent = Intent(Intent.ACTION_INSERT).apply {
            data = CalendarContract.Events.CONTENT_URI
            putExtra(CalendarContract.Events.TITLE, event.optString("title"))
            putExtra(CalendarContract.EXTRA_EVENT_BEGIN_TIME, event.optLong("starts"))
            putExtra(CalendarContract.EXTRA_EVENT_END_TIME, event.optLong("ends"))
            putExtra(CalendarContract.EXTRA_EVENT_ALL_DAY, event.optBoolean("all_day"))
            if (!event.isNull("location")) putExtra(CalendarContract.Events.EVENT_LOCATION, event.optString("location"))
            if (!event.isNull("notes")) putExtra(CalendarContract.Events.DESCRIPTION, event.optString("notes"))
        }
    }
}
