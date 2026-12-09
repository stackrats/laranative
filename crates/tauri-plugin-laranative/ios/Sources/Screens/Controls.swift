import SwiftUI
import UIKit

// Native controls beyond fields and switches: pickers, choices, sliders, steppers, dates, chips,
// progress and menus; and parts that keep what shows to themselves, on the phone, so switching
// between them needs no request: tabs, disclosures and pages.
//
// An input's value is the screen's (`ScreenEntry.values`), by its name, sent with the others; its
// action (`on`) runs as soon as it changes, a slider's once it's let go.

/// One of the choices a select, a segmented control, a radio or chips offer: the value it sends,
/// and what it says.
struct Choice {
    let value: String
    let label: String
    let subtitle: String?
    let icon: String?
}

/// A node's `options`, as choices, in order.
func choices(_ node: Node) -> [Choice] {
    ((node.json["options"] as? [Any]) ?? []).compactMap { option in
        guard let option = option as? [String: Any], let value = option["value"] as? String else { return nil }
        return Choice(
            value: value, label: option["label"] as? String ?? value, subtitle: option["subtitle"] as? String,
            icon: option["icon"] as? String)
    }
}

extension Node {
    func double(_ key: String) -> Double? { (json[key] as? NSNumber)?.doubleValue }
}

/// An input's value, by its name, as a control binds to it: a new one is the screen's, clears what
/// was wrong with the old, and runs the input's action, if it has one (unless `act` says not to).
func inputValue<Value: Equatable>(
    _ screens: NativeScreens, _ entry: ScreenEntry, _ node: Node, else fallback: Value, act: Bool = true
) -> Binding<Value> {
    let name = node.string("name") ?? ""
    return Binding(
        get: { entry.values[name] as? Value ?? fallback },
        set: { value in
            guard entry.values[name] as? Value != value else { return }
            entry.values[name] = value
            entry.errors[name] = nil
            if act, let action = node.action { screens.perform(entry, action) }
        })
}

extension View {
    /// An input as VoiceOver and UI tests find it: by its name (Maestro's `id:`, as on Android),
    /// with what's wrong with it as its hint.
    func named(_ name: String, _ entry: ScreenEntry) -> some View {
        accessibilityIdentifier(name).accessibilityHint(entry.errors[name] ?? "")
    }

    /// Tinted `color`, if there's one; otherwise as the screen is.
    @ViewBuilder func tinted(_ color: Color?) -> some View {
        if let color = color { tint(color) } else { self }
    }
}

/// What's wrong with an input's value, in red under it, as a field's is.
struct InputError: View {
    @ObservedObject var entry: ScreenEntry
    let name: String

    var body: some View {
        if let error = entry.errors[name] {
            Text(error).font(.footnote).foregroundStyle(.red).accessibilityHidden(true)
        }
    }
}

/// One of a list, from a menu, in a row with its label: iOS's pop-up button. While nothing's
/// chosen (or what's chosen isn't one of them), it says its placeholder.
struct SelectInput: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let name = node.string("name") ?? ""
        let options = choices(node)
        let selection = inputValue(screens, entry, node, else: "")
        let label = node.string("label") ?? ""
        VStack(alignment: .leading, spacing: 6) {
            LabeledContent {
                Picker(label, selection: selection) {
                    if !options.contains(where: { $0.value == selection.wrappedValue }) {
                        Text(node.string("placeholder") ?? Words.laraNative("laranative_choose"))
                            .tag(selection.wrappedValue)
                    }
                    ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                        if let icon = option.icon {
                            Label(option.label, systemImage: symbol(icon)).tag(option.value)
                        } else {
                            Text(option.label).tag(option.value)
                        }
                    }
                }
                .pickerStyle(.menu)
                .labelsHidden()
                .named(name, entry)
            } label: {
                Text(label)
            }
            InputError(entry: entry, name: name)
        }
        .disabled(entry.busy)
    }
}

