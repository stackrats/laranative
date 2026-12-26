import AVFoundation
import AudioToolbox
import UIKit

extension Functions {
    /// The device itself: what it is, its battery, its vibration and its flashlight.
    enum Device {
        /// `Device.GetId`: id, this app's own for the phone, which stays until every app from the
        /// same developer is deleted from it (null in the moments after a restart before it's
        /// unlocked).
        static func id(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                call.answer(["id": UIDevice.current.identifierForVendor?.uuidString])
            }
        }

        /// `Device.GetInfo`: info, with name, model (such as `iPhone17,3`), platform and
        /// operatingSystem (`ios`), osVersion, manufacturer, isVirtual (on the simulator), and
        /// webViewVersion, which is iOS's, as WebKit comes with it.
        static func info(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                let device = UIDevice.current
                #if targetEnvironment(simulator)
                    let simulator = true
                #else
                    let simulator = false
                #endif
                let info: [String: Any] = [
                    "name": device.name,
                    "model": model(),
                    "platform": "ios",
                    "operatingSystem": "ios",
                    "osVersion": device.systemVersion,
                    "manufacturer": "Apple",
                    "isVirtual": simulator,
                    "webViewVersion": device.systemVersion,
                ]
                call.answer(["info": info])
            }
        }

        /// `Device.GetBatteryInfo`: info, with batteryLevel (0 to 1, or -1 where iOS can't tell, as
        /// on the simulator) and isCharging (or full, on the charger).
        static func battery(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                let device = UIDevice.current
                device.isBatteryMonitoringEnabled = true
                let info: [String: Any] = [
                    "batteryLevel": Double(device.batteryLevel),
                    "isCharging": device.batteryState == .charging || device.batteryState == .full,
                ]
                call.answer(["info": info])
            }
        }

        /// `Device.Vibrate`: a short one. (iPhones without a vibrator, and the simulator, don't.)
        static func vibrate(_ call: FunctionCall) throws {
            AudioServicesPlaySystemSound(kSystemSoundID_Vibrate)
            call.answer()
        }

        /// `Device.Flashlight`: on, or off.
        static func flashlight(_ call: FunctionCall) throws {
            let on = call.bool("on") ?? false
            try torch(call) { _ in on }
        }

        /// `Device.ToggleFlashlight`: on if it was off, and off if it was on. Answers on: whether
        /// it's on now.
        static func toggleFlashlight(_ call: FunctionCall) throws {
            try torch(call) { on in !on }
        }

        /// Set the flashlight as `wanted` says, given whether it's on, and answer whether it's on now.
        private static func torch(_ call: FunctionCall, _ wanted: (Bool) -> Bool) throws {
            guard let camera = AVCaptureDevice.default(for: .video), camera.hasTorch else {
                throw FunctionError("UNAVAILABLE", "This device has no flashlight")
            }
            do {
                try camera.lockForConfiguration()
                defer { camera.unlockForConfiguration() }
                let on = wanted(camera.torchMode == .on)
                if on {
                    try camera.setTorchModeOn(level: AVCaptureDevice.maxAvailableTorchLevel)
                } else {
                    camera.torchMode = .off
                }
                call.answer(["on": on])
            } catch {
                throw FunctionError("UNAVAILABLE", "The flashlight is busy: \(error.localizedDescription)")
            }
        }

        /// The model's identifier, such as `iPhone17,3`: the hardware's, or on the simulator, the
        /// one it simulates.
        private static func model() -> String {
            if let simulated = ProcessInfo.processInfo.environment["SIMULATOR_MODEL_IDENTIFIER"] { return simulated }
            var system = utsname()
            uname(&system)
            return withUnsafeBytes(of: &system.machine) { bytes in
                String(decoding: bytes.prefix { $0 != 0 }, as: UTF8.self)
            }
        }
    }
}
