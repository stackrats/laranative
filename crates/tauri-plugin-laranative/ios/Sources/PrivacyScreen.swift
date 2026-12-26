import UIKit

/// `System.PrivacyScreen`: the app covered whenever the owner is on their way out of it, and so in
/// the list of recent apps, where iOS shows a picture of it. The cover is a window of its own, over
/// the app's alerts and pickers too. iOS lets no app stop a screenshot.
enum PrivacyScreen {
    /// What hears the app come and go, while it's private. On the main thread, as the cover is.
    private static var observers: [NSObjectProtocol] = []
    private static var cover: UIWindow?

    static func set(_ call: FunctionCall) {
        let on = call.bool("on") ?? false
        DispatchQueue.main.async {
            if on { start() } else { stop() }
            call.answer()
        }
    }

    private static func start() {
        guard observers.isEmpty else { return }
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: .main) { _ in
                hide()
            },
            center.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
                show()
            },
        ]
        if UIApplication.shared.applicationState != .active { hide() }
    }

    private static func stop() {
        for observer in observers { NotificationCenter.default.removeObserver(observer) }
        observers = []
        show()
    }

    private static func hide() {
        guard cover == nil,
            let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first
        else { return }
        let window = UIWindow(windowScene: scene)
        window.windowLevel = .alert + 1
        window.rootViewController = Cover()
        window.isHidden = false
        cover = window
    }

    private static func show() {
        cover?.isHidden = true
        cover = nil
    }

    /// Plain, in the phone's light or dark, and turned as the app is.
    private final class Cover: UIViewController {
        override var supportedInterfaceOrientations: UIInterfaceOrientationMask { SystemUi.orientations }

        override func viewDidLoad() {
            super.viewDidLoad()
            view.backgroundColor = .systemBackground
        }
    }
}
