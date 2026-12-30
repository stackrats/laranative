import SwiftUI
import UIKit

/// The stack of screens: the first at the root of a navigation stack, the rest pushed on it. With a
/// tab bar, a navigation stack for each tab, which keeps its screens while another shows; and a
/// sheet over them, while one's open, with a navigation stack of its own.
struct ScreensRoot: View {
    @ObservedObject var screens: NativeScreens

    var body: some View {
        Group {
            if let tabs = screens.tabBar, let selected = screens.selectedTab {
                TabView(selection: Binding(get: { selected }, set: { screens.selectTab($0) })) {
                    ForEach(Array(tabs.enumerated()), id: \.offset) { _, tab in
                        let url = tab["url"] as? String ?? ""
                        TabStack(screens: screens, tab: url)
                            .tabItem {
                                Label(tab["label"] as? String ?? "", systemImage: symbol(tab["icon"] as? String ?? ""))
                            }
                            .tag(url)
                            .badge((tab["badge"] as? String).map { Text($0) })
                    }
                }
                .tint(color(screens.stack.last?.screen["accent"] as? String))
            } else if let root = screens.stack.first {
                NavigationStack(path: Binding(get: { screens.path }, set: { screens.path = $0 })) {
                    ScreenView(screens: screens, entry: root, isRoot: true)
                        .navigationDestination(for: ScreenEntry.self) { entry in
                            ScreenView(screens: screens, entry: entry, isRoot: false)
                        }
                }
                // A new first screen is a new stack...
                .id(root.id)
            }
        }
        .sheet(isPresented: Binding(get: { !screens.sheet.isEmpty }, set: { if !$0 { screens.closeSheet() } })) {
            SheetStack(screens: screens)
        }
    }
}

/// A tab's screens: its navigation stack, or, before its first screen has come, nothing yet.
private struct TabStack: View {
    @ObservedObject var screens: NativeScreens
    let tab: String

    var body: some View {
        if let root = screens.stack(forTab: tab).first {
            NavigationStack(
                path: Binding(get: { screens.path(forTab: tab) }, set: { screens.setPath($0, forTab: tab) })
            ) {
                ScreenView(screens: screens, entry: root, isRoot: true)
                    .navigationDestination(for: ScreenEntry.self) { entry in
                        ScreenView(screens: screens, entry: entry, isRoot: false)
                    }
            }
            .id(root.id)
        } else {
            ProgressView()
        }
    }
}

/// The sheet's screens, in a navigation stack of their own.
private struct SheetStack: View {
    @ObservedObject var screens: NativeScreens

    var body: some View {
        if let root = screens.sheet.first {
            NavigationStack(path: Binding(get: { screens.sheetPath }, set: { screens.sheetPath = $0 })) {
                ScreenView(screens: screens, entry: root, isRoot: true, inSheet: true)
                    .navigationDestination(for: ScreenEntry.self) { entry in
                        ScreenView(screens: screens, entry: entry, isRoot: false, inSheet: true)
                    }
            }
            .id(root.id)
        }
    }
}

private func rgb(_ hex: String?) -> (red: Double, green: Double, blue: Double)? {
    guard let hex = hex, hex.hasPrefix("#"), hex.count == 7, let value = UInt32(hex.dropFirst(), radix: 16) else {
        return nil
    }
    return (Double((value >> 16) & 0xFF) / 255, Double((value >> 8) & 0xFF) / 255, Double(value & 0xFF) / 255)
}

func color(_ hex: String?) -> Color? {
    rgb(hex).map { Color(red: $0.red, green: $0.green, blue: $0.blue) }
}

/// What's written on the accent: white, as on iOS's own buttons, or black on a light accent, as on
/// Android. Default controls keep iOS's styling.
private func onAccent(_ hex: String?) -> Color? {
    guard let (red, green, blue) = rgb(hex) else { return nil }
    func linear(_ channel: Double) -> Double {
        channel <= 0.04045 ? channel / 12.92 : pow((channel + 0.055) / 1.055, 2.4)
    }
    let luminance = 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
    return luminance > 0.5 ? .black : .white
}

/// A shade lighter than `#rrggbb` (darker, if it's light), for groups on a screen's own
/// background; nil, for iOS's own, otherwise.
private func shade(of hex: String?) -> Color? {
    guard let (red, green, blue) = rgb(hex) else { return nil }
    let target: Double = 0.299 * red + 0.587 * green + 0.114 * blue < 0.5 ? 1 : 0
    let mix = { (channel: Double) in channel + (target - channel) * 0.06 }
    return Color(red: mix(red), green: mix(green), blue: mix(blue))
}

