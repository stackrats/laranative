import Foundation
import Tauri
import UIKit
import WebKit

class ListenArgs: Decodable {
    let channel: Channel
}

/// Runs native functions for Rust, as the Android plugin does: Rust calls `call` with a function's
/// name and parameters, and `listen` once with a channel that events go back through.
class LaraNativePlugin: Plugin {

    /// The app's web view, to read what each page asks of the status bar.
    private weak var webView: WKWebView?

    /// Native screens, drawn over the web view while the page holds one.
    private lazy var screens = NativeScreens(webView: { [weak self] in self?.webView })

    override init() {
        super.init()
        _ = Functions.registered
        BackgroundWork.register()
    }

    override func load(webview: WKWebView) {
        super.load(webview: webview)
        webView = webview
        webview.allowsBackForwardNavigationGestures = true
    }

    /// Light or dark status bar text, as the page asks with its `color-scheme` or `theme-color`
    /// meta tag; without either, as the system's theme. Rust calls it as each page loads.
    @objc public func matchSystemBars(_ invoke: Invoke) {
        DispatchQueue.main.async {
            guard let webView = self.webView else {
                invoke.resolve()
                return
            }
            let page = webView.url
            webView.evaluateJavaScript(pageSchemeScript) { result, _ in
                defer { invoke.resolve() }
                guard webView.url == page else { return }
                let style: UIUserInterfaceStyle
                switch result as? String {
                case "dark": style = .dark
                case "light": style = .light
                default: style = .unspecified
                }
                self.screens.matchWebAppearance(style)
            }
        }
    }

    /// A page loaded: show the native screen it holds, or the page itself. Rust calls it as each
    /// page loads.
    @objc public func viewPage(_ invoke: Invoke) {
        DispatchQueue.main.async {
            self.screens.matchPage()
            invoke.resolve()
        }
    }

    @objc public func viewConnection(_ invoke: Invoke) {
        let status = rawArgs(invoke)
        DispatchQueue.main.async {
            let answer: JsonObject = ["visible": self.screens.connectionChanged(status)]
            invoke.resolve(answer)
        }
    }

    /// The app's answer to a tap on a native screen: a screen to show.
    @objc public func viewShow(_ invoke: Invoke) {
        let args = rawArgs(invoke)
        DispatchQueue.main.async {
            guard self.screens.isCurrent(from: args["from"] as? String ?? "", request: args["request"] as? Int) else {
                invoke.resolve()
                return
            }
            self.screens.show(
                args["screen"] as? [String: Any] ?? [:],
                url: args["url"] as? String ?? "/",
                navigation: args["navigation"] as? String ?? "push",
                from: args["from"] as? String ?? "",
                refreshParent: args["refresh_parent"] as? Bool ?? false,
                section: args["section"] as? String ?? ""
            )
            invoke.resolve()
        }
    }

    /// The app's answer to a tap on a native screen: its form's fields didn't validate.
    @objc public func viewErrors(_ invoke: Invoke) {
        let args = rawArgs(invoke)
        DispatchQueue.main.async {
            guard self.screens.isCurrent(from: args["screen"] as? String ?? "", request: args["request"] as? Int) else {
                invoke.resolve()
                return
            }
            self.screens.errors(
                from: args["screen"] as? String ?? "", message: args["message"] as? String,
                errors: args["errors"] as? [String: String] ?? [:])
            invoke.resolve()
        }
    }

    /// The app's answer to a tap on a native screen: it failed, with the app's message or none (and
    /// its HTTP status), from no screen when the request came from none, such as for the first.
    @objc public func viewFailed(_ invoke: Invoke) {
        let args = rawArgs(invoke)
        DispatchQueue.main.async {
            guard self.screens.isCurrent(from: args["screen"] as? String ?? "", request: args["request"] as? Int) else {
                invoke.resolve()
                return
            }
            self.screens.failed(
                from: args["screen"] as? String, message: args["message"] as? String,
                status: args["status"] as? Int ?? 0, url: args["url"] as? String ?? "/")
            invoke.resolve()
        }
    }

