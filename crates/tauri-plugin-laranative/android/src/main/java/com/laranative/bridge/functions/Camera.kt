package com.laranative.bridge.functions

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.util.Log
import androidx.activity.result.ActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.exifinterface.media.ExifInterface
import androidx.fragment.app.FragmentActivity
import com.laranative.bridge.EventSink
import com.laranative.bridge.NativeError
import com.laranative.bridge.integer
import com.laranative.bridge.string
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.time.Instant
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit

// The events, as `laranative::camera` names them...
private const val PHOTO_TAKEN = "LaraNative\\Camera\\PhotoTaken"
private const val PHOTO_CANCELLED = "LaraNative\\Camera\\PhotoCancelled"
private const val VIDEO_RECORDED = "LaraNative\\Camera\\VideoRecorded"
private const val VIDEO_CANCELLED = "LaraNative\\Camera\\VideoCancelled"
private const val MEDIA_SELECTED = "LaraNative\\Camera\\MediaSelected"
private const val PERMISSION_DENIED = "LaraNative\\Camera\\PermissionDenied"

/**
 * `Camera.*`: photos and videos from the phone's camera app, and from its library, with the
 * system's photo picker. Each call answers once the camera or the picker is open; what the owner
 * takes or picks comes later, as an event with the call's `id`: [PHOTO_TAKEN] (or the call's own
 * `event`) with the file's `path` and `mimeType`, or [PHOTO_CANCELLED].
 *
 * The files wait in the app's cache, for the app to keep: `laranative::camera::media` reads them.
 * A photo says when it was taken (`takenAt`), and where (`latitude`, `longitude`) when the camera
 * app saved its location.
 */
internal class Camera(private val activity: FragmentActivity) {
    /** `Camera.GetPhoto`: the camera app, for a photo. */
    fun photo(parameters: JSONObject): JSONObject {
        val id = parameters.string("id")
        val event = parameters.string("event")?.ifEmpty { null } ?: PHOTO_TAKEN
        if (!allowed(id)) return JSONObject()

        val file = File(cacheFolder(activity, "camera"), newName("photo", "jpg"))
        capture(Intent(MediaStore.ACTION_IMAGE_CAPTURE), file) { result ->
            if (result.resultCode == Activity.RESULT_OK && file.length() > 0) {
                EventSink.send(event, media(file, "image/jpeg", id, taken = true).photo(file))
            } else {
                file.delete()
                EventSink.send(PHOTO_CANCELLED, JSONObject().put("id", id ?: JSONObject.NULL))
            }
        }
        return JSONObject()
    }

    /** `Camera.RecordVideo`: the camera app, for a video of up to `maxDuration` seconds. */
    fun video(parameters: JSONObject): JSONObject {
        val id = parameters.string("id")
        val event = parameters.string("event")?.ifEmpty { null } ?: VIDEO_RECORDED
        if (!allowed(id)) return JSONObject()

        val file = File(cacheFolder(activity, "camera"), newName("video", "mp4"))
        val intent = Intent(MediaStore.ACTION_VIDEO_CAPTURE)
        val seconds = parameters.integer("maxDuration")?.takeIf { it > 0 }
        if (seconds != null) intent.putExtra(MediaStore.EXTRA_DURATION_LIMIT, seconds)
        capture(intent, file) { result ->
            // A camera app that saved it elsewhere says where...
            val elsewhere = result.data?.data
            if (result.resultCode == Activity.RESULT_OK && file.length() == 0L && elsewhere != null) {
                runCatching { copy(elsewhere, file) }
            }
            if (result.resultCode == Activity.RESULT_OK && file.length() > 0) {
                EventSink.send(event, media(file, "video/mp4", id, taken = true))
            } else {
                file.delete()
                EventSink.send(VIDEO_CANCELLED, JSONObject().put("id", id ?: JSONObject.NULL))
            }
        }
        return JSONObject()
    }

    /**
     * `Camera.PickMedia`: the photo picker, for `mediaType` "image", "video" or "all"; several, up
     * to `maxItems`, when `multiple`. [MEDIA_SELECTED] brings their `files`: none when the owner
     * picked none. The picker lets the app read only what's picked, so it needs no permission.
     */
    fun pick(parameters: JSONObject): JSONObject {
        val id = parameters.string("id")
        val event = parameters.string("event")?.ifEmpty { null } ?: MEDIA_SELECTED
        val kind = when (parameters.string("mediaType")) {
            "image" -> PickVisualMedia.ImageOnly
            "video" -> PickVisualMedia.VideoOnly
            else -> PickVisualMedia.ImageAndVideo
        }
        val most = minOf(parameters.integer("maxItems") ?: 1, pickerLimit())
        val picked = { uris: List<Uri> ->
            Thread {
                val files = JSONArray()
                uris.forEach { uri -> keep(uri)?.let(files::put) }
                EventSink.send(event, JSONObject().put("id", id ?: JSONObject.NULL).put("files", files))
            }.start()
        }

        val request = PickVisualMediaRequest(kind)
        onMain {
            if (parameters.optBoolean("multiple") && most > 1) {
                activity.launch(ActivityResultContracts.PickMultipleVisualMedia(most), request, picked)
            } else {
                activity.launch(PickVisualMedia(), request) { uri -> picked(listOfNotNull(uri)) }
            }
        }
        return JSONObject()
    }