/// A node of a screen, named by where it is: by its key among its siblings, if it has one (an
/// app's row, by its record's id), or else by its place among them, after its parent's name. The
/// same screen loaded again names the same parts the same way, so SwiftUI keeps them and animates
/// what's changed (rows that come, go and move), and the screen keeps what's open for them.
struct Node: Identifiable {
    let id: String
    let json: [String: Any]

    var type: String { json["type"] as? String ?? "" }
    func string(_ key: String) -> String? { json[key] as? String }
    func number(_ key: String) -> CGFloat? { (json[key] as? NSNumber).map { CGFloat(truncating: $0) } }
    func int(_ key: String) -> Int? { (json[key] as? NSNumber)?.intValue }
    func bool(_ key: String) -> Bool { json[key] as? Bool ?? false }
    var children: [Node] { nodes(json["children"], in: id) }
    var action: [String: Any]? { json["on"] as? [String: Any] }
    var tone: String { json["tone"] as? String ?? "" }
}

/// The nodes in `value`, a list, inside the node named `parent`.
func nodes(_ value: Any?, in parent: String = "") -> [Node] {
    ((value as? [Any]) ?? []).enumerated().compactMap { index, node in
        (node as? [String: Any]).map { json in
            Node(id: parent + "/" + (json["key"] as? String ?? "#\(index)"), json: json)
        }
    }
}

/// The background of a section's rows, on a screen with a background of its own.
private struct RowBackground: EnvironmentKey {
    static let defaultValue: Color? = nil
}

extension EnvironmentValues {
    var rowBackground: Color? {
        get { self[RowBackground.self] }
        set { self[RowBackground.self] = newValue }
    }
}

