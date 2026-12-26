package com.laranative.bridge

import android.os.SystemClock
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import org.json.JSONObject

/**
 * Tells the app when the owner leaves it, for another app, the home screen or a locked phone, and
 * when they come back: the native events `LaraNative\System\Paused`, and
 * `LaraNative\System\Resumed` with the `seconds` they were away. It's all the app's screens
 * together, so turning the phone, or one of the app's screens taking another's place, is neither;
 * nor is the app opening afresh.
 */
object AppWatcher : DefaultLifecycleObserver {
    const val RESUMED = "LaraNative\\System\\Resumed"
    const val PAUSED = "LaraNative\\System\\Paused"

    private var watching = false

    /** When the owner left, by the clock that no one can set: null while they're here. */
    private var left: Long? = null

    /** Watch the app from now, on the main thread. */
    fun start() {
        if (watching) return
        watching = true
        ProcessLifecycleOwner.get().lifecycle.addObserver(this)
    }

    override fun onStart(owner: LifecycleOwner) {
        val away = SystemClock.elapsedRealtime() - (left ?: return)
        left = null
        EventSink.send(RESUMED, JSONObject().put("seconds", away / 1000))
    }

    override fun onStop(owner: LifecycleOwner) {
        left = SystemClock.elapsedRealtime()
        EventSink.send(PAUSED, JSONObject())
    }
}
