import SwiftUI
import UIKit
import WebKit

/// The native event a tap sends, which Rust turns into a request to the app.
private let actionEvent = "LaraNative\\View\\Action"

/// How long a tap waits for the app's answer before giving up: long enough for a person to aim at a
/// code (a scan gives up after two minutes), show a face, or answer a permission prompt.
private let answerTimeout: TimeInterval = 180

/// The screen a page holds, as the bridge puts it there: `{screen, url}` as JSON, or "". The page's
/// own rendering of it, for browsers, is taken out of the accessibility tree under the phone's, or
/// VoiceOver and UI tests find its text beside the screen's. It stays drawn, for the dev console's
/// preview of the webview.
private let pageScreenScript =
    "(() => { const holder = document.getElementById('laranative-screen'); "
    + "if (!holder) return ''; "
    + "if (document.body) { document.body.setAttribute('aria-hidden', 'true'); document.body.inert = true; } "
    + "return holder.textContent; })()"
private let bootstrapPath = "/_laranative/bootstrap"

/// A message to show over a screen, with its button if it has one (`{label, on}`).
struct Notice: Identifiable {
    let id = UUID()
    let text: String
    var action: [String: Any]?
}

/// A native screen on the stack: what the app sent, and what's been typed into it since.
final class ScreenEntry: ObservableObject, Identifiable, Hashable {
    let id: String
    @Published var url: String
    @Published var screen: [String: Any]
    /// Fields' and switches' values, by name.
    @Published var values: [String: Any] = [:]
    private var defaults: [String: Any] = [:]
    /// The fields holding secrets that aren't sign-in passwords, emptied once they're sent.
    private var secrets: Set<String> = []
    /// Fields' errors, by name.
    @Published var errors: [String: String] = [:]
    /// What the phone keeps to itself, as it isn't sent: which disclosures are open, and which tab
    /// and page show where they've no name to be sent as, by the name of the part (`Node.id`). The
    /// same screen loaded again keeps it.
    @Published var local: [String: AnyHashable] = [:]
    /// How many times the screen's been loaded again, which its list animates by.
    @Published private(set) var reloads = 0
    /// Waiting for the app's answer to a tap.
    @Published var busy = false
    @Published var notice: Notice?
    /// Which tap the screen waits on, so a late answer to an earlier one doesn't stop the wait.
    var waitingFor = 0
    /// The pull to refresh waiting for the app's answer.
    var refreshed: CheckedContinuation<Void, Never>?
    /// Rich text fields, which save by themselves, and what each last sent, as JSON text.
    private var richTexts: Set<String> = []
    private var sent: [String: String] = [:]
    /// A save on its way, which the screen doesn't wait on, and the one to send once it's answered.
    var saving = false
    var saveAgain: [String: Any]?
    /// The native events the app's handled while the screen was busy.
    var missed: Set<String> = []
    /// Standing in for a screen that's on its way: a tab's first, or a sheet's, which show as
    /// they're asked for. The app's answer takes its place.
    var placeholder = false
    /// What's typed in the screen's search field, which stays as the screen loads with what it finds.
    @Published var searchText: String
    /// The next rows on their way, by their URL, so they're asked for once.
    var loadingMore: String?
    /// How many times the screen's been loaded somewhere else, such as by a search: its list goes back
    /// to its top.
    @Published private(set) var moved = 0

    init(id: String, url: String, screen: [String: Any]) {
        self.id = id
        self.url = url
        self.screen = screen
        self.searchText = (screen["search"] as? [String: Any])?["value"] as? String ?? ""
        load(screen)
    }

