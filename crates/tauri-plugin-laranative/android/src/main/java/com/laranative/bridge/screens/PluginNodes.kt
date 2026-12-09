package com.laranative.bridge.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import com.laranative.bridge.ComponentScope
import com.laranative.bridge.ComponentSize
import com.laranative.bridge.NativeComponents
import org.json.JSONObject

/**
 * The parts of LaraNative's screens that its own plugins draw, and what an app without the plugin
 * shows instead: the plugin's name, and what a node of its type is.
 */
private val NEEDS_PLUGIN = mapOf("map" to ("maps" to "A map"), "video" to ("video" to "A video"))

/**
 * A node a plugin draws ([com.laranative.bridge.NativeComponent]), such as the maps plugin's `map`,
 * sized as the plugin says, with rounded corners. Without the plugin, one of LaraNative's own says
 * how to add it, and any other type shows nothing.
 */
@Composable
internal fun NodeFromPlugin(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val type = node.optString("type")
    val component = NativeComponents[type]
    if (component == null) {
        NEEDS_PLUGIN[type]?.let { (plugin, what) ->
            // ...where the part would be: a video's shape, or a map's height.
            val shaped = if (type == "video") {
                modifier.fillMaxWidth().aspectRatio(node.optDouble("aspect", 16.0 / 9.0).toFloat().coerceIn(0.2f, 5f))
            } else {
                modifier.fillMaxWidth().height(node.optDouble("height", 240.0).dp)
            }
            NeedsPlugin(plugin, what, shaped)
        }
        return
    }
    val sized = when (val size = component.size(node)) {
        is ComponentSize.Height -> modifier.fillMaxWidth().height(size.dp.dp)
        is ComponentSize.Aspect -> modifier.fillMaxWidth().aspectRatio(size.ratio.toFloat().coerceIn(0.2f, 5f))
    }.clip(RoundedCornerShape(16.dp))
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val scope = remember(entry, lifecycle) { ComponentScope(context, lifecycle) { screens.perform(entry, it) } }
    AndroidView(
        factory = { component.create(scope, node) },
        modifier = sized,
        update = { component.update(it, node, scope) },
        onRelease = { component.dispose(it) },
    )
}

/** A part of a screen whose plugin the app doesn't include, saying how to add it. */
@Composable
private fun NeedsPlugin(plugin: String, what: String, modifier: Modifier) {
    Box(
        modifier.clip(RoundedCornerShape(16.dp)).background(MaterialTheme.colorScheme.surfaceContainerHigh)
            .padding(24.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            "$what needs the $plugin plugin: laranative plugin add $plugin",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
    }
}