    /**
     * Whether the camera may open: an app that declares the camera permission must hold it to
     * open another app's camera, so the owner is asked first. When they refuse, [PERMISSION_DENIED].
     */
    private fun allowed(id: String?): Boolean {
        if (!activity.declares(Manifest.permission.CAMERA) || activity.allows(Manifest.permission.CAMERA)) return true
        EventSink.send(PERMISSION_DENIED, JSONObject().put("id", id ?: JSONObject.NULL))
        return false
    }

    /**
     * Open the camera app with [intent], to save into [file], and hear how it went, off the main
     * thread. [CameraService] keeps the app alive meanwhile.
     */
    private fun capture(intent: Intent, file: File, done: (ActivityResult) -> Unit) {
        val uri = SharedFiles.uri(activity, file)
        intent.putExtra(MediaStore.EXTRA_OUTPUT, uri)
            .addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        intent.clipData = ClipData.newRawUri(file.name, uri)

        KeepAlive.start(activity, CameraService::class.java)
        try {
            onMain {
                activity.launch(ActivityResultContracts.StartActivityForResult(), intent) { result ->
                    KeepAlive.stop(activity, CameraService::class.java)
                    Thread {
                        try {
                            done(result)
                        } catch (error: Exception) {
                            Log.e("NativeBridge", "The camera's result couldn't be read", error)
                        }
                    }.start()
                }
            }
        } catch (error: ActivityNotFoundException) {
            KeepAlive.stop(activity, CameraService::class.java)
            throw NativeError("UNAVAILABLE", "This phone has no camera app")
        }
    }

    /** A picked photo or video, copied into the cache with its name: null when it can't be read. */
    private fun keep(uri: Uri): JSONObject? = try {
        val resolver = activity.contentResolver
        var name = "picked"
        var takenAt: Long? = null
        resolver.query(uri, null, null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME).takeIf { it >= 0 }
                    ?.let { cursor.getString(it) }?.let { name = it }
                cursor.getColumnIndex(MediaStore.MediaColumns.DATE_TAKEN).takeIf { it >= 0 && !cursor.isNull(it) }
                    ?.let { takenAt = cursor.getLong(it) }
            }
        }
        val file = File(newCacheFolder(activity, "picked"), name.replace('/', '_'))
        copy(uri, file)
        val mime = resolver.getType(uri) ?: mimeType(file)
        val described = media(file, mime, null, taken = false)
        takenAt?.let { described.put("takenAt", Instant.ofEpochMilli(it).truncatedTo(ChronoUnit.SECONDS).toString()) }
        if (mime.startsWith("image/")) described.photo(file) else described
    } catch (error: Exception) {
        Log.w("NativeBridge", "A picked file couldn't be copied", error)
        null
    }

    private fun copy(uri: Uri, file: File) {
        val input = activity.contentResolver.openInputStream(uri) ?: throw IllegalStateException("$uri can't be read")
        input.use { file.outputStream().use { output -> it.copyTo(output) } }
    }

    private fun pickerLimit(): Int = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        MediaStore.getPickImagesMaxLimit()
    } else {
        100
    }
}

/**
 * The event's description of [file]: its `path`, `mimeType` and the call's `id`. A photo or video
 * just [taken] was taken as it was saved, until its EXIF says otherwise.
 */
private fun media(file: File, mimeType: String, id: String?, taken: Boolean): JSONObject = JSONObject()
    .put("path", file.absolutePath)
    .put("mimeType", mimeType)
    .apply { if (id != null) put("id", id) }
    .apply {
        if (taken) put("takenAt", Instant.ofEpochMilli(file.lastModified()).truncatedTo(ChronoUnit.SECONDS).toString())
    }

/** A photo's description, with when and where it was taken, as its EXIF says. */
private fun JSONObject.photo(file: File): JSONObject {
    val exif = try {
        ExifInterface(file)
    } catch (error: Exception) {
        return this
    }
    exif.latLong?.let { (latitude, longitude) -> put("latitude", latitude).put("longitude", longitude) }
    takenAt(exif)?.let { put("takenAt", it) }
    return this
}

/**
 * When the photo was taken, as ISO 8601 in UTC: EXIF keeps the camera's local time, and its
 * offset from UTC when the camera knew it; without, the phone's own time zone.
 */
private fun takenAt(exif: ExifInterface): String? {
    val time = exif.getAttribute(ExifInterface.TAG_DATETIME_ORIGINAL)
        ?: exif.getAttribute(ExifInterface.TAG_DATETIME)
        ?: return null
    val offset = exif.getAttribute(ExifInterface.TAG_OFFSET_TIME_ORIGINAL)
        ?: exif.getAttribute(ExifInterface.TAG_OFFSET_TIME)
    return try {
        val local = LocalDateTime.parse(time.trim(), DateTimeFormatter.ofPattern("yyyy:MM:dd HH:mm:ss"))
        val zone = offset?.let { ZoneOffset.of(it.trim()) } ?: ZoneId.systemDefault()
        local.atZone(zone).toInstant().toString()
    } catch (error: Exception) {
        null
    }
}