    static func == (left: ScreenEntry, right: ScreenEntry) -> Bool { left.id == right.id }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }

    /// Show `screen`, as the app sent it, with its fields as it filled them. The same screen loaded
    /// again keeps what's been typed into it, such as after a photo's taken.
    func replace(url: String, screen: [String: Any]) {
        let same = url == self.url
        let typed =
            same
            ? values.filter { name, value in
                !richTexts.contains(name) && (defaults[name] as? AnyHashable) != (value as? AnyHashable)
            } : [:]
        // Rich text typed since it last saved stays, for its next save; otherwise the screen's own
        // value, others' edits and all, shows...
        let written =
            same
            ? values.filter { name, value in
                guard richTexts.contains(name), let now = value as? String else { return false }
                return now != sent[name] && now != defaults[name] as? String
            } : [:]
        self.url = url
        self.screen = screen
        loadingMore = nil
        if !same { moved += 1 }
        load(screen)
        for (name, value) in typed.merging(written, uniquingKeysWith: { $1 }) where values[name] != nil {
            values[name] = value
        }
        // What's open, and which tab and page show, is kept too...
        if !same { local = [:] }
        // ...and the change is animated: rows the app added slide in, those it took away slide out,
        // and bars move along. What's unchanged, rich text's text too, stays as it is.
        reloads += 1
        busy = false
        finishRefreshing()
    }

    func finishRefreshing() {
        refreshed?.resume()
        refreshed = nil
    }

    var title: String { screen["title"] as? String ?? "" }

    var interfaceStyle: UIUserInterfaceStyle {
        switch screen["scheme"] as? String {
        case "dark": return .dark
        case "light": return .light
        default: return .unspecified
        }
    }

    private func load(_ screen: [String: Any]) {
        var values: [String: Any] = [:]
        var errors: [String: String] = [:]
        richTexts = []
        collect(screen["body"] as? [Any], &values, &errors)
        secrets = []
        noteSecrets(screen["body"] as? [Any])
        self.values = values
        self.defaults = values
        self.errors = errors
        if let message = screen["message"] as? String, !message.isEmpty {
            notice = Notice(text: message, action: screen["message_action"] as? [String: Any])
        }
    }

    private func noteSecrets(_ nodes: [Any]?) {
        for case let node as [String: Any] in nodes ?? [] {
            if node["type"] as? String == "field", node["input"] as? String == "secret",
                let name = node["name"] as? String
            {
                secrets.insert(name)
            }
            noteSecrets(Self.inner(node))
        }
    }

    /// The nodes `node` holds: its children, its tabs' and its pages.
    static func inner(_ node: [String: Any]) -> [Any] {
        var inner = node["children"] as? [Any] ?? []
        for case let tab as [String: Any] in node["tabs"] as? [Any] ?? [] {
            inner += tab["children"] as? [Any] ?? []
        }
        return inner + (node["pages"] as? [Any] ?? [])
    }

    /// What the rich text fields say now is what's been sent.
    func markSent() {
        for name in richTexts { sent[name] = values[name] as? String ?? "" }
    }

    /// Empty the secrets once they're sent: they needn't stay on the screen, and iOS offers to save
    /// a hidden field's text as a password when the field goes, unless it's empty.
    func forgetSecrets() {
        for name in secrets { values[name] = "" }
    }

    private func collect(_ nodes: [Any]?, _ values: inout [String: Any], _ errors: inout [String: String]) {
        for case let node as [String: Any] in nodes ?? [] {
            let name = node["name"] as? String ?? ""
            switch node["type"] as? String {
            case "field", "select", "radio", "date":
                // A choice not yet made, and a date not yet chosen, are ""...
                values[name] = node["value"] as? String ?? ""
            case "toggle", "checkbox":
                values[name] = node["value"] as? Bool ?? false
            case "richtext":
                // Its delta as JSON text, as it's sent: no middleware trims inside that...
                values[name] = RichText.json(node["value"] as? [Any] ?? [])
                richTexts.insert(name)
            case "segmented":
                values[name] = node["value"] as? String ?? Self.firstValue(node["options"])
            case "slider":
                values[name] = (node["value"] as? NSNumber ?? node["min"] as? NSNumber)?.doubleValue ?? 0
            case "stepper":
                values[name] = (node["value"] as? NSNumber)?.intValue ?? 0
            case "chips":
                // A list of those that are on; with `single`, the one that is, or ""...
                let on = node["value"] as? [String] ?? (node["value"] as? String).map { [$0] } ?? []
                if node["single"] as? Bool == true {
                    values[name] = on.first ?? ""
                } else {
                    values[name] = on
                }
            case "tabs" where !name.isEmpty:
                // ...and a tab's value, and a page's number from 0, only if they've a name to be sent as.
                values[name] = node["value"] as? String ?? Self.firstValue(node["tabs"])
            case "pager" where !name.isEmpty:
                values[name] = (node["value"] as? NSNumber)?.intValue ?? 0
            default:
                break
            }
            if !name.isEmpty, values[name] != nil, let error = node["error"] as? String { errors[name] = error }
            collect(Self.inner(node), &values, &errors)
        }
    }

    /// The first value of a list of choices, or of tabs: what's chosen if nothing else is.
    private static func firstValue(_ list: Any?) -> String {
        ((list as? [Any])?.first as? [String: Any])?["value"] as? String ?? ""
    }
}

