import Foundation
import LaraNative
import UIKit
import UserNotifications

/// Where a notification's id and `extra` go in what the phone keeps of it.
private let idKey = "laranative.id"
private let extraKey = "laranative.extra"

/// The events this sends.
private let tapped = "LaraNative\\Notifications\\NotificationTapped"
private let pushReceived = "LaraNative\\Notifications\\PushReceived"

/// Notifications now, later, or every day or week, even with the app closed: `Notifications.*`, with
/// the phone's notification centre. This is its delegate from the app's start, so the tap that opened the app
/// comes too, once Rust listens.
///
/// There's one notification centre to answer, so pushes that arrive or are tapped come here too,
/// though the push plugin registers for them: a push while the app's open is shown and sent as
/// `PushReceived` (`{title, body, data}`), and a push tapped is sent as `NotificationTapped`, with
/// no id of the app's. An app without push gets none.
final class NotificationsPlugin: NSObject, NativePlugin, UNUserNotificationCenterDelegate {
    /// Whether Rust listens yet: taps before then wait.
    private var isListening = false
    private var taps: [[String: Any?]] = []

    override init() {
        super.init()
        UNUserNotificationCenter.current().delegate = self
    }

    func register(_ plugin: PluginContext) {
        plugin.function("Notifications.Show") { call in self.show(call) }
        plugin.function("Notifications.Cancel") { call in
            let ids = (call.parameters["notifications"] as? [NSNumber] ?? []).map { "\(idKey).\($0.intValue)" }
            let center = UNUserNotificationCenter.current()
            center.removePendingNotificationRequests(withIdentifiers: ids)
            center.removeDeliveredNotifications(withIdentifiers: ids)
            call.answer()
        }
        plugin.function("Notifications.Pending") { call in
            UNUserNotificationCenter.current().getPendingNotificationRequests { requests in
                let pending: [Any] = requests.compactMap { request -> [String: Any]? in
                    guard let id = request.content.userInfo[idKey] as? Int else { return nil }
                    return ["id": id, "title": request.content.title, "body": request.content.body]
                }
                call.answer(list: pending)
            }
        }
        plugin.function("Notifications.CheckPermissions") { call in
            UNUserNotificationCenter.current().getNotificationSettings { settings in
                call.answer(["permissionState": state(settings.authorizationStatus)])
            }
        }
        plugin.function("Notifications.RequestPermissions") { call in
            UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { granted, _ in
                call.answer(["permissionState": granted ? "granted" : "denied"])
            }
        }
        plugin.function("Notifications.SetBadge") { call in
            // The count on the app's icon, where the owner allows notifications' badges...
            let count = (call.parameters["count"] as? NSNumber)?.intValue ?? 0
            UNUserNotificationCenter.current().setBadgeCount(count) { _ in call.answer(["supported": true]) }
        }
    }

    /// Rust listens now: the taps that came before, such as the one that opened the app.
    func listening() {
        isListening = true
        for tap in taps { EventSink.send(tapped, tap) }
        taps = []
    }