    /// The app's answer to a tap on a native screen: a page, or a website.
    @objc public func viewWeb(_ invoke: Invoke) {
        let args = rawArgs(invoke)
        DispatchQueue.main.async {
            guard self.screens.isCurrent(from: args["screen"] as? String ?? "", request: args["request"] as? Int) else {
                invoke.resolve()
                return
            }
            self.screens.web(from: args["screen"] as? String ?? "", url: args["url"] as? String ?? "")
            invoke.resolve()
        }
    }

    /// The app's listeners have handled a native event: native screens that reload on it do.
    @objc public func viewEvent(_ invoke: Invoke) {
        let args = rawArgs(invoke)
        DispatchQueue.main.async {
            self.screens.event(args["event"] as? String ?? "")
            invoke.resolve()
        }
    }

    /// The app's answer to a tap on a native screen: done, with nothing to show.
    @objc public func viewIdle(_ invoke: Invoke) {
        let args = rawArgs(invoke)
        DispatchQueue.main.async {
            guard self.screens.isCurrent(from: args["screen"] as? String ?? "", request: args["request"] as? Int) else {
                invoke.resolve()
                return
            }
            self.screens.idle(from: args["screen"] as? String ?? "")
            invoke.resolve()
        }
    }

    /// A command's arguments, as JSONSerialization reads them.
    private func rawArgs(_ invoke: Invoke) -> [String: Any] {
        guard let data = invoke.getRawArgs().data(using: .utf8) else { return [:] }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
    }

    /// Args: name, parameters. Runs the native function `name` (`Functions`), which resolves with
    /// its answer or rejects with its code and message: every function Rust calls comes this way.
    /// Tauri runs commands off the main thread.
    @objc public func call(_ invoke: Invoke) {
        // Read with JSONSerialization, so functions get JSON's own types: NSNumber, [Any], NSNull...
        let args = rawArgs(invoke)
        Functions.run(
            args["name"] as? String ?? "", parameters: args["parameters"] as? [String: Any] ?? [:], invoke: invoke)
    }

    @objc public func listen(_ invoke: Invoke) throws {
        let channel = try invoke.parseArgs(ListenArgs.self).channel
        EventSink.listen { event, payload in
            let message: JsonObject = ["event": event, "payload": payload]
            channel.send(message)
        }
        NetworkWatcher.start()
        invoke.resolve()
        BackgroundWork.listening()
        // What plugins kept for when Rust listens, such as the notification tap that opened the app...
        DispatchQueue.main.async {
            AppWatcher.start()
            NativePlugins.listening()
        }
    }

    /// iOS asks the person by itself the first time the app reaches the local network, showing
    /// the app's NSLocalNetworkUsageDescription, so there's nothing to ask for here.
    @objc public func localNetworkAccess(_ invoke: Invoke) {
        let answer: JsonObject = ["granted": true]
        invoke.resolve(answer)
    }
}

/// Whether the page is dark or light, by its meta tags: "dark", "light", or "" when it doesn't say.
/// The same script runs on Android.
let pageSchemeScript = """
    (() => {
      const meta = (name) => (document.querySelector(`meta[name="${name}"]`)?.content || '').trim().toLowerCase();
      const schemes = meta('color-scheme').split(/[\\s,]+/).filter((word) => word === 'dark' || word === 'light');
      if (schemes.length === 1) return schemes[0];
      const color = meta('theme-color');
      if (!color) return '';
      const probe = document.createElement('i');
      probe.style.color = color;
      document.documentElement.appendChild(probe);
      const channels = (getComputedStyle(probe).color.match(/[\\d.]+/g) || []).map(Number);
      probe.remove();
      if (channels.length < 3) return '';
      const [red, green, blue] = channels;
      return 0.299 * red + 0.587 * green + 0.114 * blue < 128 ? 'dark' : 'light';
    })()
    """

@_cdecl("init_plugin_laranative")
func initPlugin() -> Plugin {
    return LaraNativePlugin()
}
