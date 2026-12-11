package com.laranative.bridge.functions

import android.Manifest
import android.content.Context
import android.media.MediaRecorder
import android.os.Build
import androidx.fragment.app.FragmentActivity
import com.laranative.bridge.EventSink
import com.laranative.bridge.NativeError
import com.laranative.bridge.integer
import com.laranative.bridge.string
import org.json.JSONObject
import java.io.File

// The events, as `laranative::microphone` names them...
private const val RECORDED = "LaraNative\\Microphone\\Recorded"
private const val CANCELLED = "LaraNative\\Microphone\\Cancelled"

/**
 * `Microphone.*`: recording audio, such as a voice note, as M4A (AAC). `Microphone.Start` records
 * until `Microphone.Stop`, or for `maxDuration` seconds; then [RECORDED] brings the file's `path`
 * and `mimeType`, with the call's `id`, or [CANCELLED] when there's nothing in it. It goes on with
 * the screen locked, in a [RecordingService].
 */
internal class Microphone(private val activity: FragmentActivity) {
    /** `Microphone.Start`: asks for the microphone first, if it must, and answers once it's recording. */
    fun start(parameters: JSONObject): JSONObject {
        val format = parameters.string("format") ?: "m4a"
        if (format != "m4a") throw NativeError.invalid("Recordings are m4a: $format isn't one this phone makes")
        if (!activity.declares(Manifest.permission.RECORD_AUDIO)) {
            throw NativeError(
                "NOT_INSTALLED",
                "Recording needs the microphone plugin: run `laranative plugin add microphone`",
            )
        }
        if (!activity.allows(Manifest.permission.RECORD_AUDIO)) {
            throw NativeError(
                "PERMISSION_DENIED",
                "The microphone isn't allowed: the phone's settings for the app allow it",
            )
        }
        Recording.start(
            activity.applicationContext,
            parameters.string("id"),
            parameters.string("event")?.ifEmpty { null } ?: RECORDED,
            parameters.integer("maxDuration")?.takeIf { it > 0 },
        )
        return status()
    }

    /** `Microphone.Stop`: the recording ends, and [RECORDED] follows. */
    fun stop(): JSONObject {
        Recording.stop()
        return status()
    }

    fun pause(): JSONObject {
        Recording.pause(true)
        return status()
    }

    fun resume(): JSONObject {
        Recording.pause(false)
        return status()
    }

    /** `Microphone.GetStatus`: `status`, `idle`, `recording` or `paused`. */
    fun status(): JSONObject = JSONObject().put("status", Recording.status())

    /** `Microphone.GetLevel`: how loud it is, as the `level` from 0 to 1, for a level meter. */
    fun level(): JSONObject = JSONObject().put("level", Recording.level())

    /** `Microphone.GetRecording`: the last recording made, as [RECORDED] described it; a null `path` before any. */
    fun recording(): JSONObject =
        Recording.last?.let { JSONObject(it.toString()) } ?: JSONObject().put("path", JSONObject.NULL)
}

/** The recording under way, if any: one at a time, whichever of the app's activities started it. */
private object Recording {
    private var recorder: MediaRecorder? = null
    private var file: File? = null
    private var id: String? = null
    private var event = RECORDED
    private var paused = false
    private var context: Context? = null

    /** The last recording made. */
    @Volatile
    var last: JSONObject? = null

    @Synchronized
    fun start(context: Context, id: String?, event: String, seconds: Int?) {
        if (recorder != null) throw NativeError("BUSY", "The microphone is recording already: stop it first")
        val file = File(cacheFolder(context, "microphone"), newName("recording", "m4a"))
        val recorder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            MediaRecorder(context)
        } else {
            @Suppress("DEPRECATION")
            MediaRecorder()
        }
        try {
            recorder.setAudioSource(MediaRecorder.AudioSource.MIC)
            recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            recorder.setAudioSamplingRate(44_100)
            recorder.setAudioEncodingBitRate(128_000)
            recorder.setAudioChannels(1)
            recorder.setOutputFile(file.absolutePath)
            seconds?.let {
                val millis = (it.toLong() * 1000L).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
                recorder.setMaxDuration(millis)
            }
            // Called on the main thread...
            recorder.setOnInfoListener { which, what, _ ->
                if (what == MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED) finish(which)
            }
            recorder.setOnErrorListener { which, _, _ -> finish(which) }
            recorder.prepare()
            recorder.start()
        } catch (error: Exception) {
            recorder.release()
            file.delete()
            throw NativeError("RECORDING_FAILED", "The microphone couldn't start: ${error.message}")
        }
        this.recorder = recorder
        this.file = file
        this.id = id
        this.event = event
        this.context = context
        paused = false
        // With the screen locked, Android lets only a foreground service use the microphone...
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE ||
            context.granted(Manifest.permission.FOREGROUND_SERVICE_MICROPHONE)
        ) {
            KeepAlive.start(context, RecordingService::class.java)
        }
    }

    @Synchronized
    fun stop() {
        recorder?.let(::finish)
    }

    @Synchronized
    fun pause(pause: Boolean) {
        val recorder = recorder ?: return
        if (pause == paused) return
        if (pause) recorder.pause() else recorder.resume()
        paused = pause
    }

    @Synchronized
    fun status() = when {
        recorder == null -> "idle"
        paused -> "paused"
        else -> "recording"
    }

    /** The loudest it's been since it was last asked, from 0 to 1. */
    @Synchronized
    fun level(): Double {
        val recorder = recorder?.takeIf { !paused } ?: return 0.0
        return (recorder.maxAmplitude / 32_767.0).coerceIn(0.0, 1.0)
    }

    /** End [which], if it's the recording under way, and send it: [CANCELLED] when there's nothing in it. */
    @Synchronized
    private fun finish(which: MediaRecorder) {
        if (which !== recorder) return
        // Stopping fails when nothing was recorded...
        val saved = try {
            which.stop()
            true
        } catch (error: RuntimeException) {
            false
        }
        which.release()
        context?.let { KeepAlive.stop(it, RecordingService::class.java) }
        val file = file
        val id = id ?: JSONObject.NULL
        recorder = null
        this.file = null
        paused = false

        if (saved && file != null && file.length() > 0) {
            val recording = JSONObject().put("path", file.absolutePath).put("mimeType", "audio/mp4").put("id", id)
            last = recording
            EventSink.send(event, recording)
        } else {
            file?.delete()
            EventSink.send(CANCELLED, JSONObject().put("id", id))
        }
    }
}
