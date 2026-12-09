package com.laranative.bridge.functions

import android.content.Context
import android.webkit.MimeTypeMap
import com.laranative.bridge.required
import org.json.JSONObject
import java.io.File

/**
 * `File.Move` and `File.Copy`: files moved and copied by native code, in the app's storage. Each
 * answers `success`, and the `error` when it fails.
 *
 * A relative path is in Laravel's `storage/app`, where the runtime keeps the app's files.
 */
internal class Files(private val context: Context) {
    /** `File.Move`: `from` to `to`, replacing what's there. */
    fun move(parameters: JSONObject): JSONObject = transfer(parameters) { from, to ->
        if (!from.renameTo(to)) {
            // Across file systems, where renaming can't...
            from.copyRecursively(to, overwrite = true)
            from.deleteRecursively()
        }
    }

    /** `File.Copy`: `from` to `to`, replacing what's there. */
    fun copy(parameters: JSONObject): JSONObject = transfer(parameters) { from, to ->
        from.copyRecursively(to, overwrite = true)
    }

    private fun transfer(parameters: JSONObject, transfer: (File, File) -> Unit): JSONObject {
        val from = resolve(context, parameters.required("from"))
        val to = resolve(context, parameters.required("to"))
        val failure = when {
            !from.exists() -> "There's no file at ${from.path}"

            from.canonicalFile == to.canonicalFile -> null

            else -> try {
                to.parentFile?.mkdirs()
                if (to.isDirectory && !from.isDirectory) throw IllegalStateException("${to.path} is a folder")
                transfer(from, to)
                null
            } catch (error: Exception) {
                error.message ?: "It failed"
            }
        }
        return JSONObject().put("success", failure == null).apply { failure?.let { put("error", it) } }
    }
}

/** Laravel's `storage` folder: the runtime runs the app from `laravel`, in the app's data folder. */
internal fun storage(context: Context) = File(context.dataDir, "laravel/storage")

/** [path], with a relative one in `storage/app`. */
internal fun resolve(context: Context, path: String): File =
    File(path).takeIf { it.isAbsolute } ?: File(storage(context), "app/$path")

/**
 * LaraNative's folder of the app's cache for [kind], such as `camera`: where photos, recordings
 * and picked media wait for the app to keep them, and where files are shared from.
 */
internal fun cacheFolder(context: Context, kind: String): File =
    File(context.cacheDir, "laranative/$kind").apply { mkdirs() }

/** A new folder in [cacheFolder], for files that keep their own names. */
internal fun newCacheFolder(context: Context, kind: String): File =
    File(cacheFolder(context, kind), "${System.currentTimeMillis()}-${(0..99999).random()}").apply { mkdirs() }

/** A name for a new file, `photo-…jpg`, which no other file of the app's has had. */
internal fun newName(kind: String, extension: String) = "$kind-${System.currentTimeMillis()}.$extension"

/** The MIME type of [file], by its extension. */
internal fun mimeType(file: File): String =
    MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "application/octet-stream"
