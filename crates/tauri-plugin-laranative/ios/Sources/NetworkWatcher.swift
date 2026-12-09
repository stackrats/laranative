import Foundation
import Network

/// Tells the app when the phone goes online or offline, as the native event
/// `LaraNative\Network\Changed` with `{connected, type}`, so work waiting on the network, such as
/// an outbox, can go as soon as it's back instead of at its next retry.
enum NetworkWatcher {
    static let changed = "LaraNative\\Network\\Changed"

    private static let monitor = NWPathMonitor()
    private static let queue = DispatchQueue(label: "LaraNative.NetworkWatcher")
    private static var watching = false
    /// What the app was told last, to tell it only of changes (on `queue`).
    private static var told: (Bool, String)?

    static func start() {
        queue.async {
            if watching { return }
            watching = true
            monitor.pathUpdateHandler = { path in
                let connected = path.status == .satisfied
                let type = connected ? kind(path) : "none"
                if let told = told, told == (connected, type) { return }
                told = (connected, type)
                EventSink.send(changed, ["connected": connected, "type": type])
            }
            monitor.start(queue: queue)
        }
    }

    /// How `path` reaches the network: `wifi`, `cellular`, `ethernet` or `unknown`.
    static func kind(_ path: NWPath) -> String {
        if path.usesInterfaceType(.wifi) { return "wifi" }
        if path.usesInterfaceType(.cellular) { return "cellular" }
        if path.usesInterfaceType(.wiredEthernet) { return "ethernet" }
        return "unknown"
    }
}
