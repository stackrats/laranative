package com.laranative.plugin.photos

import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import com.laranative.bridge.NativeError
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import org.json.JSONObject
import java.io.File

/** Saving photos and videos to the phone's library: `Photos.Save`, with MediaStore. */
class PhotosPlugin : NativePlugin {
    override fun register(plugin: PluginContext) {
        plugin.function("Photos.Save") { parameters ->
            try {
                save(plugin.context, parameters.optString("path"))
            } catch (error: NativeError) {
                throw error
            } catch (error: Exception) {
                throw NativeError("SAVE_FAILED", "It couldn't be saved: ${error.message}")
            }
            JSONObject()
        }
    }

    /**
     * The photo or video at `path`, saved to the phone's library, in Pictures (or Movies) under the
     * app's name. Android 10 and later need no permission for it.
     */
    private fun save(context: Context, path: String) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            throw NativeError("UNAVAILABLE", "Saving to the library needs Android 10")
        }
        val file = File(path)
        if (!file.isFile) throw NativeError("NOT_FOUND", "There's no file at $path")
        val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()).orEmpty()
        val video = mime.startsWith("video/")
        if (!video && !mime.startsWith("image/")) {
            throw NativeError("UNSUPPORTED", "${file.name} isn't a photo or a video")
        }

        val resolver = context.contentResolver
        val app = sanitizeFolderName(context.applicationInfo.loadLabel(context.packageManager).toString())
        val folder = if (video) Environment.DIRECTORY_MOVIES else Environment.DIRECTORY_PICTURES
        val collection = if (video) {
            MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        } else {
            MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        }
        val details = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, file.name)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/$app")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val saved = resolver.insert(collection, details)
            ?: throw NativeError("SAVE_FAILED", "The library didn't take ${file.name}")
        try {
            resolver.openOutputStream(saved)?.use { output -> file.inputStream().use { it.copyTo(output) } }
                ?: throw NativeError("SAVE_FAILED", "The library didn't take ${file.name}")
            resolver.update(saved, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (error: Exception) {
            resolver.delete(saved, null, null)
            throw error
        }
    }

    private fun sanitizeFolderName(label: String): String {
        val cleaned = label
            .replace(Regex("[\\p{Cntrl}/\\\\]+"), " ")
            .replace("..", "")
            .trim()
            .trim('.')
            .trim()
        return cleaned.ifEmpty { "App" }
    }
}