private struct ScreenView: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let isRoot: Bool
    /// In the sheet, whose first screen closes it.
    var inSheet = false

    var body: some View {
        let screen = entry.screen
        let background = color(screen["background"] as? String)
        let accent = screen["accent"] as? String
        ScrollViewReader { proxy in
            List {
                ScreenParts(screens: screens, entry: entry, nodes: nodes(screen["body"]))
            }
            // Somewhere else, such as what a search found, starts at its top...
            .onChange(of: entry.moved) { _ in
                if let first = nodes(screen["body"]).first { proxy.scrollTo(first.id, anchor: .top) }
            }
        }
        .modifier(Searchable(screens: screens, entry: entry))
        // The screen loaded again, with what's changed animated: whatever else changed at the same
        // time (that it's no longer busy) is part of the same change...
        .animation(.default, value: entry.reloads)
        .environment(\.rowBackground, shade(of: screen["background"] as? String))
        .listStyle(.insetGrouped)
        .scrollContentBackground(background == nil ? .automatic : .hidden)
        .background(background ?? Color.clear)
        .scrollDismissesKeyboard(.interactively)
        .navigationTitle(entry.title)
        // A large title on the first screen, unless it has none, as one that starts with its own
        // heading...
        .navigationBarTitleDisplayMode(isRoot && !inSheet && !entry.title.isEmpty ? .large : .inline)
        // The tab bar shows under the screens that have it; one without it, such as an editor,
        // covers it...
        .toolbar(
            !inSheet && screens.tabBar != nil && screen["tab_bar"] == nil ? .hidden : .automatic, for: .tabBar
        )
        .toolbar {
            if isRoot && inSheet {
                ToolbarItem(placement: .cancellationAction) {
                    Button(Words.laraNative("laranative_close")) { screens.closeSheet() }
                }
            }
            if isRoot && !inSheet && screens.rootCanGoBack {
                ToolbarItem(placement: .navigationBarLeading) {
                    Button {
                        screens.webBack()
                    } label: {
                        Image(systemName: "chevron.backward")
                    }
                    .accessibilityLabel(Words.laraNative("laranative_back"))
                }
            }
            ToolbarItemGroup(placement: .navigationBarTrailing) {
                if entry.busy {
                    ProgressView()
                } else {
                    ForEach(nodes(screen["actions"], in: "actions")) { button in
                        Button {
                            if let action = button.action { screens.perform(entry, action) }
                        } label: {
                            Image(systemName: symbol(button.string("icon") ?? ""))
                        }
                        .accessibilityLabel(button.string("label") ?? "")
                    }
                }
            }
        }
        // Room at the foot for the floating button, so the last row scrolls clear of it, as on
        // Android...
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Color.clear.frame(height: screen["floating"] == nil ? 0 : 76)
        }
        .overlay(alignment: .bottomTrailing) {
            if let floating = screen["floating"] as? [String: Any] {
                Button {
                    if let action = floating["on"] as? [String: Any] { screens.perform(entry, action) }
                } label: {
                    Label(floating["label"] as? String ?? "", systemImage: symbol(floating["icon"] as? String ?? ""))
                        .font(.headline)
                        .foregroundColor(onAccent(accent))
                        .padding(.horizontal, 6)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .clipShape(Capsule())
                .shadow(radius: 6, y: 3)
                .padding(20)
            }
        }
        .safeAreaInset(edge: .top) {
            if let status = screens.connection {
                VStack(alignment: .leading, spacing: 4) {
                    let state = status["state"] as? String
                    let message = status["message"] as? String ?? ""
                    Text(
                        state == "failed"
                            ? "The app didn’t build"
                            : state == "building" ? "Rebuilding the app…" : "Reconnecting…"
                    )
                    .font(.headline)
                    .accessibilityAddTraits(.isHeader)
                    if state == "failed" {
                        let firstError = message.split(separator: "\n").first(where: { $0.hasPrefix("error") })
                        if let firstError = firstError { Text(String(firstError)).lineLimit(2) }
                        DisclosureGroup("Build errors") { Text(String(message.prefix(2048))).lineLimit(8) }
                    } else if !message.isEmpty {
                        Text(message).lineLimit(2)
                    }
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                // Its own background, which would reach up over the screen's title...
                .background(.regularMaterial, ignoresSafeAreaEdges: [])
            }
        }
        .modifier(Refreshable(enabled: screen["refreshable"] as? Bool ?? false) { await screens.refresh(entry) })
        // A message, as a toast that goes by itself...
        .overlay(alignment: .bottom) {
            if let notice = entry.notice {
                HStack(spacing: 14) {
                    Text(notice.text)
                        .font(.subheadline.weight(.medium))
                        .multilineTextAlignment(.center)
                    // ...with its button, such as Undo, if it has one...
                    if let action = notice.action, let on = action["on"] as? [String: Any] {
                        Button(action["label"] as? String ?? "") {
                            withAnimation { entry.notice = nil }
                            screens.perform(entry, on)
                        }
                        .font(.subheadline.weight(.semibold))
                    }
                }
                    .padding(.horizontal, 18)
                    .padding(.vertical, 12)
                    .background(.regularMaterial, in: Capsule())
                    .padding(.horizontal, 24)
                    .padding(.bottom, screen["floating"] == nil ? 24 : 96)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                    .task(id: notice.id) {
                        // ...which VoiceOver reads out, as it's gone before anyone could find it.
                        UIAccessibility.post(notification: .announcement, argument: notice.text)
                        // Four seconds, as long as Android's short Snackbar; ten with a button, as its
                        // long one...
                        try? await Task.sleep(nanoseconds: notice.action == nil ? 4_000_000_000 : 10_000_000_000)
                        if entry.notice?.id == notice.id { withAnimation { entry.notice = nil } }
                    }
            }
        }
        .animation(.spring(duration: 0.3), value: entry.notice?.id)
        .alert(
            confirmation?["title"] as? String ?? "",
            isPresented: Binding(
                get: { screens.confirming?.entry.id == entry.id }, set: { if !$0 { screens.confirmed(false) } })
        ) {
            Button(
                confirmation?["button"] as? String ?? Words.laraNative("laranative_ok"),
                role: (confirmation?["destructive"] as? Bool ?? false) ? .destructive : nil
            ) {
                screens.confirmed(true)
            }
            Button(Words.laraNative("laranative_cancel"), role: .cancel) { screens.confirmed(false) }
        } message: {
            if let message = confirmation?["message"] as? String { Text(message) }
        }
        .modifier(PromptAlert(screens: screens, entry: entry))
        .tint(color(accent))
    }

    private var confirmation: [String: Any]? {
        guard let pending = screens.confirming, pending.entry.id == entry.id else { return nil }
        return pending.action["confirm"] as? [String: Any]
    }
}

/// An alert asking for some words, which the tap sends.
private struct PromptAlert: ViewModifier {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    @State private var answer = ""

    private var prompt: [String: Any]? {
        guard let pending = screens.prompting, pending.entry.id == entry.id else { return nil }
        return pending.action["prompt"] as? [String: Any]
    }

