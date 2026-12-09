import Foundation
import Network

extension Functions {
    /// Whether the phone is online, and how. (`NetworkWatcher` tells the app when it changes.)
    enum Network {
        private static let queue = DispatchQueue(label: "LaraNative.Network")

        /// `Network.Status`: connected, type (`wifi`, `cellular`, `ethernet` or `unknown`),
        /// isExpensive (data that costs, as on most mobile plans), and isConstrained (the owner
        /// asked to save data).
        static func status(_ call: FunctionCall) throws {
            let monitor = NWPathMonitor()
            monitor.pathUpdateHandler = { path in
                monitor.pathUpdateHandler = nil
                monitor.cancel()
                call.answer([
                    "connected": path.status == .satisfied,
                    "type": NetworkWatcher.kind(path),
                    "isExpensive": path.isExpensive,
                    "isConstrained": path.isConstrained,
                ])
            }
            monitor.start(queue: queue)
        }
    }
}
