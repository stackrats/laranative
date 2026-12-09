import UIKit

/// Whether the app's Info.plist explains why it asks for `key`'s permission, such as
/// `NSCameraUsageDescription`.
public func hasUsageDescription(_ key: String) -> Bool {
    (Bundle.main.object(forInfoDictionaryKey: key) as? String)?.isEmpty == false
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