    func body(content: Content) -> some View {
        content
            .alert(
                prompt?["title"] as? String ?? "",
                isPresented: Binding(get: { prompt != nil }, set: { if !$0 { screens.prompted(nil) } })
            ) {
                TextField(prompt?["placeholder"] as? String ?? "", text: $answer)
                Button(prompt?["button"] as? String ?? Words.laraNative("laranative_ok")) { screens.prompted(answer) }
                Button(Words.laraNative("laranative_cancel"), role: .cancel) { screens.prompted(nil) }
            } message: {
                if let message = prompt?["message"] as? String { Text(message) }
            }
            .onChange(of: prompt != nil) { asked in
                if asked { answer = prompt?["value"] as? String ?? "" }
            }
    }
}

/// The screen's search field, on screens that have one: under the title, as iOS's own apps have.
private struct Searchable: ViewModifier {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry

    @ViewBuilder
    func body(content: Content) -> some View {
        if let search = entry.screen["search"] as? [String: Any] {
            content
                .searchable(
                    text: Binding(get: { entry.searchText }, set: { screens.search(entry, $0) }),
                    placement: .navigationBarDrawer(displayMode: .always),
                    prompt: search["placeholder"] as? String ?? Words.laraNative("laranative_search")
                )
                .onSubmit(of: .search) { screens.searchNow(entry) }
        } else {
            content
        }
    }
}

/// Pull to refresh, on screens that ask for it.
private struct Refreshable: ViewModifier {
    let enabled: Bool
    let action: () async -> Void

    @ViewBuilder
    func body(content: Content) -> some View {
        if enabled {
            content.refreshable { await action() }
        } else {
            content
        }
    }
}

/// Parts of a screen's body, each a section of its list. A section's children are its rows; so are
/// a radio's choices and what a disclosure holds, and a control that's a row of its own (a picker,
/// a slider) is one, on the list's groups too. Anything else stands on its own, on the screen's
/// background. Tabs show their chosen tab's parts below them, as parts of the screen.
private struct ScreenParts: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let nodes: [Node]
    @Environment(\.rowBackground) private var rowBackground

    var body: some View {
        ForEach(nodes) { node in
            switch node.type {
            case "section":
                Section {
                    ForEach(node.children) { child in
                        NodeView(screens: screens, entry: entry, node: child, inList: true)
                            .listRowBackground(rowBackground)
                    }
                    // Its next rows, which load as this comes into view...
                    if let more = node.string("more"), !more.isEmpty {
                        ProgressView()
                            .frame(maxWidth: .infinity)
                            .listRowBackground(Color.clear)
                            .id(node.id + "/more/" + more)
                            .onAppear {
                                let index = Int(node.id.split(separator: "#").last ?? "") ?? 0
                                screens.more(entry, section: node.string("key") ?? "#\(index)", url: more)
                            }
                    }
                } header: {
                    // As written: a grouped list's headers would be in capitals...
                    if let title = node.string("title") { Text(title).textCase(nil) }
                } footer: {
                    if let footer = node.string("footer") { Text(footer) }
                }
            case "tabs":
                Section {
                    TabsPicker(screens: screens, entry: entry, node: node).modifier(StandsAlone())
                }
                .modifier(StandsAlone.Margins())
                // ...the chosen tab's parts, named by its value, so another's slide in in their place.
                ScreenParts(screens: screens, entry: entry, nodes: TabPanes.chosen(node, entry)?.children ?? [])
            case "grid":
                Section {
                    NodeView(screens: screens, entry: entry, node: node, inList: false).modifier(StandsAlone())
                }
                .modifier(StandsAlone.Margins())
            case "radio", "disclosure", "select", "checkbox", "slider", "stepper", "date":
                Section {
                    NodeView(screens: screens, entry: entry, node: node, inList: true)
                        .listRowBackground(rowBackground)
                }
            default:
                // Anything else stands on its own, on the screen's background...
                Section {
                    NodeView(screens: screens, entry: entry, node: node, inList: false).modifier(StandsAlone())
                }
                .modifier(StandsAlone.Margins())
            }
        }
    }
}

