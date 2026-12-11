import BackgroundTasks
import Foundation

/// The app's time in the background, once the phone is online: `Background.WhenOnline` asks for
/// it, as a processing task that needs the network, under "<bundle id>.laranative.background".
///
/// iOS launches the app in the background for it, so the application starts as it always does.
/// The app's listeners hear `LaraNative\Background\Run`, its queued jobs run, and the runtime
/// says `Background.Finished`, which ends the task. Only apps whose Info.plist permits the task
/// have it: `laranative plugin add background` adds that.
enum BackgroundWork {
    static let run = "LaraNative\\Background\\Run"

    private static let lock = NSLock()
    private static var task: BGTask?
    /// A run that came before the app listened for events, to tell it once it does.
    private static var waiting = false
    /// Whether the app is listening for events, tracked under `lock` to avoid a TOCTOU race.
    private static var isListening = false

    private static var identifier: String? {
        guard let bundle = Bundle.main.bundleIdentifier else { return nil }
        let identifier = "\(bundle).laranative.background"
        let permitted = Bundle.main.object(forInfoDictionaryKey: "BGTaskSchedulerPermittedIdentifiers") as? [String]
        return permitted?.contains(identifier) == true ? identifier : nil
    }

    /// Handle the task when iOS runs it. iOS wants this before the app finishes launching.
    static func register() {
        guard let identifier else { return }
        BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: nil) { task in
            lock.lock()
            BackgroundWork.task = task
            lock.unlock()
            task.expirationHandler = { finish(success: false) }
            tell()
        }
    }

    /// Ask for the task once the phone is online. Asking again replaces the request. Whether iOS
    /// took it: not when the owner turned Background App Refresh off, nor on the simulator, which
    /// has no background tasks. The app's work then waits until it's next open.
    @discardableResult
    static func whenOnline() throws -> Bool {
        guard let identifier else {
            throw FunctionError.notInstalled("Time in the background", plugin: "background")
        }
        let request = BGProcessingTaskRequest(identifier: identifier)
        request.requiresNetworkConnectivity = true
        request.requiresExternalPower = false
        do {
            try BGTaskScheduler.shared.submit(request)
            return true
        } catch BGTaskScheduler.Error.unavailable {
            return false
        } catch {
            throw FunctionError("UNAVAILABLE", "iOS didn't take the background task: \(error.localizedDescription)")
        }
    }

    /// The app listens for events now: tell it of a run that came first.
    static func listening() {
        lock.lock()
        isListening = true
        let tellNow = waiting
        waiting = false
        lock.unlock()
        if tellNow { EventSink.send(run, [:]) }
    }

    static func finish(success: Bool) {
        lock.lock()
        let finished = task
        task = nil
        lock.unlock()
        finished?.setTaskCompleted(success: success)
    }

    private static func tell() {
        lock.lock()
        let ready = isListening
        if !ready { waiting = true }
        lock.unlock()
        if ready { EventSink.send(run, [:]) }
    }

    /// `Background.WhenOnline`: answers scheduled, whether iOS took it.
    static func askWhenOnline(_ call: FunctionCall) throws {
        call.answer(["scheduled": try whenOnline()])
    }

    /// `Background.Finished`: ok. The app's listeners and queue are done.
    static func finished(_ call: FunctionCall) throws {
        finish(success: call.bool("ok") ?? true)
        call.answer()
    }
}