/// A few choices side by side, one of them on: a segmented control.
struct SegmentedInput: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let name = node.string("name") ?? ""
        let options = choices(node)
        let selection = inputValue(screens, entry, node, else: options.first?.value ?? "")
        VStack(alignment: .leading, spacing: 6) {
            Picker(node.string("label") ?? "", selection: selection) {
                ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                    Text(option.label).tag(option.value)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .named(name, entry)
            InputError(entry: entry, name: name)
        }
        .disabled(entry.busy)
    }
}

/// A box to tick, a circle as Reminders' are, with a label, and a second line if it has one.
struct CheckboxInput: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let name = node.string("name") ?? ""
        let checked = inputValue(screens, entry, node, else: false)
        VStack(alignment: .leading, spacing: 6) {
            Button {
                checked.wrappedValue.toggle()
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: checked.wrappedValue ? "checkmark.circle.fill" : "circle")
                        .font(.title2)
                        .foregroundStyle(
                            checked.wrappedValue ? AnyShapeStyle(.tint) : AnyShapeStyle(Color(.tertiaryLabel)))
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(node.string("label") ?? "")
                        if let subtitle = node.string("subtitle") {
                            Text(subtitle).font(.footnote).foregroundStyle(.secondary)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(Words.laraNative(checked.wrappedValue ? "laranative_checked" : "laranative_unchecked"))
            .named(name, entry)
            InputError(entry: entry, name: name)
        }
        .disabled(entry.busy)
    }
}

/// One of a list, each a row of its own with room for a second line, as Settings' are: the chosen
/// one has a checkmark. In a section, its choices are the section's rows.
struct RadioInput: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node
    let inList: Bool
    @Environment(\.rowBackground) private var rowBackground

    var body: some View {
        let name = node.string("name") ?? ""
        let options = choices(node)
        let selection = inputValue(screens, entry, node, else: "")
        if inList {
            ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                row(option, name, selection).listRowBackground(rowBackground)
            }
            if entry.errors[name] != nil {
                InputError(entry: entry, name: name).listRowBackground(rowBackground)
            }
        } else {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(options.enumerated()), id: \.offset) { index, option in
                    if index > 0 { Divider() }
                    row(option, name, selection).padding(.vertical, 10)
                }
                InputError(entry: entry, name: name)
            }
        }
    }

    private func row(_ option: Choice, _ name: String, _ selection: Binding<String>) -> some View {
        let chosen = selection.wrappedValue == option.value
        return Button {
            selection.wrappedValue = option.value
        } label: {
            HStack(spacing: 12) {
                if let icon = option.icon {
                    Image(systemName: symbol(icon)).foregroundStyle(.tint).accessibilityHidden(true)
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(option.label)
                    if let subtitle = option.subtitle {
                        Text(subtitle).font(.footnote).foregroundStyle(.secondary)
                    }
                }
                Spacer(minLength: 8)
                Image(systemName: "checkmark")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(.tint)
                    .opacity(chosen ? 1 : 0)
                    .accessibilityHidden(true)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(entry.busy)
        .accessibilityAddTraits(chosen ? .isSelected : [])
        .named(name, entry)
    }
}

/// A number as it's shown: whole numbers without decimals, others with up to two.
func numberText(_ value: Double) -> String {
    value.formatted(.number.precision(.fractionLength(0...2)))
}

/// A slider between `min` and `max`, with its label and the number it's at (and its unit) above
/// it. It moves with the finger here; its action runs once it's let go.
struct SliderInput: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let name = node.string("name") ?? ""
        let low = node.double("min") ?? 0
        let high = max(node.double("max") ?? 1, low)
        let value = inputValue(screens, entry, node, else: low, act: false)
        let label = node.string("label") ?? ""
        // The unit as written, after the number: " km" has its space...
        let shown = numberText(value.wrappedValue) + (node.string("unit") ?? "")
        VStack(alignment: .leading, spacing: 6) {
            if node.string("label") != nil || node.string("unit") != nil {
                HStack {
                    Text(label)
                    Spacer()
                    Text(shown).monospacedDigit().foregroundStyle(.secondary)
                }
                .accessibilityHidden(true)
            }
            Group {
                if let step = node.double("step"), step > 0 {
                    Slider(value: value, in: low...high, step: step) {
                        Text(label)
                    } onEditingChanged: { editing in
                        if !editing { letGo() }
                    }
                } else {
                    Slider(value: value, in: low...high) {
                        Text(label)
                    } onEditingChanged: { editing in
                        if !editing { letGo() }
                    }
                }
            }
            .accessibilityValue(shown)
            .named(name, entry)
            InputError(entry: entry, name: name)
        }
        .disabled(entry.busy)
    }

    private func letGo() {
        if let action = node.action { screens.perform(entry, action) }
    }
}

