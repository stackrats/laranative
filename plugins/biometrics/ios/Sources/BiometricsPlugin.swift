import Foundation
import LaraNative
import LocalAuthentication

/// Face ID and Touch ID, or the passcode: `Biometrics.*`, with LocalAuthentication.
final class BiometricsPlugin: NativePlugin {
    func register(_ plugin: PluginContext) {
        plugin.function("Biometrics.Status") { call in self.status(call) }
        plugin.function("Biometrics.Prompt") { call in self.prompt(call) }
    }

    /// Whether a face or finger is enrolled, and which: 1 Touch ID, 2 Face ID, 3 Optic ID.
    private func status(_ call: FunctionCall) {
        let context = LAContext()
        var error: NSError?
        let available = context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &error)
        let kind: Int
        switch context.biometryType {
        case .touchID: kind = 1
        case .faceID: kind = 2
        case .opticID: kind = 3
        default: kind = 0
        }
        var answer: [String: Any?] = ["isAvailable": available, "biometryType": kind]
        if let error = error { answer["error"] = error.localizedDescription }
        call.answer(answer)
    }

    /// Ask the owner to confirm, saying why. With `allowDeviceCredential`, the passcode will do.
    private func prompt(_ call: FunctionCall) {
        let parameters = call.parameters
        let context = LAContext()
        if let cancel = parameters["cancelTitle"] as? String { context.localizedCancelTitle = cancel }
        let policy: LAPolicy =
            parameters["allowDeviceCredential"] as? Bool ?? true
            ? .deviceOwnerAuthentication : .deviceOwnerAuthenticationWithBiometrics
        let given = parameters["reason"] as? String ?? ""
        let reason = given.isEmpty ? words("laranative_biometrics_reason") : given
        context.evaluatePolicy(policy, localizedReason: reason) { success, error in
            if success {
                call.answer()
                return
            }
            let code: String
            switch (error as? LAError)?.code {
            case .userCancel?: code = "userCancel"
            case .systemCancel?: code = "systemCancel"
            case .appCancel?: code = "appCancel"
            case .authenticationFailed?: code = "authenticationFailed"
            case .userFallback?: code = "userFallback"
            case .biometryNotAvailable?: code = "biometryNotAvailable"
            case .biometryNotEnrolled?: code = "biometryNotEnrolled"
            case .biometryLockout?: code = "biometryLockout"
            case .passcodeNotSet?: code = "passcodeNotSet"
            default: code = "authenticationFailed"
            }
            call.fail(FunctionError(code, error?.localizedDescription ?? "Not confirmed"))
        }
    }
}

@_cdecl("laranative_plugin_biometrics")
public func laranativeBiometricsPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(BiometricsPlugin())
}