/// The stack of native screens, drawn over the web view while there are any; with no web view
/// (`--native-only`), in a window of their own, which is the app's.
///
/// A page that holds a screen (`#laranative-screen`, which the bridge sends when a route answers a
/// page load with one) starts a stack as it loads; any other page ends it. Taps go to Rust as
/// native events, and Rust answers with the commands here: a screen to show, a page, errors.
final class NativeScreens: ObservableObject {
    @Published private(set) var stack: [ScreenEntry] = [] {
        didSet { updateAppearance() }
    }
    /// The screens of the sheet over the stack, while one's open: a stack of its own.
    @Published private(set) var sheet: [ScreenEntry] = [] {
        didSet { updateAppearance() }
    }
    /// The tab showing, by its URL, while the stack is part of a tab bar's.
    @Published private(set) var selectedTab: String?
    /// The other tabs' stacks, as they were left.
    @Published private var tabStacks: [String: [ScreenEntry]] = [:]

    /// The tab bar: the one of the nearest screen down the stack that has one.
    var tabBar: [[String: Any]]? {
        for entry in stack.reversed() {
            if let tabs = entry.screen["tab_bar"] as? [[String: Any]], !tabs.isEmpty { return tabs }
        }
        return nil
    }

    /// The screens of the tab at `url`: the stack, for the one showing.
    func stack(forTab url: String) -> [ScreenEntry] {
        url == selectedTab ? stack : tabStacks[url] ?? []
    }

    /// The screens after a tab's first, as its navigation stack's path.
    func path(forTab url: String) -> [ScreenEntry] {
        Array(stack(forTab: url).dropFirst())
    }

    func setPath(_ path: [ScreenEntry], forTab url: String) {
        if url == selectedTab {
            self.path = path
        } else if let root = tabStacks[url]?.first {
            tabStacks[url] = [root] + path
        }
    }

    /// The sheet's screens after its first, as its navigation stack's path: going back shortens it.
    var sheetPath: [ScreenEntry] {
        get { Array(sheet.dropFirst()) }
        set {
            guard let root = sheet.first else { return }
            let wentBack = newValue.count < sheet.count - 1
            sheet = [root] + newValue
            if wentBack, let current = sheet.last, current.screen["refreshable"] as? Bool == true, !current.busy {
                send(current, ["type": "reload"])
            }
        }
    }

    /// Every screen there is: the stack's, the sheet's, and the other tabs'.
    private var entries: [ScreenEntry] { stack + sheet + tabStacks.values.flatMap { $0 } }

    private func find(_ id: String) -> ScreenEntry? { entries.first { $0.id == id } }
    /// Whether the web view has a page to go back to from the first screen.
    @Published private(set) var rootCanGoBack = false
    /// The tap waiting for its question to be answered: on which screen, and what it does.
    @Published var confirming: (entry: ScreenEntry, action: [String: Any])?
    /// The tap waiting for words, which it sends: on which screen, and what it does.
    @Published var prompting: (entry: ScreenEntry, action: [String: Any])?
    @Published private(set) var connection: [String: Any]?

    func connectionChanged(_ status: [String: Any]) -> Bool {
        let visible = host?.view.isHidden == false && !stack.isEmpty
        if status["state"] as? String == "reset" {
            connection = nil
            hide()
            return visible
        }
        // (The next page may have shown its own screen already, so this hides none.)
        if status["state"] as? String == "left" {
            connection = nil
            return visible
        }
        if status["state"] as? String == "running" {
            let resumed = connection != nil
            connection = nil
            if visible, resumed, let current = stack.last { send(current, ["type": "reload"]) }
        } else {
            if connection == nil {
                for entry in entries {
                    entry.busy = false
                    entry.waitingFor = -1
                    entry.finishRefreshing()
                }
            }
            connection = status
        }
        return visible
    }

    private let webView: () -> WKWebView?
    private var host: ScreensHost?
    /// The screens' own window, in an app with no web view.
    private var window: UIWindow?
    private var webAppearance: UIUserInterfaceStyle = .unspecified
    private var openedWeb = false
    private var screens = 0
    private var taps = 0

    init(webView: @escaping () -> WKWebView?) {
        self.webView = webView
    }

    func matchWebAppearance(_ style: UIUserInterfaceStyle) {
        webAppearance = style
        updateAppearance()
    }

