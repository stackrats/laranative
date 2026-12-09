import AuthenticationServices
import SafariServices
import UIKit

extension Functions {
    /// Opening links: in the phone's browser, in Safari over the app, or to sign in elsewhere and
    /// come back as a deep link. Each answers once it's open.
    enum Browser {
        /// `Browser.Open`: url, in the app that opens it: Safari for a website.
        static func open(_ call: FunctionCall) throws {
            let url = try link(call, websites: false)
            DispatchQueue.main.async {
                UIApplication.shared.open(url) { opened in
                    if opened {
                        call.answer()
                    } else {
                        call.fail(FunctionError("UNAVAILABLE", "Nothing on the phone opens \(url.absoluteString)"))
                    }
                }
            }
        }

        /// `Browser.OpenInApp`: url, a website's, in Safari over the app, which the owner closes
        /// to come back.
        static func openInApp(_ call: FunctionCall) throws {
            let url = try link(call, websites: true)
            DispatchQueue.main.async {
                guard let presenter = topViewController() else {
                    call.fail(FunctionError("UNAVAILABLE", "There's no screen to show the website over"))
                    return
                }
                presenter.present(SFSafariViewController(url: url), animated: true)
                call.answer()
            }
        }

        /// `Browser.OpenAuth`: url, a sign-in page whose redirect is to the app's own URL scheme
        /// (the first in its Info.plist). The redirect then reaches the app as any deep link does,
        /// opening its path; nothing does, if the owner cancels.
        static func openAuth(_ call: FunctionCall) throws {
            let url = try link(call, websites: true)
            guard let scheme = appScheme() else {
                throw FunctionError(
                    "NOT_CONFIGURED", "The app has no URL scheme of its own for the sign-in to come back to")
            }
            DispatchQueue.main.async { SignIn.start(url, scheme: scheme, call) }
        }

        /// The call's url: a website's, if `websites`, as Safari opens only those.
        private static func link(_ call: FunctionCall, websites: Bool) throws -> URL {
            let text = try call.required("url")
            guard let url = URL(string: text), let scheme = url.scheme?.lowercased() else {
                throw FunctionError.invalid("\(text) isn't a link")
            }
            if websites, scheme != "https", scheme != "http" {
                throw FunctionError.invalid("\(text) isn't a website's link")
            }
            return url
        }

        /// The first of the app's URL schemes, which its deep links use.
        private static func appScheme() -> String? {
            let types = Bundle.main.object(forInfoDictionaryKey: "CFBundleURLTypes") as? [[String: Any]] ?? []
            return types.lazy.compactMap { ($0["CFBundleURLSchemes"] as? [String])?.first }.first
        }
    }
}

/// A sign-in on a website, in the system's browser sheet, while it's open.
private final class SignIn: NSObject, ASWebAuthenticationPresentationContextProviding {
    private static var current: ASWebAuthenticationSession?
    private static let shared = SignIn()

    static func start(_ url: URL, scheme: String, _ call: FunctionCall) {
        current?.cancel()
        let session = ASWebAuthenticationSession(url: url, callbackURLScheme: scheme) { redirect, _ in
            DispatchQueue.main.async {
                current = nil
                // The system opens the redirect as it would any link to the app, which hands it to
                // the app's deep links...
                if let redirect { UIApplication.shared.open(redirect) }
            }
        }
        session.presentationContextProvider = shared
        current = session
        if session.start() {
            call.answer()
        } else {
            current = nil
            call.fail(FunctionError("UNAVAILABLE", "The sign-in didn't open"))
        }
    }

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        keyWindow() ?? ASPresentationAnchor()
    }
}