/// A part that stands on its own, on the screen's background, in a section of its own, flush with
/// the groups' edges. iOS 26 rounds a section's corners further, so far that they'd cut into the
/// part's edges, such as a line of text's first letters: there the section spans the screen, and
/// the part keeps to the groups' margins.
private struct StandsAlone: ViewModifier {
    @ViewBuilder
    func body(content: Content) -> some View {
        if #available(iOS 26.0, *) {
            content
                .scenePadding(.horizontal)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 4, trailing: 0))
                .listRowSeparator(.hidden)
        } else {
            content
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 4, trailing: 0))
        }
    }

    /// Its section's: the screen's width, on iOS 26, with no lines across it.
    struct Margins: ViewModifier {
        @ViewBuilder
        func body(content: Content) -> some View {
            if #available(iOS 26.0, *) {
                content.listSectionMargins(.horizontal, 0).listSectionSeparator(.hidden)
            } else {
                content
            }
        }
    }
}

struct NodeView: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node
    /// In a section's grouped list, where items are rows.
    let inList: Bool
    /// Beside others in a row, where text takes the width of its words, as on Android.
    var inRow = false

    var body: some View {
        switch node.type {
        case "text":
            if node.bool("animate") {
                // A number that changes counts to its new value, digit by digit; other text fades.
                text.contentTransition(.numericText()).animation(.default, value: node.string("text"))
            } else {
                text
            }
        case "clock":
            ClockText(node: node)
        case "image":
            if let action = node.action {
                Button {
                    screens.perform(entry, action)
                } label: {
                    NodeImage(node: node)
                }
                .buttonStyle(.plain)
            } else {
                NodeImage(node: node)
            }
        case "map":
            NodeMap(screens: screens, entry: entry, node: node)
        case "video":
            NodeVideo(node: node)
        case "grid":
            let spacing = node.number("spacing") ?? 8
            LazyVGrid(
                columns: Array(
                    repeating: GridItem(.flexible(), spacing: spacing, alignment: .top), count: max(node.int("columns") ?? 2, 1)),
                spacing: spacing
            ) {
                ForEach(node.children) { child in NodeView(screens: screens, entry: entry, node: child, inList: false) }
            }
        case "icon":
            // An icon without a label is decoration...
            Image(systemName: symbol(node.string("name") ?? ""))
                .font(.system(size: node.number("size") ?? 20))
                .foregroundStyle(tone(node.tone, .secondary))
                .accessibilityLabel(node.string("label") ?? "")
                .accessibilityHidden(node.string("label") == nil)
        case "row":
            HStack(alignment: node.string("align") == "top" ? .top : .center, spacing: node.number("spacing") ?? 8) {
                ForEach(node.children) { child in
                    if child.type == "spacer" {
                        Spacer()
                    } else {
                        NodeView(screens: screens, entry: entry, node: child, inList: false, inRow: true)
                    }
                }
            }
        case "column":
            VStack(
                alignment: node.string("align") == "center" ? .center : .leading, spacing: node.number("spacing") ?? 8
            ) {
                ForEach(node.children) { child in NodeView(screens: screens, entry: entry, node: child, inList: false) }
            }
            .padding(node.number("padding") ?? 0)
            .frame(maxWidth: .infinity, alignment: node.string("align") == "center" ? .center : .leading)
        case "card":
            VStack(alignment: .leading, spacing: 8) {
                ForEach(node.children) { child in NodeView(screens: screens, entry: entry, node: child, inList: false) }
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Color(.secondarySystemGroupedBackground))
            )
            .contentShape(Rectangle())
            .onTapGesture { if let action = node.action { screens.perform(entry, action) } }
        case "section":
            // A section inside another node: a plain group...
            VStack(alignment: .leading, spacing: 8) {
                if let title = node.string("title") {
                    Text(title).font(.footnote.weight(.semibold)).foregroundStyle(.secondary).textCase(nil)
                }
                ForEach(node.children) { child in NodeView(screens: screens, entry: entry, node: child, inList: false) }
            }
        case "item":
            Item(screens: screens, entry: entry, node: node)
        case "button":
            NodeButton(screens: screens, entry: entry, node: node)
        case "field":
            Field(entry: entry, node: node)
        case "richtext":
            RichTextEditor(
                screens: screens, entry: entry, name: node.string("name") ?? "",
                placeholder: node.string("placeholder") ?? "", save: node.json["save"] as? [String: Any])
        case "toggle":
            Toggle(
                isOn: Binding(
                    get: { entry.values[node.string("name") ?? ""] as? Bool ?? false },
                    set: { value in
                        entry.values[node.string("name") ?? ""] = value
                        if let action = node.action { screens.perform(entry, action) }
                    }
                )
            ) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(node.string("label") ?? "")
                    if let subtitle = node.string("subtitle") {
                        Text(subtitle).font(.footnote).foregroundStyle(.secondary)
                    }
                }
            }
            .disabled(entry.busy)
        case "spacer":
            Spacer().frame(height: node.number("size") ?? 16)
        case "divider":
            Divider()
        case "badge":
            let color = tone(node.tone.isEmpty ? "accent" : node.tone, .accentColor)
            Text(node.string("text") ?? "")
                .font(.caption.weight(.semibold))
                .padding(.horizontal, 10)
                .padding(.vertical, 3)
                .foregroundStyle(color)
                .background(Capsule().fill(color.opacity(0.16)))
        case "empty":
            VStack(spacing: 8) {
                if let icon = node.string("icon") {
                    Image(systemName: symbol(icon)).font(.system(size: 44)).foregroundStyle(.secondary)
                }
                Text(node.string("title") ?? "").font(.headline)
                if let message = node.string("message") {
                    Text(message).foregroundStyle(.secondary).multilineTextAlignment(.center)
                }
                if let button = node.json["button"] as? [String: Any] {
                    NodeView(
                        screens: screens, entry: entry, node: Node(id: node.id + "/button", json: button),
                        inList: false
                    )
                    .padding(.top, 8)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 40)
        case "select":
            SelectInput(screens: screens, entry: entry, node: node)
        case "segmented":
            SegmentedInput(screens: screens, entry: entry, node: node)
        case "checkbox":
            CheckboxInput(screens: screens, entry: entry, node: node)
        case "radio":
            RadioInput(screens: screens, entry: entry, node: node, inList: inList)
        case "slider":
            SliderInput(screens: screens, entry: entry, node: node)
        case "stepper":
            StepperInput(screens: screens, entry: entry, node: node)
        case "date":
            DateInput(screens: screens, entry: entry, node: node)
        case "chips":
            ChipsInput(screens: screens, entry: entry, node: node)
        case "tabs":
            TabsView(screens: screens, entry: entry, node: node, inList: inList)
        case "pager":
            PagerView(screens: screens, entry: entry, node: node)
        case "disclosure":
            DisclosureView(screens: screens, entry: entry, node: node, inList: inList)
        case "progress":
            ProgressNode(node: node)
        case "menu":
            MenuNode(screens: screens, entry: entry, node: node)
        default:
            EmptyView()
        }
    }

    /// Its text, as written, or read as Markdown within a line: bold, italic, code and links.
    private var words: Text {
        let source = node.string("text") ?? ""
        if node.bool("markdown"),
            let attributed = try? AttributedString(
                markdown: source,
                options: AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace))
        {
            return Text(attributed)
        }
        return Text(source)
    }

    private var text: some View {
        words
            // A link to one of the app's own screens opens it; a website's, Safari...
            .environment(
                \.openURL,
                OpenURLAction { url in
                    guard url.scheme == nil else { return .systemAction }
                    screens.perform(entry, ["type": "visit", "url": url.absoluteString])
                    return .handled
                }
            )
            .font(textFont(node.string("style")).weight(node.bool("bold") ? .bold : .regular))
            .foregroundStyle(tone(node.tone, .primary))
            .multilineTextAlignment(
                node.string("align") == "center" ? .center : node.string("align") == "end" ? .trailing : .leading
            )
            .lineLimit(node.number("lines").map { Int($0) })
            .frame(
                maxWidth: inRow ? nil : .infinity,
                alignment: node.string("align") == "center"
                    ? .center : node.string("align") == "end" ? .trailing : .leading
            )
            .accessibilityAddTraits(["title", "headline"].contains(node.string("style") ?? "") ? .isHeader : [])
    }
}

