import UIKit

/// Whether the app's Info.plist explains why it asks for `key`'s permission, such as
/// `NSCameraUsageDescription`. Not when the description is there for Apple alone, which wants one for
/// code the app has and doesn't use: `laranative` lists those, for an app without the plugin.
public func hasUsageDescription(_ key: String) -> Bool {
    let unused = Bundle.main.object(forInfoDictionaryKey: "LaraNativeUnusedUsage") as? [String] ?? []
    return !unused.contains(key) && (Bundle.main.object(forInfoDictionaryKey: key) as? String)?.isEmpty == false
}

/// The window the app is showing: native screens' own, or Tauri's with the web view.
public func keyWindow() -> UIWindow? {
    let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap { $0.windows }
    return windows.first { $0.isKeyWindow } ?? windows.first
}

/// The view controller to show something over: the top of the key window's.
public func topViewController() -> UIViewController? {
    var top = keyWindow()?.rootViewController
    while let presented = top?.presentedViewController, !presented.isBeingDismissed { top = presented }
    return top
}