    private func updateAppearance() {
        // The visible native screen owns the appearance, including UIKit's list and navigation
        // controls. A late appearance update from the covered web page must not override it.
        let visible = host?.view.isHidden == false ? sheet.last ?? stack.last : nil
        host?.overrideUserInterfaceStyle = visible?.interfaceStyle ?? .unspecified
        webView()?.window?.overrideUserInterfaceStyle = visible?.interfaceStyle ?? webAppearance
    }

    /// The screens after the first, as the navigation stack's path: going back shortens it.
    var path: [ScreenEntry] {
        get { Array(stack.dropFirst()) }
        set {
            guard let root = stack.first else { return }
            let wentBack = newValue.count < stack.count - 1
            stack = [root] + newValue
            if wentBack, let current = stack.last, current.screen["refreshable"] as? Bool == true, !current.busy {
                send(current, ["type": "reload"])
            }
        }
    }

    /// Show the screen the page that just loaded holds, if it holds one; otherwise, the page.
    func matchPage() {
        guard let webView = webView() else { return }
        if webView.url?.path == bootstrapPath {
            if openedWeb, !stack.isEmpty {
                openedWeb = false
                showHost(true)
            }
            return
        }
        webView.evaluateJavaScript(pageScreenScript) { result, _ in
            guard let text = result as? String, !text.isEmpty,
                let data = text.data(using: .utf8),
                let page = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
            else {
                if self.openedWeb {
                    self.showHost(false)
                } else {
                    self.hide()
                }
                return
            }
            self.start(
                page["screen"] as? [String: Any] ?? [:], url: page["url"] as? String ?? "/",
                canGoBack: webView.canGoBack)
        }
    }

    private func start(_ screen: [String: Any], url: String, canGoBack: Bool) {
        openedWeb = false
        rootCanGoBack = canGoBack
        sheet = []
        tabStacks = [:]
        stack = [entry(url, screen)]
        selectedTab = tabBar.flatMap { Self.showingTab($0, url: url) }
        showHost(true)
    }

    func hide() {
        openedWeb = false
        guard !stack.isEmpty || host?.view.isHidden == false else { return }
        stack = []
        sheet = []
        tabStacks = [:]
        selectedTab = nil
        confirming = nil
        prompting = nil
        showHost(false)
    }

    /// Which of `tabs` a screen at `url` is part of, by its URL: the one marked `selected`, or else
    /// the one whose URL is the longest that the path is, or starts with as a directory; or else the
    /// first. As the app's browser pages choose.
    static func showingTab(_ tabs: [[String: Any]], url: String) -> String? {
        if let marked = tabs.first(where: { $0["selected"] as? Bool == true }) { return marked["url"] as? String }
        func path(_ url: String) -> String {
            var path = URLComponents(string: url)?.path ?? url
            while path.hasSuffix("/") { path.removeLast() }
            return path
        }
        let screenPath = path(url)
        let best = tabs.compactMap { tab -> (String, Int)? in
            guard let tabUrl = tab["url"] as? String else { return nil }
            let tabPath = path(tabUrl)
            let matches = screenPath == tabPath || (!tabPath.isEmpty && screenPath.hasPrefix(tabPath + "/"))
            return matches ? (tabUrl, tabPath.count) : nil
        }.max { $0.1 < $1.1 }
        return best?.0 ?? tabs.first?["url"] as? String
    }

    private func showHost(_ visible: Bool) {
        if visible {
            guard let host = attach() else { return }
            host.view.isHidden = false
        } else {
            host?.view.isHidden = true
        }
        webView()?.accessibilityElementsHidden = visible
        updateAppearance()
    }

    /// Rust's answer to a tap: show `screen`, from `url`, as `navigation` says.
    func isCurrent(from: String, request: Int?) -> Bool {
        guard let request = request else { return true }
        return entries.contains { $0.id == from && $0.waitingFor == request }
    }

