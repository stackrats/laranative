import CoreLocation
import Foundation
import LaraNative

/// Where the phone is: `Geolocation.*`, with CoreLocation, asking while the app's in use.
final class GeolocationPlugin: NSObject, NativePlugin, CLLocationManagerDelegate {
    /// Made on the main thread, which its delegate's calls come on.
    private var locations: CLLocationManager?
    /// Calls waiting for the owner to answer whether the app may know.
    private var asking: [FunctionCall] = []
    /// Calls waiting for a position, and when each gives up.
    private var locating: [(call: FunctionCall, deadline: Date)] = []

    func register(_ plugin: PluginContext) {
        plugin.function("Geolocation.CheckPermissions") { call in
            DispatchQueue.main.async { call.answer(self.permissions(self.locationManager())) }
        }
        plugin.function("Geolocation.RequestPermissions") { call in
            guard hasUsageDescription("NSLocationWhenInUseUsageDescription") else {
                call.fail(FunctionError.notInstalled("Location", plugin: "geolocation"))
                return
            }
            DispatchQueue.main.async {
                let manager = self.locationManager()
                if manager.authorizationStatus == .notDetermined {
                    self.asking.append(call)
                    manager.requestWhenInUseAuthorization()
                } else {
                    call.answer(self.permissions(manager))
                }
            }
        }
        plugin.function("Geolocation.GetCurrentPosition") { call in
            guard hasUsageDescription("NSLocationWhenInUseUsageDescription") else {
                call.fail(FunctionError.notInstalled("Location", plugin: "geolocation"))
                return
            }
            DispatchQueue.main.async { self.locate(call, self.locationManager()) }
        }
    }

    private func locationManager() -> CLLocationManager {
        if let locations = locations { return locations }
        let manager = CLLocationManager()
        manager.delegate = self
        locations = manager
        return manager
    }

    private func permissions(_ manager: CLLocationManager) -> [String: Any?] {
        let state: String
        switch manager.authorizationStatus {
        case .authorizedWhenInUse, .authorizedAlways: state = "granted"
        case .denied, .restricted: state = "denied"
        default: state = "prompt"
        }
        return ["location": state, "coarseLocation": state]
    }

    /// A position no older than `maximumAge` milliseconds, or a new one within `timeout`.
    private func locate(_ call: FunctionCall, _ manager: CLLocationManager) {
        guard [.authorizedWhenInUse, .authorizedAlways].contains(manager.authorizationStatus) else {
            call.fail(FunctionError("PERMISSION_DENIED", "The app may not use the phone's location"))
            return
        }
        let maximumAge = call.number("maximumAge") ?? 0
        if let last = manager.location, -last.timestamp.timeIntervalSinceNow * 1_000 <= maximumAge {
            call.answer(position(last))
            return
        }
        let rawTimeout = call.number("timeout") ?? 20_000
        let timeout = min(max(rawTimeout.isFinite ? rawTimeout : 20_000, 250), 60_000)
        let deadline = Date().addingTimeInterval(timeout / 1_000)
        locating.append((call, deadline))
        manager.desiredAccuracy =
            call.bool("enableHighAccuracy") ?? true ? kCLLocationAccuracyBest : kCLLocationAccuracyHundredMeters
        manager.requestLocation()
        DispatchQueue.main.asyncAfter(deadline: .now() + timeout / 1_000) { [weak self] in
            self?.giveUp(before: Date())
        }
    }

    private func giveUp(before now: Date) {
        let (late, waiting) = (locating.filter { $0.deadline <= now }, locating.filter { $0.deadline > now })
        locating = waiting
        for waiting in late { waiting.call.fail(FunctionError("TIMEOUT", "No position came in time")) }
    }

    private func position(_ location: CLLocation) -> [String: Any?] {
        let measured = location.verticalAccuracy >= 0
        let coordinates: [String: Any] = [
            "latitude": location.coordinate.latitude,
            "longitude": location.coordinate.longitude,
            "accuracy": location.horizontalAccuracy,
            "altitude": measured ? location.altitude as Any : NSNull(),
            "altitudeAccuracy": measured ? location.verticalAccuracy as Any : NSNull(),
            "speed": location.speed >= 0 ? location.speed as Any : NSNull(),
            "heading": location.course >= 0 ? location.course as Any : NSNull(),
        ]
        return ["timestamp": Int64(location.timestamp.timeIntervalSince1970 * 1_000), "coords": coordinates]
    }

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        guard manager.authorizationStatus != .notDetermined else { return }
        let answer = permissions(manager)
        for call in asking { call.answer(answer) }
        asking = []
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let last = locations.last else { return }
        let answer = position(last)
        for waiting in locating { waiting.call.answer(answer) }
        locating = []
    }

    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        // Not known yet, which CoreLocation keeps trying after...
        if (error as? CLError)?.code == .locationUnknown { return }
        for waiting in locating {
            waiting.call.fail(FunctionError("POSITION_UNAVAILABLE", error.localizedDescription))
        }
        locating = []
    }
}

@_cdecl("laranative_plugin_geolocation")
public func laranativeGeolocationPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(GeolocationPlugin())
}
