package com.laranative.bridge.functions

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.content.FileProvider
import com.laranative.bridge.string
import org.json.JSONObject
import java.io.File

/**
 * `Share.Url` and `Share.File`: the system's share sheet, for a link, some text or a file. Each
 * answers once the sheet is open, or with the `error` that kept it closed.
 */
internal class Share(private val activity: Activity) {
    /** `Share.Url`: `url` with `title` and `text`; with no url, just the text. */
    fun url(parameters: JSONObject): JSONObject {
        val title = parameters.string("title").orEmpty()
        val text = listOf(parameters.string("text"), parameters.string("url"))
            .filterNot { it.isNullOrBlank() }
            .joinToString("\n")
        if (text.isEmpty()) return failed("There's nothing to share: no link and no text")

        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        if (title.isNotEmpty()) send.putExtra(Intent.EXTRA_SUBJECT, title)
        return open(send, title)
    }

    /**
     * `Share.File`: the file at `filePath`, with `title` and `message`. Only a file that's
     * [shareable] can be shared. Other apps read it through [SharedFiles], which serves LaraNative's
     * folder of the cache; a file from elsewhere is shared through a copy there.
     */
    fun file(parameters: JSONObject): JSONObject {
        val path =
            parameters.string("filePath")?.takeIf { it.isNotEmpty() } ?: return failed("There's no file to share")
        val file = shareable(activity, path) ?: return failed("Only files in the app's storage can be shared")
        val title = parameters.string("title").orEmpty()
        val message = parameters.string("message").orEmpty()

        val uri = try {
            SharedFiles.uri(activity, file)
        } catch (error: Exception) {
            return failed("${file.name} couldn't be shared: ${error.message}")
        }
        val send = Intent(Intent.ACTION_SEND)
            .setType(mimeType(file))
            .putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri(file.name, uri)
        if (title.isNotEmpty()) send.putExtra(Intent.EXTRA_SUBJECT, title)
        if (message.isNotEmpty()) send.putExtra(Intent.EXTRA_TEXT, message)
        return open(send, title)
    }

    private fun open(send: Intent, title: String): JSONObject = try {
        onMain { activity.startActivity(Intent.createChooser(send, title.ifEmpty { null })) }
        JSONObject()
    } catch (error: ActivityNotFoundException) {
        failed("No app on this phone can share it")
    }

    private fun failed(message: String) = JSONObject().put("error", message)
}

/**
 * The file at [path], canonical, if it's one the app may show other apps: in its cache, in
 * Laravel's `storage/app`, or one the owner picked (`File.Pick`). Null for anything else, or for a
 * file that isn't there. It's checked once its path is canonical, so neither `..` nor a symbolic
 * link leads anywhere else.
 */
internal fun shareable(context: Context, path: String): File? {
    val file = resolve(context, path).canonicalFile
    val roots = listOf(context.cacheDir, File(storage(context), "app"), pickedFolder(context)).map { it.canonicalFile }
    return file.takeIf { it.isFile && roots.any { root -> it.startsWith(root) } }
}

/**
 * LaraNative's folder of the app's cache, which other apps may read a file of when the app grants
 * it, one file at a time: the camera writes a photo into it, and the share sheet's apps read what's
 * shared. `res/xml/laranative_files.xml` names the folder.
 */
class SharedFiles : FileProvider() {
    companion object {
        /** The URI other apps read [file] by: through a copy in the folder when it's elsewhere. */
        fun uri(context: Context, file: File): Uri {
            val folder = File(context.cacheDir, "laranative").canonicalFile
            val served = if (file.canonicalFile.startsWith(folder)) {
                file
            } else {
                forget(File(folder, "shared"))
                file.copyTo(File(newCacheFolder(context, "shared"), file.name), overwrite = true)
            }
            return getUriForFile(context, "${context.packageName}.laranative.files", served)
        }

        /** Copies shared more than a day ago: the apps they were shared with have read them by now. */
        private fun forget(shared: File) {
            val dayAgo = System.currentTimeMillis() - 24 * 60 * 60 * 1000
            shared.listFiles()?.filter { it.lastModified() < dayAgo }?.forEach { it.deleteRecursively() }
        }
    }
}