/// A whole number, with − and + buttons, and the number beside its label.
struct StepperInput: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let name = node.string("name") ?? ""
        let value = inputValue(screens, entry, node, else: 0)
        // With no bounds, as far as a number in JSON goes exactly...
        let low = node.int("min") ?? -(1 << 53)
        let high = max(node.int("max") ?? (1 << 53), low)
        VStack(alignment: .leading, spacing: 6) {
            Stepper(value: value, in: low...high, step: max(node.int("step") ?? 1, 1)) {
                HStack {
                    Text(node.string("label") ?? "")
                    Spacer()
                    Text("\(value.wrappedValue)").monospacedDigit().foregroundStyle(.secondary)
                }
            }
            .accessibilityValue("\(value.wrappedValue)")
            .named(name, entry)
            InputError(entry: entry, name: name)
        }
        .disabled(entry.busy)
    }
}

/// Dates as date inputs send them: ISO 8601 text, in the phone's own time, written the same way
/// whatever the phone's language or calendar. A time alone is on the same day each time, so times
/// compare with their bounds.
enum DateText {
    private static var formatters: [String: DateFormatter] = [:]

    /// The formats `mode` reads, the first being the one it writes.
    private static func formats(_ mode: String) -> [String] {
        switch mode {
        case "time": return ["HH:mm", "HH:mm:ss"]
        case "datetime": return ["yyyy-MM-dd'T'HH:mm", "yyyy-MM-dd'T'HH:mm:ss"]
        default: return ["yyyy-MM-dd"]
        }
    }

    private static func formatter(_ format: String) -> DateFormatter {
        if let formatter = formatters[format] { return formatter }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.timeZone = .autoupdatingCurrent
        formatter.dateFormat = format
        formatters[format] = formatter
        return formatter
    }

    static func date(_ text: String, _ mode: String) -> Date? {
        guard !text.isEmpty else { return nil }
        for format in formats(mode) {
            if let date = formatter(format).date(from: text) { return date }
        }
        return nil
    }

    static func text(_ date: Date, _ mode: String) -> String {
        formatter(formats(mode)[0]).string(from: date)
    }
}

/// A date, a time, or both, with iOS's compact picker; before one's chosen, a button to choose one,
/// which starts at now.
struct DateInput: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let name = node.string("name") ?? ""
        let mode = node.string("mode") ?? "date"
        let text = inputValue(screens, entry, node, else: "")
        let label = node.string("label") ?? ""
        let low = node.string("min").flatMap { DateText.date($0, mode) }
        let high = node.string("max").flatMap { DateText.date($0, mode) }
        VStack(alignment: .leading, spacing: 6) {
            if let date = DateText.date(text.wrappedValue, mode) {
                picker(
                    label,
                    Binding(
                        get: { DateText.date(text.wrappedValue, mode) ?? date },
                        set: { text.wrappedValue = DateText.text($0, mode) }),
                    mode, low, high
                )
                .named(name, entry)
            } else {
                LabeledContent {
                    Button(Words.laraNative("laranative_choose")) {
                        // Now, as the value says it (a time, on the day times are on), in range...
                        var now = DateText.date(DateText.text(Date(), mode), mode) ?? Date()
                        if let low = low, now < low { now = low }
                        if let high = high, now > high { now = high }
                        text.wrappedValue = DateText.text(now, mode)
                    }
                    .buttonStyle(.bordered)
                    .named(name, entry)
                } label: {
                    Text(label)
                }
            }
            InputError(entry: entry, name: name)
        }
        .disabled(entry.busy)
    }

    @ViewBuilder
    private func picker(_ label: String, _ selection: Binding<Date>, _ mode: String, _ low: Date?, _ high: Date?)
        -> some View
    {
        let components: DatePickerComponents =
            mode == "time" ? [.hourAndMinute] : mode == "datetime" ? [.date, .hourAndMinute] : [.date]
        Group {
            if let low = low, let high = high, low <= high {
                DatePicker(label, selection: selection, in: low...high, displayedComponents: components)
            } else if let low = low {
                DatePicker(label, selection: selection, in: low..., displayedComponents: components)
            } else if let high = high {
                DatePicker(label, selection: selection, in: ...high, displayedComponents: components)
            } else {
                DatePicker(label, selection: selection, displayedComponents: components)
            }
        }
        .datePickerStyle(.compact)
    }
}

