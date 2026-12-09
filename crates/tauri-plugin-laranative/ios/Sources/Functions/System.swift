import UIKit

extension Functions {
    /// The phone's settings for the app. (Keeping the screen awake and holding it upright are the
    /// plugin's own commands, as they change its window: `SystemUi`.)
    enum System {
        /// `System.OpenAppSettings`: the app's page in Settings, where the owner allows what it
        /// was once refused.
        static func openAppSettings(_ call: FunctionCall) throws {
            guard let settings = URL(string: UIApplication.openSettingsURLString) else {
                throw FunctionError("UNAVAILABLE", "There's no settings page for the app")
            }
            DispatchQueue.main.async {
                UIApplication.shared.open(settings)
                call.answer()
            }
        }
    }
}
