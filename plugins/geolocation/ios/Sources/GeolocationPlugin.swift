import CoreLocation
import Foundation
import LaraNative
import UIKit

/// The phone moved, while the app follows it: its `timestamp`, and its `coords`.
private let moved = "LaraNative\\Geolocation\\Moved"

/// Where the phone is, and where it goes while the app's open: `Geolocation.*`, with CoreLocation,
/// asking while the app's in use.
final class GeolocationPlugin: NSObject, NativePlugin, CLLocationManagerDelegate {
    /// Made on the main thread, which its delegate's calls come on.
    private var locations: CLLocationManager?
    /// Calls waiting for the owner to answer whether the app may know.
    private var asking: [FunctionCall] = []
    /// Calls waiting for a position, and when each gives up.
    private var locating: [(call: FunctionCall, deadline: Date)] = []

    /// What follows the phone, while the app does: a location manager of its own, so a position
    /// asked for meanwhile changes nothing. On the main thread.
    private var follower: CLLocationManager?
    /// The least time between two moves, in seconds, when the app was last told of one (by how long
    /// the phone's been on, which no one can set), and the one it's yet to be told of.
    private var interval: TimeInterval = 0
    private var told: TimeInterval?
    private var next: DispatchWorkItem?

    func register(_ plugin: PluginContext) {
        plugin.function("Geolocation.Watch") { call in
            guard hasUsageDescription("NSLocationWhenInUseUsageDescription") else {
                call.fail(FunctionError.notInstalled("Location", plugin: "geolocation"))
                return
            }
            guard CLLocationManager.locationServicesEnabled() else {
                call.fail(FunctionError("LOCATION_DISABLED", "Turn on location services to follow your position"))
                return
            }
            DispatchQueue.main.async { self.follow(call) }
        }
        plugin.function("Geolocation.StopWatching") { call in
            DispatchQueue.main.async {
                self.unfollow()
                call.answer()
            }
        }
        // While the owner's away, following rests...
        let center = NotificationCenter.default
        center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
            self.follower?.stopUpdatingLocation()
        }
        center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in
            self.follower?.startUpdatingLocation()
        }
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

    /// Send `moved` each time the phone's gone `distance` metres, and no more often than every
    /// `interval` milliseconds, until `unfollow`.
    private func follow(_ call: FunctionCall) {
        unfollow()
        let manager = CLLocationManager()
        guard [.authorizedWhenInUse, .authorizedAlways].contains(manager.authorizationStatus) else {
            call.fail(FunctionError("PERMISSION_DENIED", "The app may not use the phone's location"))
            return
        }
        manager.delegate = self
        manager.desiredAccuracy =
            call.bool("enableHighAccuracy") ?? true ? kCLLocationAccuracyBest : kCLLocationAccuracyHundredMeters
        let distance = call.number("distance") ?? 0
        manager.distanceFilter = distance > 0 ? distance : kCLDistanceFilterNone
        manager.pausesLocationUpdatesAutomatically = false
        interval = max(call.number("interval") ?? 1_000, 0) / 1_000
        follower = manager
        manager.startUpdatingLocation()
        call.answer()
    }

    private func unfollow() {
        follower?.stopUpdatingLocation()
        follower?.delegate = nil
        follower = nil
        next?.cancel()
        next = nil
        told = nil
    }

    /// Tell the app the phone's at `location`: now, or once `interval` has passed since it was last
    /// told, unless the phone's somewhere else by then.
    private func tell(_ location: CLLocation) {
        next?.cancel()
        let tell = DispatchWorkItem { [weak self] in
            guard let self = self else { return }
            self.next = nil
            self.told = ProcessInfo.processInfo.systemUptime
            EventSink.send(moved, self.position(location))
        }
        let wait = told.map { $0 + interval - ProcessInfo.processInfo.systemUptime } ?? 0
        if wait <= 0 {
            tell.perform()
        } else {
            next = tell
            DispatchQueue.main.asyncAfter(deadline: .now() + wait, execute: tell)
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
        if manager === follower {
            if last.horizontalAccuracy >= 0 { tell(last) }
            return
        }
        let answer = position(last)
        for waiting in locating { waiting.call.answer(answer) }
        locating = []
    }

    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        // One that follows the phone tries again by itself...
        if manager === follower { return }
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
