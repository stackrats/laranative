package com.laranative.bridge

import android.media.AudioAttributes
import android.media.MediaPlayer
import com.laranative.bridge.functions.onMain
import org.json.JSONObject
import java.io.File

/**
 * `Audio.Play` and `Audio.Stop`: a voice recording, played back once it's ready, and stopped. One
 * plays at a time, and none once the app's in the background.
 */
internal object NativeAudio {
    private var player: MediaPlayer? = null
    private var preparing: Reply? = null

    /** `Audio.Play`: answers once the recording at `path` is playing. */
    fun play(parameters: JSONObject): Any {
        val path = parameters.optString("path")
        return answerLater { reply -> onMain { play(path, reply) } }
    }

    /** On the main thread. */
    private fun play(path: String, reply: Reply) {
        stop()
        val file = File(path)
        if (!file.isFile) {
            reply.fail("FILE_NOT_FOUND", "The voice recording is unavailable")
            return
        }
        val current = MediaPlayer()
        player = current
        preparing = reply
        try {
            current.setAudioAttributes(
                AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build(),
            )
            current.setDataSource(file.path)
            current.setOnPreparedListener {
                if (player === current) {
                    try {
                        current.start()
                        preparing = null
                        reply.answer()
                    } catch (_: IllegalStateException) {
                        stop("The recording couldn't be played")
                    }
                }
            }
            current.setOnCompletionListener { if (player === current) stop() }
            current.setOnErrorListener { _, _, _ ->
                if (player === current) stop("The recording couldn't be played")
                true
            }
            current.prepareAsync()
        } catch (_: Exception) {
            stop("The recording couldn't be opened")
        }
    }

    /** Stop what's playing, and fail a recording that was getting ready. On the main thread. */
    fun stop(message: String = "Playback cancelled") {
        val previous = player
        player = null
        previous?.release()
        preparing?.fail("PLAYBACK_FAILED", message)
        preparing = null
    }
}