    func show(
        _ screen: [String: Any], url: String, navigation: String, from: String, refreshParent: Bool,
        section: String = ""
    ) {
        guard !stack.isEmpty else {
            start(screen, url: url, canGoBack: webView()?.canGoBack ?? false)
            return
        }
        let source = find(from) ?? sheet.last ?? stack[stack.count - 1]
        source.busy = false
        saved(source)
        catchUp(source)

        // A section's next rows, added to it where it is...
        if navigation == "more" {
            addMore(source, screen, section: section)
            return
        }

        // A sheet's screen, or another tab's, that came while a different one showed...
        if sheet.contains(source) {
            showInSheet(source, screen, url: url, navigation: navigation)
            return
        }
        if let hidden = tabStacks.first(where: { $0.value.contains(source) }) {
            if navigation == "refresh" {
                source.replace(url: url, screen: screen)
            } else if let index = hidden.value.firstIndex(of: source) {
                tabStacks[hidden.key]?[index] = entry(url, screen)
            }
            return
        }

        switch navigation {
        case "refresh":
            source.replace(url: url, screen: screen)
        case "return":
            // A form went where its redirect led: back to a screen already open, or on in place
            // of the form...
            if let earlier = stack.lastIndex(where: { $0.url == url }) {
                stack[earlier].replace(url: url, screen: screen)
                stack = Array(stack.prefix(earlier + 1))
            } else {
                stack[stack.count - 1] = entry(url, screen)
            }
        case "replace":
            stack[stack.firstIndex(of: source) ?? stack.count - 1] = entry(url, screen)
        default:
            if stack[stack.count - 1].url == url {
                stack[stack.count - 1].replace(url: url, screen: screen)
            } else {
                stack.append(entry(url, screen))
            }
        }
        updateAppearance()
        if refreshParent, connection == nil,
            let parent = stack.dropLast().last(where: { $0.screen["refreshable"] as? Bool == true && !$0.busy })
        {
            send(parent, ["type": "reload"])
        }
    }

    /// What a screen in the sheet led to: another in the sheet; or, a form's redirect, the screen
    /// under the sheet it led back to, loaded again, or a new one over it, closing the sheet.
    private func showInSheet(_ source: ScreenEntry, _ screen: [String: Any], url: String, navigation: String) {
        switch navigation {
        case "refresh":
            source.replace(url: url, screen: screen)
        case "return":
            if let under = stack.lastIndex(where: { $0.url == url }) {
                closeSheet()
                stack[under].replace(url: url, screen: screen)
                stack = Array(stack.prefix(under + 1))
            } else if let earlier = sheet.lastIndex(where: { $0.url == url }) {
                sheet[earlier].replace(url: url, screen: screen)
                sheet = Array(sheet.prefix(earlier + 1))
            } else {
                closeSheet()
                stack.append(entry(url, screen))
            }
        case "replace":
            sheet[sheet.firstIndex(of: source) ?? sheet.count - 1] = entry(url, screen)
        default:
            if sheet[sheet.count - 1].url == url {
                sheet[sheet.count - 1].replace(url: url, screen: screen)
            } else {
                sheet.append(entry(url, screen))
            }
        }
    }

    /// Add the rows of `screen`'s section `section` (by its key, or `#` and its place) to `entry`'s,
    /// with where its next rows are, if there are more.
    private func addMore(_ entry: ScreenEntry, _ screen: [String: Any], section: String) {
        entry.loadingMore = nil
        guard var body = entry.screen["body"] as? [Any], let index = Self.sectionIndex(body, section),
            var merged = body[index] as? [String: Any],
            let nextBody = screen["body"] as? [Any], let nextIndex = Self.sectionIndex(nextBody, section),
            let next = nextBody[nextIndex] as? [String: Any]
        else { return }
        merged["children"] = (merged["children"] as? [Any] ?? []) + (next["children"] as? [Any] ?? [])
        merged["more"] = next["more"]
        body[index] = merged
        var updated = entry.screen
        updated["body"] = body
        entry.screen = updated
    }

    /// Where the section `section` is in `body`: by its key, or, for `#3`, the fourth node, if it's one.
    private static func sectionIndex(_ body: [Any], _ section: String) -> Int? {
        let sections = body.indices.filter { (body[$0] as? [String: Any])?["type"] as? String == "section" }
        if section.hasPrefix("#") {
            return Int(section.dropFirst()).flatMap { sections.contains($0) ? $0 : nil }
        }
        return sections.first { (body[$0] as? [String: Any])?["key"] as? String == section }
    }

    private var pendingSearch: DispatchWorkItem?

