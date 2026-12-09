import Foundation

/// A plugin: native code an app includes only when it uses it, LaraNative's own (the scanner,
/// notifications...) or anyone else's. Each is a Swift package of its own, in a crate of its own,
/// `laranative-plugin-<name>`, which the app's `native/Cargo.toml` depends on: the app's build
/// links the package, and the bridge registers the plugin as the app starts. Take the crate out,
/// and the plugin's gone, with nothing left that names it.
///
/// The package exports a C function named after the plugin, `laranative_plugin_<name>` (with
/// underscores for hyphens), which makes it:
///
///     final class BatterySaverPlugin: NativePlugin {
///         func register(_ plugin: PluginContext) {
///             plugin.function("BatterySaver.Status") { call in
///                 call.answer(["on": ProcessInfo.processInfo.isLowPowerModeEnabled])
///             }
///         }
///     }
///
///     @_cdecl("laranative_plugin_battery_saver")
///     public func batterySaverPlugin() -> UnsafeMutableRawPointer {
///         exportPlugin(BatterySaverPlugin())
///     }
///
/// Its functions are called by name, as LaraNative's own are, from Rust (`laranative::call`) and Go
/// (`laranative.Call`).
///
/// What it registers is its own: a function that's LaraNative's, or registered by a plugin that came
/// before it, is left out, and the log says whose it is. The bridge registers plugins in order of
/// their names, as Android does, so the same one wins on both.
public protocol NativePlugin: AnyObject {
    /// Register the plugin's functions. Called once, as the app starts.
    func register(_ plugin: PluginContext)

    /// Rust listens for events now: send what came before, such as the notification tap that
    /// opened the app. Called on the main thread.
    func listening()
}

extension NativePlugin {
    public func listening() {}
}

/// What a plugin works with: the bridge's registry of functions, and its events.
public final class PluginContext {
    /// The plugin's name, as `laranative plugin add` has it, such as `battery-saver`.
    public let name: String

    public init(name: String) {
        self.name = name
    }

    /// Register `function` as the bridge function `name`, such as `BatterySaver.Status`: false, and
    /// left out, when it's LaraNative's or another plugin's.
    @discardableResult
    public func function(_ name: String, _ function: @escaping NativeFunction) -> Bool {
        NativeFunctions.register(name, owner: self.name, function)
    }

    /// Send the event `event` with `payload`, to the app's listeners.
    public func send(_ event: String, _ payload: [String: Any?] = [:]) {
        EventSink.send(event, payload)
    }
}

/// `plugin`, handed over from the plugin's C function to the bridge, which keeps it.
public func exportPlugin(_ plugin: NativePlugin) -> UnsafeMutableRawPointer {
    Unmanaged.passRetained(plugin as AnyObject).toOpaque()
}