private struct Item: View {
    @Environment(\.dynamicTypeSize) private var textSize
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        row.modifier(
            ItemActions(
                menu: node.json["menu"] as? [[String: Any]] ?? [],
                swipe: node.json["swipe"] as? [[String: Any]] ?? [],
                accent: color(entry.screen["accent"] as? String) ?? .accentColor
            ) { action in screens.perform(entry, action) })
    }

    @ViewBuilder private var row: some View {
        let action = node.action
        let chevron = node.json["chevron"] as? Bool ?? (action?["type"] as? String == "visit")
        let detail = node.string("detail")
        // An item that does nothing isn't a button: VoiceOver would call it dimmed...
        if let action = action {
            Button {
                screens.perform(entry, action)
            } label: {
                content(chevron: chevron, detail: detail)
            }
            .buttonStyle(.plain)
            .disabled(entry.busy)
        } else {
            content(chevron: chevron, detail: detail).accessibilityElement(children: .combine)
        }
    }

    private func content(chevron: Bool, detail: String?) -> some View {
        HStack(spacing: 12) {
            if let leading = node.json["leading"] as? [String: Any] {
                if leading["type"] as? String == "image" {
                    NodeImage(node: Node(id: node.id + "/leading", json: leading), size: 44)
                } else {
                    Image(systemName: symbol(leading["name"] as? String ?? ""))
                        .font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(onAccent(entry.screen["accent"] as? String) ?? .white)
                        .frame(width: 30, height: 30)
                        .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(Color.accentColor))
                        .accessibilityHidden(true)
                }
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(node.string("title") ?? "").foregroundStyle(node.tone == "danger" ? Color.red : Color.primary)
                if let subtitle = node.string("subtitle") {
                    Text(subtitle).font(.subheadline).foregroundStyle(.secondary)
                        .lineLimit(textSize.isAccessibilitySize ? nil : 2)
                }
                if textSize.isAccessibilitySize, let detail = detail {
                    Text(detail).foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 8)
            if !textSize.isAccessibilitySize, let detail = detail { Text(detail).foregroundStyle(.secondary) }
            if chevron {
                Image(systemName: "chevron.forward").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                    .accessibilityHidden(true)
            }
        }
        .contentShape(Rectangle())
    }
}

