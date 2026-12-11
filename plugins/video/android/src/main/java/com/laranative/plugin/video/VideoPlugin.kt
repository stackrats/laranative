package com.laranative.plugin.video

import android.graphics.Color
import android.net.Uri
import android.view.View
import android.view.ViewGroup
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView
import com.laranative.bridge.ComponentScope
import com.laranative.bridge.ComponentSize
import com.laranative.bridge.NativeComponent
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import org.json.JSONObject
import java.io.File
import java.util.WeakHashMap

/** Videos in native screens (`video` nodes), with Media3's ExoPlayer. */
class VideoPlugin : NativePlugin {
    override fun register(plugin: PluginContext) {
        plugin.component("video", VideoComponent)
    }
}

/** A `video` node: a file on the phone, such as one the camera recorded, or a website's. */
private object VideoComponent : NativeComponent {
    private val observers = WeakHashMap<View, Pair<Lifecycle, LifecycleEventObserver>>()

    override fun size(node: JSONObject) = ComponentSize.Aspect(node.optDouble("aspect", 16.0 / 9.0))

    override fun create(scope: ComponentScope, node: JSONObject): View {
        val view = PlayerView(scope.context).apply {
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
            setBackgroundColor(Color.BLACK)
        }
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE || event == Lifecycle.Event.ON_STOP) {
                view.player?.pause()
            }
        }
        scope.lifecycle.addObserver(observer)
        observers[view] = scope.lifecycle to observer
        return view
    }

    /** A new source gets a new player; the same one keeps playing. */
    override fun update(view: View, node: JSONObject, scope: ComponentScope) {
        val playerView = view as PlayerView
        val source = node.optString("src")
        if (playerView.tag == source && playerView.player != null) return
        playerView.player?.release()
        val uri = if (source.startsWith("/")) Uri.fromFile(File(source)) else Uri.parse(source)
        playerView.player = ExoPlayer.Builder(scope.context).build().apply {
            setMediaItem(MediaItem.fromUri(uri))
            repeatMode = if (node.optBoolean("loop")) Player.REPEAT_MODE_ONE else Player.REPEAT_MODE_OFF
            volume = if (node.optBoolean("muted")) 0f else 1f
            playWhenReady = node.optBoolean("autoplay")
            prepare()
        }
        playerView.tag = source
    }

    override fun dispose(view: View) {
        observers.remove(view)?.let { (lifecycle, observer) -> lifecycle.removeObserver(observer) }
        val playerView = view as PlayerView
        playerView.player?.release()
        playerView.player = null
    }
}
