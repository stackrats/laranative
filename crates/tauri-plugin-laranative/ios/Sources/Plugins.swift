import Foundation

/// The app's plugins: those its build links (laranative-build), each a Swift package that exports
/// `laranative_plugin_<name>`. The bridge registers them as the app starts, and tells them when Rust
/// listens.
enum NativePlugins {
    private static let lock = NSLock()
    private static var plugins: [NativePlugin] = []

    static func add(_ plugin: NativePlugin) {
        lock.lock()
        defer { lock.unlock() }
        plugins.append(plugin)
    }

    /// Rust listens now: each plugin sends what came before. On the main thread.
    static func listening() {
        lock.lock()
        let all = plugins
        lock.unlock()
        for plugin in all { plugin.listening() }
    }
}

/// A plugin's C function, which makes it.
typealias PluginEntry = @convention(c) () -> UnsafeMutableRawPointer?

/// Make and register the plugin of each entry in `entries`, under its name in `names`: the lists the
/// app's build links, in order of the plugins' names, each ending with an empty one, which the
/// bridge's Rust hands over as it sets up. LaraNative's own functions are registered first.
@_cdecl("laranative_bridge_add_plugins")
public func addPlugins(_ entries: UnsafeRawPointer?, _ names: UnsafeRawPointer?) {
    _ = Functions.registered
    guard var entry = entries?.assumingMemoryBound(to: Optional<PluginEntry>.self) else { return }
    var name = names?.assumingMemoryBound(to: Optional<UnsafePointer<CChar>>.self)
    while let make = entry.pointee {
        let called = name?.pointee.map { String(cString: $0) } ?? "a plugin"
        if let made = make(), let plugin = Unmanaged<AnyObject>.fromOpaque(made).takeRetainedValue() as? NativePlugin {
            plugin.register(PluginContext(name: called))
            NativePlugins.add(plugin)
            NSLog("LaraNative: plugin %@", called)
        } else {
            NSLog("LaraNative: the plugin %@'s entry made no NativePlugin", called)
        }
        entry = entry.advanced(by: 1)
        name = name?.advanced(by: 1)
    }
}