/// Views in rows, as many to a row as fit, as words are.
struct FlowLayout: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        arrange(subviews, width: proposal.width).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (frames, _) = arrange(subviews, width: bounds.width)
        for (subview, frame) in zip(subviews, frames) {
            subview.place(
                at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                proposal: ProposedViewSize(frame.size))
        }
    }

    /// Where each goes, and how much room they take, in `width` (with none given, on one row).
    private func arrange(_ subviews: Subviews, width: CGFloat?) -> (frames: [CGRect], size: CGSize) {
        let room = width ?? .infinity
        var frames: [CGRect] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0
        var widest: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(ProposedViewSize(width: width, height: nil))
            if x > 0, x + size.width > room {
                x = 0
                y += rowHeight + spacing
                rowHeight = 0
            }
            frames.append(CGRect(origin: CGPoint(x: x, y: y), size: size))
            x += size.width
            widest = max(widest, x)
            x += spacing
            rowHeight = max(rowHeight, size.height)
        }
        return (frames, CGSize(width: widest, height: y + rowHeight))
    }
}

/// Choices as chips, wrapping onto as many rows as they need: any number of them on, or with
/// `single`, one at most. Those that are on are tinted with the screen's colour, with a check.
struct ChipsInput: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let name = node.string("name") ?? ""
        let single = node.bool("single")
        let on = single ? [entry.values[name] as? String ?? ""] : entry.values[name] as? [String] ?? []
        VStack(alignment: .leading, spacing: 6) {
            FlowLayout(spacing: 8) {
                ForEach(Array(choices(node).enumerated()), id: \.offset) { _, option in
                    chip(option, on: on.contains(option.value)) { flip(option.value, name, single, on) }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .contain)
            .named(name, entry)
            InputError(entry: entry, name: name)
        }
        .disabled(entry.busy)
    }

    private func chip(_ option: Choice, on: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 6) {
                if on {
                    Image(systemName: "checkmark").font(.footnote.weight(.bold))
                } else if let icon = option.icon {
                    Image(systemName: symbol(icon)).font(.footnote)
                }
                Text(option.label)
            }
            .font(.subheadline.weight(on ? .semibold : .regular))
            .foregroundStyle(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .background(
                Capsule().fill(
                    on ? AnyShapeStyle(TintShapeStyle.tint.opacity(0.16)) : AnyShapeStyle(Color(.tertiarySystemFill))))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// Switch the chip for `value`: on, or off (with `single`, the one that was on goes off).
    private func flip(_ value: String, _ name: String, _ single: Bool, _ on: [String]) {
        if single {
            entry.values[name] = on.contains(value) ? "" : value
        } else {
            entry.values[name] = on.contains(value) ? on.filter { $0 != value } : on + [value]
        }
        entry.errors[name] = nil
        if let action = node.action { screens.perform(entry, action) }
    }
}

/// Tabs' panes: each one's value, label and parts, the parts named by the tab's value.
enum TabPanes {
    struct Pane {
        let value: String
        let label: String
        let children: [Node]
    }

    static func of(_ node: Node) -> [Pane] {
        ((node.json["tabs"] as? [Any]) ?? []).compactMap { tab in
            guard let tab = tab as? [String: Any] else { return nil }
            let value = tab["value"] as? String ?? ""
            return Pane(
                value: value, label: tab["label"] as? String ?? value,
                children: nodes(tab["children"], in: node.id + "/" + value))
        }
    }

