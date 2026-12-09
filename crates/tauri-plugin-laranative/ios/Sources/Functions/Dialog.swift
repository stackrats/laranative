import UIKit

extension Functions {
    /// Alerts with buttons, and toasts.
    enum Dialog {
        /// What an alert's button sends when it's tapped: its `index` and `label`, and the alert's
        /// `id` (null when it has none).
        static let buttonPressed = "LaraNative\\Dialog\\ButtonPressed"

        /// `Dialog.Alert`: title, message, buttons (their labels: with none, an "OK" in the phone's
        /// language), id. Answers once it shows; the answer comes later, as `buttonPressed`.
        static func alert(_ call: FunctionCall) throws {
            let title = call.string("title") ?? ""
            let message = call.string("message") ?? ""
            let labels = (call.parameters["buttons"] as? [Any] ?? []).compactMap { $0 as? String }
            let id = call.string("id")

            DispatchQueue.main.async {
                guard let presenter = topViewController() else {
                    call.fail(FunctionError("UNAVAILABLE", "There's no screen to show the alert over"))
                    return
                }
                let alert = UIAlertController(
                    title: title.isEmpty ? nil : title, message: message.isEmpty ? nil : message,
                    preferredStyle: .alert)
                for (index, label) in (labels.isEmpty ? [Words.laraNative("laranative_ok")] : labels).enumerated() {
                    alert.addAction(
                        UIAlertAction(title: label, style: .default) { _ in
                            EventSink.send(buttonPressed, ["index": index, "label": label, "id": id])
                        })
                }
                presenter.present(alert, animated: true)
                call.answer()
            }
        }

        /// `Dialog.Toast`: message, duration (`short`, for two seconds, or `long`, for three and a
        /// half, as Android's are).
        static func toast(_ call: FunctionCall) throws {
            let message = try call.required("message")
            let seconds: TimeInterval = call.string("duration") == "long" ? 3.5 : 2
            DispatchQueue.main.async {
                Toast.show(message, for: seconds)
                call.answer()
            }
        }
    }
}

/// A message over the bottom of the app that goes by itself, as a native screen's own messages do,
/// clear of a tab bar, and read out by VoiceOver. A new one takes the place of one still showing.
private enum Toast {
    private static weak var showing: UIView?

    static func show(_ message: String, for seconds: TimeInterval) {
        guard let window = keyWindow() else { return }
        showing?.removeFromSuperview()

        let label = UILabel()
        label.text = message
        label.numberOfLines = 0
        label.textAlignment = .center
        // Subheadline's size, medium, as the text size the owner chose makes it...
        label.font = UIFontMetrics(forTextStyle: .subheadline).scaledFont(for: .systemFont(ofSize: 15, weight: .medium))
        label.adjustsFontForContentSizeCategory = true
        label.translatesAutoresizingMaskIntoConstraints = false

        let toast = UIVisualEffectView(effect: UIBlurEffect(style: .systemMaterial))
        toast.isUserInteractionEnabled = false
        toast.clipsToBounds = true
        toast.layer.cornerCurve = .continuous
        toast.translatesAutoresizingMaskIntoConstraints = false
        toast.contentView.addSubview(label)
        window.addSubview(toast)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: toast.contentView.leadingAnchor, constant: 18),
            label.trailingAnchor.constraint(equalTo: toast.contentView.trailingAnchor, constant: -18),
            label.topAnchor.constraint(equalTo: toast.contentView.topAnchor, constant: 12),
            label.bottomAnchor.constraint(equalTo: toast.contentView.bottomAnchor, constant: -12),
            toast.centerXAnchor.constraint(equalTo: window.centerXAnchor),
            toast.leadingAnchor.constraint(
                greaterThanOrEqualTo: window.safeAreaLayoutGuide.leadingAnchor, constant: 24),
            // Above where a tab bar would be...
            toast.bottomAnchor.constraint(equalTo: window.safeAreaLayoutGuide.bottomAnchor, constant: -72),
        ])
        window.layoutIfNeeded()
        // A capsule, or for a long message, rounded as much as its lines allow.
        toast.layer.cornerRadius = min(toast.bounds.height / 2, 24)
        showing = toast

        toast.alpha = 0
        toast.transform = CGAffineTransform(translationX: 0, y: 16)
        UIView.animate(withDuration: 0.3, delay: 0, usingSpringWithDamping: 0.9, initialSpringVelocity: 0) {
            toast.alpha = 1
            toast.transform = .identity
        }
        UIAccessibility.post(notification: .announcement, argument: message)

        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak toast] in
            guard let toast else { return }
            UIView.animate(withDuration: 0.25, animations: { toast.alpha = 0 }) { _ in toast.removeFromSuperview() }
        }
    }
}