/// An item's menu, for pressing and holding it, and its swipe actions, revealed by swiping it from
/// the right, as Mail's are: a full swipe runs the first.
private struct ItemActions: ViewModifier {
    let menu: [[String: Any]]
    let swipe: [[String: Any]]
    /// The swipe actions' colour, but for those that delete something, which are red.
    let accent: Color
    let perform: ([String: Any]) -> Void

    @ViewBuilder
    func body(content: Content) -> some View {
        if menu.isEmpty && swipe.isEmpty {
            content
        } else if swipe.isEmpty {
            content.contextMenu { menuButtons(menu, perform: perform) }
        } else if menu.isEmpty {
            content.swipeActions(edge: .trailing, allowsFullSwipe: true) {
                menuButtons(swipe, tint: accent, perform: perform)
            }
        } else {
            content
                .contextMenu { menuButtons(menu, perform: perform) }
                .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                    menuButtons(swipe, tint: accent, perform: perform)
                }
        }
    }
}

private struct NodeButton: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let style = node.string("style")
        let filled = style != "tonal" && style != "outlined" && style != "text"
        let accent = filled && node.tone != "danger" ? entry.screen["accent"] as? String : nil
        let button = Button(role: node.tone == "danger" ? .destructive : nil) {
            if let action = node.action { screens.perform(entry, action) }
        } label: {
            Group {
                if let icon = node.string("icon") {
                    Label(node.string("label") ?? "", systemImage: symbol(icon))
                } else {
                    Text(node.string("label") ?? "")
                }
            }
            .frame(maxWidth: node.bool("full") ? .infinity : nil)
            .foregroundColor(onAccent(accent))
        }
        .controlSize(.large)
        .disabled(entry.busy)

        switch style {
        case "tonal", "outlined":
            button.buttonStyle(.bordered)
        case "text":
            button.buttonStyle(.borderless)
        default:
            button.buttonStyle(.borderedProminent).tint(node.tone == "danger" ? .red : nil)
        }
    }
}

private struct Field: View {
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let name = node.string("name") ?? ""
        let input = node.string("input")
        let text = Binding<String>(
            get: { entry.values[name] as? String ?? "" },
            set: { value in
                entry.values[name] = value
                entry.errors[name] = nil
            }
        )
        let prompt = node.string("placeholder") ?? node.string("label") ?? ""

        VStack(alignment: .leading, spacing: 6) {
            if let label = node.string("label") {
                Text(label).font(.footnote).foregroundStyle(.secondary).accessibilityHidden(true)
            }
            Group {
                if input == "password" {
                    SecureField(prompt, text: text).textContentType(.password)
                } else if input == "secret" {
                    // Not a login, so not marked as a password for AutoFill to fill...
                    SecureField(prompt, text: text)
                } else if input == "multiline" {
                    TextField(prompt, text: text, axis: .vertical).lineLimit(3...8)
                } else {
                    TextField(prompt, text: text)
                        .keyboardType(keyboard(input))
                        .textInputAutocapitalization(["email", "url"].contains(input ?? "") ? .never : .sentences)
                        .autocorrectionDisabled(["email", "url", "number", "phone"].contains(input ?? ""))
                }
            }
            .padding(10)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color(.tertiarySystemFill)))
            .disabled(entry.busy)
            // ...VoiceOver names the field by its label, and says what's wrong with it. UI tests
            // find it by its name, as on Android.
            .accessibilityLabel(node.string("label") ?? prompt)
            .accessibilityHint(entry.errors[name] ?? "")
            .accessibilityIdentifier(name)
            if let error = entry.errors[name] {
                Text(error).font(.footnote).foregroundStyle(.red).accessibilityHidden(true)
            }
        }
    }

    private func keyboard(_ input: String?) -> UIKeyboardType {
        switch input {
        case "email": return .emailAddress
        case "number": return .decimalPad
        case "url": return .URL
        case "phone": return .phonePad
        default: return .default
        }
    }
}