    /// The tab that shows: the one chosen here (the screen's value, if the tabs have a name to be
    /// sent as, or else kept with the screen), or the one the app said, or else the first.
    static func chosen(_ node: Node, _ entry: ScreenEntry) -> Pane? {
        let panes = of(node)
        let name = node.string("name") ?? ""
        let value = (name.isEmpty ? entry.local[node.id] as? String : entry.values[name] as? String)
            ?? node.string("value")
        return panes.first { $0.value == value } ?? panes.first
    }
}

/// The segmented control above tabs, to switch between them: here, with no request, but for the
/// tabs' action, if they have one.
struct TabsPicker: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let name = node.string("name") ?? ""
        let chosen = Binding<String>(
            get: { TabPanes.chosen(node, entry)?.value ?? "" },
            set: { value in
                guard value != TabPanes.chosen(node, entry)?.value else { return }
                withAnimation {
                    if name.isEmpty { entry.local[node.id] = value } else { entry.values[name] = value }
                }
                if let action = node.action { screens.perform(entry, action) }
            })
        Picker(node.string("label") ?? "", selection: chosen) {
            ForEach(Array(TabPanes.of(node).enumerated()), id: \.offset) { _, pane in
                Text(pane.label).tag(pane.value)
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .accessibilityIdentifier(name)
    }
}

/// Tabs inside another part: the segmented control, and the chosen tab's parts below it; in a
/// section, as its rows.
struct TabsView: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node
    let inList: Bool
    @Environment(\.rowBackground) private var rowBackground

    var body: some View {
        let children = TabPanes.chosen(node, entry)?.children ?? []
        if inList {
            TabsPicker(screens: screens, entry: entry, node: node)
            ForEach(children) { child in
                NodeView(screens: screens, entry: entry, node: child, inList: true).listRowBackground(rowBackground)
            }
        } else {
            VStack(alignment: .leading, spacing: 12) {
                TabsPicker(screens: screens, entry: entry, node: node)
                ForEach(children) { child in NodeView(screens: screens, entry: entry, node: child, inList: false) }
            }
        }
    }
}

/// Pages side by side, swiped between, with a dot for each: here, with no request.
struct PagerView: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let pages = nodes(node.json["pages"], in: node.id)
        let name = node.string("name") ?? ""
        let page = Binding<Int>(
            get: {
                let page = (name.isEmpty ? entry.local[node.id] as? Int : entry.values[name] as? Int)
                    ?? node.int("value") ?? 0
                return min(max(page, 0), max(pages.count - 1, 0))
            },
            set: { page in
                if name.isEmpty { entry.local[node.id] = page } else { entry.values[name] = page }
            })
        TabView(selection: page) {
            ForEach(Array(pages.enumerated()), id: \.offset) { index, child in
                NodeView(screens: screens, entry: entry, node: child, inList: false)
                    // ...clear of the dots.
                    .padding(.bottom, 36)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                    .tag(index)
            }
        }
        .tabViewStyle(.page(indexDisplayMode: .always))
        .indexViewStyle(.page(backgroundDisplayMode: .always))
        .frame(height: node.number("height") ?? 240)
        .accessibilityIdentifier(name)
    }
}

/// A heading that opens to show what's under it, and closes again, here. In a list, what it holds
/// are rows below it.
struct DisclosureView: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node
    let inList: Bool
    @Environment(\.rowBackground) private var rowBackground

    var body: some View {
        let open = Binding<Bool>(
            get: { entry.local[node.id] as? Bool ?? node.bool("open") },
            set: { open in withAnimation { entry.local[node.id] = open } })
        DisclosureGroup(isExpanded: open) {
            if inList {
                ForEach(node.children) { child in
                    NodeView(screens: screens, entry: entry, node: child, inList: true)
                        .listRowBackground(rowBackground)
                }
            } else {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(node.children) { child in
                        NodeView(screens: screens, entry: entry, node: child, inList: false)
                    }
                }
                .padding(.top, 8)
            }
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text(node.string("title") ?? "").foregroundStyle(.primary)
                if let subtitle = node.string("subtitle") {
                    Text(subtitle).font(.footnote).foregroundStyle(.secondary)
                }
            }
        }
    }
}