    /// Show a notification now, at `schedule.at.date` (as JavaScript writes a date), or each time
    /// `schedule.every` comes round, with its `id`, `title`, `body` and `extra`, which a tap brings
    /// back.
    private func show(_ call: FunctionCall) {
        let parameters = call.parameters
        guard let id = (parameters["id"] as? NSNumber)?.intValue else {
            call.fail(FunctionError("INVALID", "A notification needs an id"))
            return
        }
        let content = UNMutableNotificationContent()
        content.title = parameters["title"] as? String ?? ""
        content.body = parameters["body"] as? String ?? ""
        content.sound = .default
        var info: [String: Any] = [idKey: id]
        if let extra = parameters["extra"], !(extra is NSNull),
            let data = try? JSONSerialization.data(withJSONObject: extra, options: [.fragmentsAllowed])
        {
            info[extraKey] = String(decoding: data, as: UTF8.self)
        }
        content.userInfo = info

        var trigger: UNNotificationTrigger?
        let schedule = parameters["schedule"] as? [String: Any]
        if let every = schedule?["every"] as? [String: Any] {
            guard let time = timeOfDay(every) else {
                call.fail(FunctionError.invalid("schedule.every isn't a time of day there is"))
                return
            }
            trigger = UNCalendarNotificationTrigger(dateMatching: time, repeats: true)
        } else if let atObject = schedule?["at"] as? [String: Any],
            let rawDate = atObject["date"], !(rawDate is NSNull)
        {
            guard let date = rawDate as? String, let at = parseDate(date) else {
                call.fail(FunctionError.invalid("schedule.at.date isn't a valid ISO-8601 date"))
                return
            }
            trigger = UNTimeIntervalNotificationTrigger(timeInterval: max(1, at.timeIntervalSinceNow), repeats: false)
        }
        let request = UNNotificationRequest(identifier: "\(idKey).\(id)", content: content, trigger: trigger)
        UNUserNotificationCenter.current().add(request) { error in
            if let error = error {
                call.fail(FunctionError("SHOW_FAILED", error.localizedDescription))
            } else {
                call.answer()
            }
        }
    }

    // MARK: The notification centre's delegate

    /// A notification while the app's open: shown, as on Android, and a push sent to Rust too.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completion: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        if notification.request.trigger is UNPushNotificationTrigger {
            let content = notification.request.content
            var payload: [String: Any?] = ["data": pushData(content.userInfo)]
            if !content.title.isEmpty { payload["title"] = content.title }
            if !content.body.isEmpty { payload["body"] = content.body }
            DispatchQueue.main.async { EventSink.send(pushReceived, payload) }
        }
        completion([.banner, .list, .sound])
    }

    /// A notification tapped, opening the app or bringing it back.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completion: @escaping () -> Void
    ) {
        let info = response.notification.request.content.userInfo
        let tap: [String: Any?]
        if let id = info[idKey] as? Int {
            let extra = (info[extraKey] as? String).flatMap {
                try? JSONSerialization.jsonObject(with: Data($0.utf8), options: [.fragmentsAllowed])
            }
            tap = ["id": id, "data": extra ?? NSNull()]
        } else {
            tap = ["id": -1, "data": pushData(info)]
        }
        DispatchQueue.main.async {
            if self.isListening {
                EventSink.send(tapped, tap)
            } else {
                self.taps.append(tap)
            }
            completion()
        }
    }
}

/// A push's data: what the server sent besides APNs's own `aps`.
private func pushData(_ info: [AnyHashable: Any]) -> [String: Any] {
    var data: [String: Any] = [:]
    for (key, value) in info {
        if let key = key as? String, key != "aps" { data[key] = value }
    }
    return data
}

private func state(_ status: UNAuthorizationStatus) -> String {
    switch status {
    case .authorized, .provisional, .ephemeral: return "granted"
    case .denied: return "denied"
    default: return "prompt"
    }
}

/// A date as JavaScript writes one, `2026-12-04T09:30:15.250Z`, with or without its fraction.
private func parseDate(_ text: String) -> Date? {
    let formatter = ISO8601DateFormatter()
    formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    if let date = formatter.date(from: text) { return date }
    formatter.formatOptions = [.withInternetDateTime]
    return formatter.date(from: text)
}

/// The time of day `hour` and `minute` are, by the clock on the phone, on `weekday` (Monday is 1,
/// and Sunday 7) or every day without one: nil when there's no such time.
private func timeOfDay(_ every: [String: Any]) -> DateComponents? {
    guard let hour = (every["hour"] as? NSNumber)?.intValue, (0...23).contains(hour),
        let minute = (every["minute"] as? NSNumber)?.intValue, (0...59).contains(minute)
    else { return nil }
    var time = DateComponents(hour: hour, minute: minute)
    if let weekday = (every["weekday"] as? NSNumber)?.intValue {
        guard (1...7).contains(weekday) else { return nil }
        // iOS counts from Sunday, 1...
        time.weekday = weekday % 7 + 1
    }
    return time
}

@_cdecl("laranative_plugin_notifications")
public func laranativeNotificationsPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(NotificationsPlugin())
}
