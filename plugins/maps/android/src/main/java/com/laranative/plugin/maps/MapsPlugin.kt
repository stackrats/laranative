package com.laranative.plugin.maps

import android.view.View
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import com.laranative.bridge.ComponentScope
import com.laranative.bridge.ComponentSize
import com.laranative.bridge.NativeComponent
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import org.json.JSONArray
import org.json.JSONObject
import org.maplibre.android.MapLibre
import org.maplibre.android.annotations.MarkerOptions
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.geometry.LatLngBounds
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapView
import java.util.WeakHashMap

/**
 * OpenFreeMap's maps, which need no key: open data from OpenStreetMap, free for any app.
 * (MapLibre draws any style a URL names.)
 */
private const val MAP_STYLE = "https://tiles.openfreemap.org/styles/liberty"

/** Maps with pins in native screens (`map` nodes), with MapLibre. */
class MapsPlugin : NativePlugin {
    override fun register(plugin: PluginContext) {
        plugin.component("map", MapComponent)
    }
}

/** A `map` node: its pins, centred on a place or on the pins, which a tap on a pin's title acts on. */
private object MapComponent : NativeComponent {
    override fun size(node: JSONObject) = ComponentSize.Height(node.optDouble("height", 240.0))

    override fun create(scope: ComponentScope, node: JSONObject): View {
        MapLibre.getInstance(scope.context)
        val view = MapView(scope.context).apply { onCreate(null) }
        // The map runs while the screen's activity does: addObserver replays ON_START/ON_RESUME as needed.
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_START -> view.onStart()
                Lifecycle.Event.ON_RESUME -> view.onResume()
                Lifecycle.Event.ON_PAUSE -> view.onPause()
                Lifecycle.Event.ON_STOP -> view.onStop()
                else -> {}
            }
        }
        scope.lifecycle.addObserver(observer)
        observers[view] = scope.lifecycle to observer
        return view
    }

    override fun update(view: View, node: JSONObject, scope: ComponentScope) {
        val mapView = view as MapView
        mapView.getMapAsync { map ->
            // The style once, and the pins once it's loaded: before then, they don't show...
            if (mapView.tag != MAP_STYLE) {
                mapView.tag = MAP_STYLE
                map.setStyle(MAP_STYLE)
            }
            map.getStyle { show(mapView, map, node, scope) }
        }
    }

    /** The node's pins, and where the map looks: at its place, its pin, or all its pins. */
    private fun show(mapView: MapView, map: MapLibreMap, node: JSONObject, scope: ComponentScope) {
        map.clear()
        val pins = objects(node.optJSONArray("pins")).mapNotNull { pin ->
            validLatLng(pin)?.let { pin to it }
        }
        pins.forEach { (pin, position) ->
            map.addMarker(
                MarkerOptions()
                    .position(position)
                    .title(pin.optString("title").takeIf { it.isNotEmpty() })
                    .snippet(pin.optString("subtitle").takeIf { it.isNotEmpty() }),
            )
        }
        // A pin's title, tapped, does what the pin says...
        map.setOnInfoWindowClickListener { marker ->
            val tapped = pins.getOrNull(map.markers.indexOf(marker))?.first?.optJSONObject("on")
            tapped?.let { scope.perform(it) }
            tapped != null
        }
        val zoom = node.optDouble("zoom", 14.0).takeIf { it.isFinite() } ?: 14.0
        val center = validLatLng(node)
        when {
            center != null ->
                map.cameraPosition = CameraPosition.Builder().target(center).zoom(zoom).build()

            pins.size == 1 ->
                map.cameraPosition = CameraPosition.Builder().target(pins[0].second).zoom(zoom).build()

            pins.size > 1 -> {
                val distinct = pins.map { it.second }.distinct()
                if (distinct.size == 1) {
                    map.cameraPosition = CameraPosition.Builder().target(distinct[0]).zoom(zoom).build()
                } else {
                    mapView.post {
                        runCatching {
                            val bounds = LatLngBounds.Builder()
                            distinct.forEach(bounds::include)
                            map.moveCamera(CameraUpdateFactory.newLatLngBounds(bounds.build(), 96))
                        }
                    }
                }
            }
        }
    }

    private fun validLatLng(json: JSONObject): LatLng? {
        if (!json.has("latitude") || !json.has("longitude")) return null
        val lat = json.optDouble("latitude", Double.NaN)
        val lng = json.optDouble("longitude", Double.NaN)
        if (!lat.isFinite() || !lng.isFinite() || lat !in -90.0..90.0 || lng !in -180.0..180.0) return null
        return LatLng(lat, lng)
    }

    override fun dispose(view: View) {
        observers.remove(view)?.let { (lifecycle, observer) -> lifecycle.removeObserver(observer) }
        val mapView = view as MapView
        mapView.onPause()
        mapView.onStop()
        mapView.onDestroy()
    }

    /** What each map listens to its screen's lifecycle with. */
    private val observers = WeakHashMap<View, Pair<Lifecycle, LifecycleEventObserver>>()

    private fun objects(array: JSONArray?): List<JSONObject> =
        (0 until (array?.length() ?: 0)).mapNotNull { array?.optJSONObject(it) }
}