/// How far along something is, from 0 to 1: a bar, or a ring, which moves to a new value; or, with
/// no value, a spinner, for as long as it takes.
struct ProgressNode: View {
    let node: Node

    var body: some View {
        let value = node.double("value").map { min(max($0, 0), 1) }
        let label = node.string("label")
        Group {
            if node.string("style") == "circle" {
                HStack(spacing: 12) {
                    if let value = value {
                        Ring(value: value)
                            .accessibilityElement()
                            .accessibilityLabel(label ?? "")
                            .accessibilityValue(value.formatted(.percent.precision(.fractionLength(0))))
                    } else {
                        ProgressView().accessibilityLabel(label ?? "")
                    }
                    if let label = label {
                        Text(label).foregroundStyle(.secondary).accessibilityHidden(true)
                    }
                }
            } else if let value = value {
                VStack(alignment: .leading, spacing: 8) {
                    if let label = label { Text(label) }
                    Bar(value: value)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(label ?? "")
                .accessibilityValue(value.formatted(.percent.precision(.fractionLength(0))))
            } else {
                HStack(spacing: 12) {
                    ProgressView()
                    if let label = label { Text(label).foregroundStyle(.secondary) }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        // The screen's colour, unless it says otherwise...
        .tinted(["", "accent"].contains(node.tone) ? nil : tone(node.tone, .accentColor))
        .animation(.easeInOut(duration: 0.4), value: value)
    }
}

/// A bar, `value` of the way along, which slides to a new value: iOS's own jumps to it.
private struct Bar: View {
    let value: Double

    var body: some View {
        Capsule()
            .fill(Color(.systemFill))
            .frame(height: 4)
            .overlay(alignment: .leading) {
                GeometryReader { proxy in
                    Capsule().fill(.tint).frame(width: proxy.size.width * value)
                }
            }
    }
}

/// A ring, `value` of the way round from the top.
private struct Ring: View {
    let value: Double

    var body: some View {
        ZStack {
            Circle().stroke(TintShapeStyle.tint.opacity(0.2), lineWidth: 4)
            Circle()
                .trim(from: 0, to: value)
                .stroke(.tint, style: StrokeStyle(lineWidth: 4, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
        .frame(width: 30, height: 30)
        .padding(2)
    }
}

/// A button that opens a menu of actions; with no label, its icon alone, as a "more" button.
struct MenuNode: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let node: Node

    var body: some View {
        let label = node.string("label") ?? ""
        let icon = node.string("icon")
        Menu {
            menuButtons(node.json["items"] as? [[String: Any]] ?? []) { action in screens.perform(entry, action) }
        } label: {
            if label.isEmpty {
                Image(systemName: symbol(icon ?? "more")).imageScale(.large)
                    .accessibilityLabel(Words.laraNative("laranative_more"))
            } else if let icon = icon {
                Label(label, systemImage: symbol(icon))
            } else {
                Text(label)
            }
        }
        .disabled(entry.busy)
    }
}

/// A menu's buttons, or an item's swipe actions, each running its action: those that delete
/// something in red, and with `tint`, the others in it.
@MainActor
func menuButtons(_ items: [[String: Any]], tint: Color? = nil, perform: @escaping ([String: Any]) -> Void)
    -> some View
{
    ForEach(items.indices, id: \.self) { index in
        let item = items[index]
        let danger = item["tone"] as? String == "danger"
        let label = item["label"] as? String ?? ""
        Button(role: danger ? .destructive : nil) {
            if let action = item["on"] as? [String: Any] { perform(action) }
        } label: {
            if let icon = item["icon"] as? String {
                Label(label, systemImage: symbol(icon))
            } else {
                Text(label)
            }
        }
        // ...red, given a tint, as the screen's would cover a swipe action's own red.
        .tinted(tint == nil ? nil : danger ? .red : tint)
    }
}
