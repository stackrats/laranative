package com.laranative.bridge.screens

import android.graphics.BitmapFactory
import android.util.Base64
import android.util.Log
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL

/**
 * Screens' images: those from the app's own routes come with the screen as `data:` URLs (the app
 * has no server to load them from), others load from the web. Decoded images are kept for a while,
 * so a screen shown again doesn't wait for them.
 */
object Images {
    /** The longest side an image is decoded to: enough for a phone's width. */
    private const val LONGEST_SIDE = 1600

    /** Upper bound on downloaded image payloads, to avoid OOM from huge responses. */
    private const val MAX_IMAGE_BYTES = 20 * 1024 * 1024

    private val cache = object : LruCache<String, ImageBitmap>(48 * 1024 * 1024) {
        override fun sizeOf(key: String, value: ImageBitmap) = value.width * value.height * 4
    }

    fun cached(source: String): ImageBitmap? = cache.get(source)

    suspend fun load(source: String): ImageBitmap? = withContext(Dispatchers.IO) {
        cache.get(source) ?: try {
            decode(source)?.also { cache.put(source, it) }
        } catch (error: Exception) {
            Log.w("NativeScreens", "An image didn't load: ${source.take(80)}", error)
            null
        }
    }

    private fun decode(source: String): ImageBitmap? {
        val bytes = when {
            source.startsWith("data:") -> Base64.decode(source.substringAfter(','), Base64.DEFAULT)

            source.startsWith("https://") || source.startsWith("http://") -> {
                val connection = URL(source).openConnection() as HttpURLConnection
                connection.connectTimeout = 15_000
                connection.readTimeout = 30_000
                try {
                    if (connection.responseCode !in 200..299) return null
                    if (connection.contentLengthLong > MAX_IMAGE_BYTES) return null
                    connection.inputStream.use { readBounded(it, MAX_IMAGE_BYTES) } ?: return null
                } finally {
                    connection.disconnect()
                }
            }

            else -> return null
        }

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / sample > LONGEST_SIDE) sample *= 2
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
    }

    private fun readBounded(input: InputStream, limit: Int): ByteArray? {
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(8 * 1024)
        var total = 0
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > limit) return null
            output.write(buffer, 0, read)
        }
        return output.toByteArray()
    }
}