    /// Load what's typed in `entry`'s search field, a moment after the typing stops.
    func search(_ entry: ScreenEntry, _ text: String) {
        guard text != entry.searchText || pendingSearch != nil else { return }
        entry.searchText = text
        pendingSearch?.cancel()
        let work = DispatchWorkItem { [weak self] in
            self?.pendingSearch = nil
            self?.sendSearch(entry)
        }
        pendingSearch = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35, execute: work)
    }

    /// Load what's typed now, as the keyboard's search key asks.
    func searchNow(_ entry: ScreenEntry) {
        pendingSearch?.cancel()
        pendingSearch = nil
        sendSearch(entry)
    }

    private func sendSearch(_ entry: ScreenEntry) {
        guard let search = entry.screen["search"] as? [String: Any], connection == nil else { return }
        send(entry, ["type": "search", "name": search["name"] as? String ?? "q", "value": entry.searchText])
    }

    /// Load a section's next rows, as it's scrolled to its end.
    func more(_ entry: ScreenEntry, section: String, url: String) {
        guard entry.loadingMore != url, !entry.busy, connection == nil else { return }
        entry.loadingMore = url
        send(entry, ["type": "more", "url": url, "section": section])
    }

    /// A form's fields didn't validate: show each one's message under it.
    func errors(from: String, message: String?, errors: [String: String]) {
        guard let entry = find(from) else { return }
        entry.busy = false
        saved(entry)
        entry.errors = errors
        let shown = errors.keys.contains { entry.values[$0] != nil }
        if !shown, let message = message, !message.isEmpty {
            entry.notice = Notice(text: message)
        } else if let first = errors.values.first {
            // The messages are under the fields, which VoiceOver may be nowhere near...
            UIAccessibility.post(notification: .announcement, argument: first)
        }
    }

    /// The app's answer to a tap: it failed, saying why in `message`, or with only its HTTP `status`
    /// (0 for none), for LaraNative's own words. What wasn't asked from a screen, such as the app's
    /// first, shows a screen saying so in place of the one showing, with a way to try `url` again.
    func failed(from: String?, message: String?, status: Int, url: String) {
        let why = message.flatMap { $0.isEmpty ? nil : $0 } ?? Self.failure(status)
        guard let from = from else {
            let body = failedBody(Words.laraNative("laranative_couldnt_open_app"), why, url)
            show(["title": "", "body": body], url: url, navigation: "replace", from: "", refreshParent: false)
            return
        }
        guard let entry = find(from) ?? stack.last else { return }
        entry.busy = false
        entry.loadingMore = nil
        entry.finishRefreshing()
        saved(entry)
        catchUp(entry)
        if entry.placeholder, sheet.contains(entry) {
            // A sheet whose screen didn't come closes, and the screen under it says why...
            closeSheet()
            stack.last?.notice = Notice(text: why)
            return
        }
        if entry.placeholder {
            // ...and a tab's first screen that didn't says so, with a way to try again.
            var screen = entry.screen
            screen["body"] = failedBody(Words.laraNative("laranative_couldnt_open"), why, entry.url)
            entry.screen = screen
            return
        }
        entry.notice = Notice(text: why)
    }

    /// LaraNative's words for a failure the app said nothing about, by its HTTP status.
    private static func failure(_ status: Int) -> String {
        switch status {
        case 0: return Words.laraNative("laranative_failed")
        case 403: return Words.laraNative("laranative_not_allowed")
        case 404: return Words.laraNative("laranative_not_here")
        case 419: return Words.laraNative("laranative_expired")
        default: return Words.laraNative("laranative_failed_status", status)
        }
    }

    /// A body in place of what didn't open: `title`, `why`, and a button that tries `url` again.
    private func failedBody(_ title: String, _ why: String, _ url: String) -> [[String: Any]] {
        let again: [String: Any] = ["type": "visit", "url": url, "replace": true]
        let button: [String: Any] = ["type": "button", "label": Words.laraNative("laranative_try_again"), "on": again]
        return [["type": "empty", "icon": "refresh", "title": title, "message": why, "button": button]]
    }

    /// The tap led to `url`: one of the app's pages shows in the web view, a website in Safari.
    func web(from: String, url: String) {
        idle(from: from)
        if let entry = find(from), sheet.contains(entry) { closeSheet() }
        guard let target = URL(string: url) else { return }
        if let webView = webView(), let page = webView.url, page.scheme == target.scheme, page.host == target.host,
            page.port == target.port
        {
            // Keep the stack while the web destination occupies the window.
            openedWeb = !stack.isEmpty && page.path == bootstrapPath
            webView.load(URLRequest(url: target))
        } else {
            UIApplication.shared.open(target)
        }
    }

    func idle(from: String) {
        guard let entry = find(from) else { return }
        entry.busy = false
        entry.finishRefreshing()
        saved(entry)
        catchUp(entry)
        // A sheet that was asked for, and nothing came to show in it...
        if entry.placeholder, sheet.contains(entry) { closeSheet() }
    }

    /// Save `entry` by itself, as rich text does a moment after the person stops typing: quietly,
    /// with the screen still in use, and one save at a time, so they reach the app in order. A save
    /// asked for while one's on its way goes once it's answered.
    func save(_ entry: ScreenEntry, _ action: [String: Any]) {
        if entry.saving || entry.busy || connection != nil {
            entry.saveAgain = action
            return
        }
        entry.saving = true
        entry.markSent()
        send(entry, action)
    }

    /// A save was answered, however: the next, if one's waiting.
    private func saved(_ entry: ScreenEntry?) {
        guard let entry = entry, entry.saving else { return }
        entry.saving = false
        guard let again = entry.saveAgain else { return }
        entry.saveAgain = nil
        DispatchQueue.main.async { self.save(entry, again) }
    }

    /// A tap on `action`, on `entry`: ask first if it says to.
    func perform(_ entry: ScreenEntry, _ action: [String: Any]) {
        guard !entry.busy, connection == nil || action["type"] as? String == "back" else { return }
        if action["prompt"] is [String: Any] {
            prompting = (entry, action)
            return
        }
        if action["confirm"] is [String: Any] {
            confirming = (entry, action)
            return
        }
        run(entry, action)
    }

    /// The words were given, or not: go ahead with them as the answer's name, or not at all.
    func prompted(_ answer: String?) {
        guard let pending = prompting else { return }
        prompting = nil
        guard let answer = answer, let name = (pending.action["prompt"] as? [String: Any])?["name"] as? String else {
            return
        }
        run(pending.entry, pending.action, extra: [name: answer])
    }

    /// The question was answered: go ahead, or not.
    func confirmed(_ go: Bool) {
        guard let pending = confirming else { return }
        confirming = nil
        if go { run(pending.entry, pending.action) }
    }

    /// The app's listeners have handled the native event `name`: screens that reload on it do.
    func event(_ name: String) { reload(on: [name]) }

    /// Reload the screens that do on any of `events`: one that's waiting for an answer, once it has it.
    private func reload(on events: Set<String>) {
        for entry in stack + sheet {
            if entry.busy {
                entry.missed.formUnion(events)
            } else if !events.isDisjoint(with: entry.screen["reload_on"] as? [String] ?? []) {
                send(entry, ["type": "reload"])
            }
        }
    }

    /// The answer `entry` waited for came: it may show how things were before the events handled
    /// meanwhile, on it or on the screen it led to. (Errors under a form's fields don't count, as
    /// loading again would take them away: the events wait for the next answer.)
    private func catchUp(_ entry: ScreenEntry) {
        guard !entry.missed.isEmpty else { return }
        let missed = entry.missed
        entry.missed = []
        DispatchQueue.main.async { self.reload(on: missed) }
    }

    /// Pulled to refresh: returns once the app has answered.
    func refresh(_ entry: ScreenEntry) async {
        await withCheckedContinuation { continuation in
            DispatchQueue.main.async {
                guard self.connection == nil else {
                    continuation.resume()
                    return
                }
                entry.finishRefreshing()
                entry.refreshed = continuation
                self.send(entry, ["type": "reload"])
            }
        }
    }

    /// The back button on the first screen, which came from a page.
    func webBack() {
        webView()?.goBack()
    }

    /// Close the sheet, with what it holds.
    func closeSheet() {
        guard !sheet.isEmpty else { return }
        sheet = []
    }

    /// Open a sheet over `from`, for what `action` leads to: at once, as the app's answer comes.
    private func openSheet(_ from: ScreenEntry, _ action: [String: Any]) {
        // In the sheet, as it comes: relative to the screen it was asked from, in its colours...
        let placeholder = entry(from.url, waiting(like: from.screen, title: ""))
        placeholder.placeholder = true
        placeholder.busy = true
        sheet.append(placeholder)
        send(placeholder, ["type": "visit", "url": action["url"] as? String ?? "", "replace": true])
    }

    /// Show the tab at `url`, as tapping it does: its screens as they were left, or its first, as it
    /// comes. Tapping the one showing goes back to its first screen.
    func selectTab(_ url: String) {
        guard let tabs = tabBar, connection == nil else { return }
        if url == selectedTab {
            if sheet.isEmpty, stack.count > 1 { path = [] }
            return
        }
        closeSheet()
        if let showing = selectedTab { tabStacks[showing] = stack }
        selectedTab = url
        let current = stack.last
        if let kept = tabStacks.removeValue(forKey: url), !kept.isEmpty {
            stack = kept
            if let top = stack.last, top.screen["refreshable"] as? Bool == true, !top.busy {
                send(top, ["type": "reload"])
            }
        } else {
            let label = tabs.first { $0["url"] as? String == url }?["label"] as? String ?? ""
            var screen = waiting(like: current?.screen, title: label)
            screen["tab_bar"] = tabs
            let placeholder = entry(url, screen)
            placeholder.placeholder = true
            placeholder.busy = true
            stack = [placeholder]
            send(placeholder, ["type": "visit", "url": url, "replace": true])
        }
    }

    /// A screen with nothing on it yet, titled `title`, in the colours of `like`.
    private func waiting(like: [String: Any]?, title: String) -> [String: Any] {
        var screen: [String: Any] = ["title": title, "body": [Any]()]
        for key in ["scheme", "accent", "background"] { screen[key] = like?[key] }
        return screen
    }

    private func run(_ entry: ScreenEntry, _ action: [String: Any], extra: [String: Any] = [:]) {
        let kind = action["type"] as? String
        if kind == "visit", action["tab"] as? Bool == true {
            selectTab(action["url"] as? String ?? "")
            return
        }
        if kind == "visit", action["sheet"] as? Bool == true {
            openSheet(entry, action)
            return
        }
        switch kind {
        case "back":
            if let index = sheet.firstIndex(of: entry) {
                if index > 0 { sheet.removeLast() } else { closeSheet() }
            } else if stack.count > 1 {
                stack.removeLast()
            } else {
                webBack()
            }
        case "open":
            if let url = URL(string: action["url"] as? String ?? "") { UIApplication.shared.open(url) }
        case "reload":
            Task { await self.refresh(entry) }
        default:
            entry.busy = true
            if action["type"] as? String == "submit" { entry.errors = [:] }
            send(entry, action, extra: extra)
        }
    }

    private func send(_ entry: ScreenEntry, _ action: [String: Any], extra: [String: Any] = [:]) {
        taps += 1
        let tap = taps
        entry.waitingFor = tap
        let values = entry.values.merging(extra) { $1 }
        EventSink.send(
            actionEvent,
            [
                "screen": entry.id, "url": entry.url, "request": tap, "action": action, "values": values,
                // The phone's languages, the app's own first where it has one, for Laravel's locale...
                "languages": Locale.preferredLanguages.joined(separator: ","),
            ])
        if action["type"] as? String == "submit" { entry.forgetSecrets() }

        // The app answers every tap; one that doesn't, such as when the dev server has gone, stops
        // waiting in the end...
        DispatchQueue.main.asyncAfter(deadline: .now() + answerTimeout) {
            if entry.waitingFor == tap && (entry.busy || entry.refreshed != nil) {
                entry.busy = false
                entry.finishRefreshing()
                entry.notice = Notice(text: Words.laraNative("laranative_no_answer"))
                self.catchUp(entry)
            }
            if entry.waitingFor == tap { self.saved(entry) }
        }
    }

    private func entry(_ url: String, _ screen: [String: Any]) -> ScreenEntry {
        screens += 1
        return ScreenEntry(id: "s\(screens)", url: url, screen: screen)
    }

    /// The view the screens are drawn in, over the web view, added the first time it's needed.
    private func attach() -> ScreensHost? {
        if let host = host { return host }
        guard let webView = webView(), let parent = webView.superview else { return ownWindow() }

        let host = ScreensHost(rootView: ScreensRoot(screens: self))
        host.view.frame = parent.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        let controller =
            sequence(first: webView as UIResponder, next: { $0.next }).first { $0 is UIViewController }
            as? UIViewController
        controller?.addChild(host)
        parent.addSubview(host.view)
        host.didMove(toParent: controller)
        self.host = host
        return host
    }

    /// With no web view (`--native-only`), the screens are the app: a window of their own, which
    /// the app's other native code, such as the camera and alerts, shows over.
    private func ownWindow() -> ScreensHost? {
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow(frame: UIScreen.main.bounds)
        let host = ScreensHost(rootView: ScreensRoot(screens: self))
        window.rootViewController = host
        window.makeKeyAndVisible()
        self.window = window
        self.host = host
        return host
    }
}

/// The screens' view controller: with no web view, the app's window's, which holds the app upright
/// or sideways as the app asks (`System.Orientation`).
final class ScreensHost: UIHostingController<ScreensRoot> {
    override var supportedInterfaceOrientations: UIInterfaceOrientationMask { SystemUi.orientations }
}
