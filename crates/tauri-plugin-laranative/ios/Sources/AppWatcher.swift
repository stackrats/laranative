import UIKit

/// Tells the app when the owner leaves it, for another app, the home screen or a locked phone, and
/// when they come back: the native events `LaraNative\System\Paused`, and
/// `LaraNative\System\Resumed` with the `seconds` they were away. The app opening afresh is neither.
enum AppWatcher {
    static let resumed = "LaraNative\\System\\Resumed"
    static let paused = "LaraNative\\System\\Paused"

    /// How long the app has to deal with being left, such as to save: iOS stops an app within
    /// moments of that, unless it asks for longer.
    private static let grace: TimeInterval = 5

    private static var watching = false
    /// When the owner left, in nanoseconds, by the clock that no one can set, which goes on while
    /// the phone sleeps: nil while they're here.
    private static var left: UInt64?

    /// Watch the app from now, on the main thread.
    static func start() {
        if watching { return }
        watching = true
        let center = NotificationCenter.default
        center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
            left = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW)
            askForTime()
            EventSink.send(paused, [:])
        }
        center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in
            guard let since = left else { return }
            left = nil
            let away = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) - since
            EventSink.send(resumed, ["seconds": Int(away / 1_000_000_000)])
        }
    }

    private static func askForTime() {
        var task = UIBackgroundTaskIdentifier.invalid
        let finish = {
            guard task != .invalid else { return }
            UIApplication.shared.endBackgroundTask(task)
            task = .invalid
        }
        task = UIApplication.shared.beginBackgroundTask(withName: "LaraNative.Paused") { finish() }
        DispatchQueue.main.asyncAfter(deadline: .now() + grace, execute: finish)
    }
}