/// An image, from the screen (sent with it as a `data:` URL) or from a website.
/// A clock that ticks here, second by second: the time left until `until`, or since `since`, in
/// seconds since 1970. A countdown at zero says its `done` text, if it has one.
private struct ClockText: View {
    let node: Node

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { context in
            Text(label(at: context.date))
                .font(textFont(node.string("style")).weight(node.bool("bold") ? .bold : .regular).monospacedDigit())
                .foregroundStyle(tone(node.tone, .primary))
                .multilineTextAlignment(node.string("align") == "center" ? .center : .leading)
                .frame(maxWidth: .infinity, alignment: node.string("align") == "center" ? .center : .leading)
        }
    }

    private func label(at date: Date) -> String {
        let now = date.timeIntervalSince1970
        if let until = node.number("until") {
            let left = Double(until) - now
            if left <= 0, let done = node.string("done") { return done }
            return clockText(left)
        }
        return clockText(now - Double(node.number("since") ?? CGFloat(now)))
    }
}

/// `seconds` as a clock shows them: `12:04`, or `1:02:03`.
private func clockText(_ seconds: Double) -> String {
    let total = max(0, Int(seconds.rounded(.down)))
    let hours = total / 3600
    let minutes = total / 60 % 60
    let rest = total % 60
    return hours > 0
        ? String(format: "%d:%02d:%02d", hours, minutes, rest) : String(format: "%d:%02d", minutes, rest)
}

private struct NodeImage: View {
    let node: Node
    /// A square this big, for a list item's thumbnail.
    var size: CGFloat?

    var body: some View {
        let source = node.string("src") ?? ""
        let corner = node.number("corner") ?? (size != nil ? 8 : 0)
        let shape = RoundedRectangle(cornerRadius: node.bool("circle") ? 1000 : corner, style: .continuous)
        let fill = node.string("fit") != "contain"

        Group {
            if source.hasPrefix("data:"), let image = Images.decoded(source) {
                Image(uiImage: image).resizable().aspectRatio(contentMode: fill ? .fill : .fit)
            } else if let url = URL(string: source), source.hasPrefix("http") {
                AsyncImage(url: url) { image in
                    image.resizable().aspectRatio(contentMode: fill ? .fill : .fit)
                } placeholder: {
                    Color(.tertiarySystemFill)
                }
            } else {
                Color(.tertiarySystemFill)
            }
        }
        .frame(width: size, height: size ?? node.number("height"))
        .frame(maxWidth: size == nil ? .infinity : nil)
        .aspectRatio(node.number("aspect"), contentMode: .fit)
        .clipShape(shape)
        // An image without alt text is decoration.
        .accessibilityLabel(node.string("alt") ?? "")
        .accessibilityHidden(node.string("alt") == nil)
    }
}

/// Images sent with screens, decoded once.
enum Images {
    private static let cache = NSCache<NSString, UIImage>()

    static func decoded(_ source: String) -> UIImage? {
        if let image = cache.object(forKey: source as NSString) { return image }
        guard let comma = source.firstIndex(of: ","),
            let data = Data(base64Encoded: String(source[source.index(after: comma)...])),
            let image = UIImage(data: data)
        else {
            return nil
        }
        cache.setObject(image, forKey: source as NSString)
        return image
    }
}

private func textFont(_ style: String?) -> Font {
    switch style {
    case "title": return .title2
    case "headline": return .headline
    case "caption": return .footnote
    default: return .body
    }
}

func tone(_ tone: String, _ fallback: Color) -> Color {
    switch tone {
    case "muted": return .secondary
    case "accent": return .accentColor
    case "danger": return .red
    case "success": return .green
    case "warning": return .orange
    default: return fallback
    }
}
