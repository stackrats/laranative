import Foundation
import LaraNative
import ObjectiveC.runtime
import UIKit
import UserNotifications

/// The event this sends: the phone has a push token for the app, new or changed.
private let tokenGenerated = "LaraNative\\Push\\TokenGenerated"

/// Push from the app's server, through APNs: `Notifications.RegisterForPush` and the rest. The token
/// comes to the app's delegate, which this hooks into, as Firebase does. Pushes that arrive or are
/// tapped come to the notification centre's delegate, which is the notifications plugin's, so they're
/// sent from there.
final class PushPlugin: NativePlugin {
    /// Calls waiting for APNs's token. On the main thread.
    private var registering: [FunctionCall] = []

    func register(_ plugin: PluginContext) {
        if Thread.isMainThread {
            AppDelegateHooks.install(plugin: self)
        } else {
            DispatchQueue.main.async { AppDelegateHooks.install(plugin: self) }
        }
        plugin.function("Notifications.PushConfigured") { call in
            // APNs needs nothing of the app's but its entitlement, which shows when registering...
            call.answer(["configured": true])
        }
        plugin.function("Notifications.RegisterForPush") { call in
            UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { granted, _ in
                guard granted else {
                    call.fail(FunctionError("PERMISSION_DENIED", "The app may not show notifications"))
                    return
                }
                DispatchQueue.main.async { self.register(call) }
            }
        }
        plugin.function("Notifications.UnregisterForPush") { call in
            DispatchQueue.main.async {
                UIApplication.shared.unregisterForRemoteNotifications()
                call.answer()
            }
        }
    }

    /// Ask APNs for the app's token: it comes to the app's delegate, which LaraNative hooks into.
    private func register(_ call: FunctionCall) {
        AppDelegateHooks.install(plugin: self)
        registering.append(call)
        UIApplication.shared.registerForRemoteNotifications()
        // A simulator, or a phone with no network, may never answer...
        DispatchQueue.main.asyncAfter(deadline: .now() + 30) { [weak self] in
            guard let self = self, self.registering.contains(where: { $0 === call }) else { return }
            self.registering.removeAll { $0 === call }
            call.fail(FunctionError("PUSH_FAILED", "APNs gave no push token"))
        }
    }

    func registered(_ token: Data) {
        let hex = token.map { String(format: "%02x", $0) }.joined()
        for call in registering { call.answer(["deviceToken": hex]) }
        registering = []
        EventSink.send(tokenGenerated, ["token": hex])
    }

    func failedToRegister(_ error: Error) {
        for call in registering { call.fail(FunctionError("PUSH_FAILED", error.localizedDescription)) }
        registering = []
    }
}

/// APNs answers the app's delegate, which is Tauri's: LaraNative adds its own answers to it,
/// passing each on to what the delegate had, as Firebase does.
private enum AppDelegateHooks {
    static weak var plugin: PushPlugin?
    static var installed = false

    static func install(plugin: PushPlugin) {
        self.plugin = plugin
        guard !installed, let delegate = UIApplication.shared.delegate else { return }
        installed = true
        let type: AnyClass = Swift.type(of: delegate)

        let registered = #selector(
            UIApplicationDelegate.application(_:didRegisterForRemoteNotificationsWithDeviceToken:))
        typealias Registered = @convention(c) (AnyObject, Selector, UIApplication, NSData) -> Void
        let before = class_getInstanceMethod(type, registered).map(method_getImplementation)
        let onRegistered: @convention(block) (AnyObject, UIApplication, NSData) -> Void = { this, application, token in
            AppDelegateHooks.plugin?.registered(token as Data)
            if let before = before { unsafeBitCast(before, to: Registered.self)(this, registered, application, token) }
        }
        hook(type, registered, imp_implementationWithBlock(onRegistered), had: before != nil)

        let failed = #selector(UIApplicationDelegate.application(_:didFailToRegisterForRemoteNotificationsWithError:))
        typealias Failed = @convention(c) (AnyObject, Selector, UIApplication, NSError) -> Void
        let beforeFailed = class_getInstanceMethod(type, failed).map(method_getImplementation)
        let onFailed: @convention(block) (AnyObject, UIApplication, NSError) -> Void = { this, application, error in
            AppDelegateHooks.plugin?.failedToRegister(error)
            if let before = beforeFailed { unsafeBitCast(before, to: Failed.self)(this, failed, application, error) }
        }
        hook(type, failed, imp_implementationWithBlock(onFailed), had: beforeFailed != nil)

        // UIKit notes which answers a delegate has as it's set: set again, it sees these...
        UIApplication.shared.delegate = nil
        UIApplication.shared.delegate = delegate
    }

    private static func hook(_ type: AnyClass, _ selector: Selector, _ implementation: IMP, had: Bool) {
        if had {
            class_replaceMethod(type, selector, implementation, "v@:@@")
        } else {
            class_addMethod(type, selector, implementation, "v@:@@")
        }
    }
}

@_cdecl("laranative_plugin_push")
public func laranativePushPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(PushPlugin())
}
