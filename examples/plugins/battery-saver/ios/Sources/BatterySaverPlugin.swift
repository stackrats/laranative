import Foundation
import LaraNative

/// The phone started or stopped saving its battery: `{on}`.
private let changed = "BatterySaver\\Changed"

/// Whether the phone is saving its battery (Low Power Mode): `BatterySaver.Status`, and `changed`
/// when that changes.
final class BatterySaverPlugin: NativePlugin {
    private var observer: NSObjectProtocol?

    func register(_ plugin: PluginContext) {
        plugin.function("BatterySaver.Status") { call in
            call.answer(["on": ProcessInfo.processInfo.isLowPowerModeEnabled])
        }

        // ...and the event, as the phone starts or stops saving.
        observer = NotificationCenter.default.addObserver(
            forName: .NSProcessInfoPowerStateDidChange, object: nil, queue: nil
        ) { _ in
            plugin.send(changed, ["on": ProcessInfo.processInfo.isLowPowerModeEnabled])
        }
    }
}

/// What the app's build links, which the bridge calls as the app starts: the plugin.
@_cdecl("laranative_plugin_battery_saver")
public func laranativeBatterySaverPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(BatterySaverPlugin())
}
