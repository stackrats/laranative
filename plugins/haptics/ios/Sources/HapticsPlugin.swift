import AudioToolbox
import CoreHaptics
import Foundation
import LaraNative
import UIKit

/// Taps and buzzes: `Haptics.*`, with UIKit's feedback generators, and Core Haptics for a buzz
/// of a given length. Each runs on the main thread, then answers.
final class HapticsPlugin: NativePlugin {
    private var engine: CHHapticEngine?

    func register(_ plugin: PluginContext) {
        plugin.function("Haptics.Impact") { call in
            self.onMain(call) {
                let style: UIImpactFeedbackGenerator.FeedbackStyle
                switch call.string("style") {
                case "light": style = .light
                case "heavy": style = .heavy
                case "soft": style = .soft
                case "rigid": style = .rigid
                default: style = .medium
                }
                UIImpactFeedbackGenerator(style: style).impactOccurred()
            }
        }
        plugin.function("Haptics.Notification") { call in
            self.onMain(call) {
                let kind: UINotificationFeedbackGenerator.FeedbackType
                switch call.string("type") {
                case "warning": kind = .warning
                case "error": kind = .error
                default: kind = .success
                }
                UINotificationFeedbackGenerator().notificationOccurred(kind)
            }
        }
        plugin.function("Haptics.Selection") { call in
            self.onMain(call) { UISelectionFeedbackGenerator().selectionChanged() }
        }
        plugin.function("Haptics.Vibrate") { call in
            let milliseconds = call.number("duration") ?? 300
            self.onMain(call) { self.buzz(seconds: min(max(milliseconds, 1), 5_000) / 1_000) }
        }
    }

    /// Do `work` on the main thread, then answer `call`.
    private func onMain(_ call: FunctionCall, _ work: @escaping () -> Void) {
        DispatchQueue.main.async {
            work()
            call.answer()
        }
    }

    /// A buzz `seconds` long, where the phone can play one; else the system's vibration.
    private func buzz(seconds: Double) {
        guard CHHapticEngine.capabilitiesForHardware().supportsHaptics else {
            AudioServicesPlaySystemSound(kSystemSoundID_Vibrate)
            return
        }
        do {
            let engine = try self.engine ?? CHHapticEngine()
            self.engine = engine
            try engine.start()
            let event = CHHapticEvent(
                eventType: .hapticContinuous,
                parameters: [CHHapticEventParameter(parameterID: .hapticIntensity, value: 1)],
                relativeTime: 0, duration: seconds)
            try engine.makePlayer(with: CHHapticPattern(events: [event], parameters: []))
                .start(atTime: CHHapticTimeImmediate)
        } catch {
            AudioServicesPlaySystemSound(kSystemSoundID_Vibrate)
        }
    }
}

@_cdecl("laranative_plugin_haptics")
public func laranativeHapticsPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(HapticsPlugin())
}
