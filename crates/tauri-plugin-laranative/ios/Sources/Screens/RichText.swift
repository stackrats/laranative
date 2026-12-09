import SwiftUI
import UIKit

/// How long the editor waits after the last keystroke before it saves.
private let saveAfter: TimeInterval = 0.8

/// The inline marks the toolbar sets, as a delta names them.
private let inlineMarks = ["bold", "italic", "underline", "strike"]

/// A line's heading level and list, kept on each of its characters, its newline too, so an empty
/// line has them. (The empty last line has no characters: `RichTextModel.endLine` keeps its.)
private let headerKey = NSAttributedString.Key("laranative.header")
private let listKey = NSAttributedString.Key("laranative.list")
/// Bold set with the toolbar, which a heading's own bold font isn't.
private let boldKey = NSAttributedString.Key("laranative.bold")

/// How far a list's lines are indented, with their bullet or number in the space.
private let listIndent: CGFloat = 26

/// A line's formatting: its heading level, 0 for none, and its list, if it's in one.
struct LineFormat: Equatable {
    var header = 0
    var list: String?

    /// What the next line starts as, after Enter at the end of this one: an item in the same list,
    /// or after a heading, a plain line.
    var next: LineFormat { LineFormat(header: 0, list: list) }
}

/// Rich text, as a delta (Quill's format, which LaraNative's sync keeps): a UITextView, with its
/// attributes, and a toolbar. It saves by itself a moment after the person stops typing when the
/// screen says how (`NativeScreens.save`), and takes the screen's new value when it loads again
/// only if nothing's been typed since it last saved.
struct RichTextEditor: View {
    @ObservedObject var screens: NativeScreens
    @ObservedObject var entry: ScreenEntry
    let name: String
    let placeholder: String
    let save: [String: Any]?

    @StateObject private var editor = RichTextModel()

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            VStack(spacing: 0) {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 2) {
                        tool("bold", "bold", "laranative_bold") { editor.toggle(mark: "bold") }
                        tool("italic", "italic", "laranative_italic") { editor.toggle(mark: "italic") }
                        tool("underline", "underline", "laranative_underline") { editor.toggle(mark: "underline") }
                        tool("strike", "strikethrough", "laranative_strikethrough") { editor.toggle(mark: "strike") }
                        tool("header", "textformat.size", "laranative_heading") { editor.toggle(line: "header") }
                        tool("bullet", "list.bullet", "laranative_bulleted_list") { editor.toggle(line: "bullet") }
                        tool("ordered", "list.number", "laranative_numbered_list") { editor.toggle(line: "ordered") }
                    }
                    .padding(.horizontal, 6)
                }
                Divider()
                RichTextView(
                    model: editor, value: entry.values[name] as? String ?? "[]", placeholder: placeholder,
                    name: name, enabled: !entry.busy
                ) { delta in
                    entry.values[name] = delta
                    if entry.errors[name] != nil { entry.errors[name] = nil }
                    guard let save = save else { return }
                    editor.saving?.cancel()
                    let work = DispatchWorkItem { [weak screens = self.screens, weak entry = self.entry] in
                        guard let screens = screens, let entry = entry else { return }
                        screens.save(entry, save)
                    }
                    editor.saving = work
                    DispatchQueue.main.asyncAfter(deadline: .now() + saveAfter, execute: work)
                }
                .frame(minHeight: 160, alignment: .topLeading)
                .overlay(alignment: .topLeading) {
                    if editor.isEmpty && !placeholder.isEmpty {
                        Text(placeholder)
                            .foregroundStyle(Color(.placeholderText))
                            .padding(.top, 12)
                            .padding(.leading, 15)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                }
            }
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Color(.secondarySystemGroupedBackground)))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(Color(.separator)))
            if let error = entry.errors[name] {
                Text(error).font(.footnote).foregroundStyle(.red)
            }
        }
    }

    /// A toolbar button: `key` is the mark or line it toggles, `label` the name of the words VoiceOver
    /// reads for it.
    private func tool(_ key: String, _ symbol: String, _ label: String, action: @escaping () -> Void) -> some View {
        let on = editor.active.contains(key)
        return Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 17, weight: .medium))
                .frame(width: 40, height: 40)
                .foregroundStyle(on ? Color.accentColor : Color.primary)
                .background(on ? Color.accentColor.opacity(0.15) : Color.clear, in: RoundedRectangle(cornerRadius: 8))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Words.laraNative(label))
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// The editor's text, and what the toolbar shows as on.
final class RichTextModel: ObservableObject {
    weak var textView: UITextView?
    /// The text, which nothing else keeps hold of: TextKit's objects only point back to it.
    var storage: NSTextStorage?
    @Published var active: Set<String> = []
    @Published var isEmpty = true
    /// The value last loaded or sent, as JSON text, so the same value isn't loaded over itself.
    var applied = ""
    /// The last line's formatting while it's empty: it has no characters to keep it on.
    var endLine = LineFormat()
    var saving: DispatchWorkItem?
    var changed: ((String) -> Void)?

    /// The formatting of the line at `location`.
    func format(at location: Int) -> LineFormat {
        guard let storage = storage else { return endLine }
        return RichText.format(of: storage, at: location, end: endLine)
    }

    /// What's typed at `location`: as the character before it (at a line's start, the newline
    /// before it, which has the marks typed last there), or else `current`, with the line's
    /// formatting.
    func typingAttributes(at location: Int, else current: [NSAttributedString.Key: Any])
        -> [NSAttributedString.Key: Any]
    {
        guard let storage = storage else { return current }
        var attributes = current
        if location > 0, location <= storage.length {
            attributes = storage.attributes(at: location - 1, effectiveRange: nil)
        }
        return RichText.lineAttributes(attributes, format(at: location))
    }

    /// Format the lines `range` touches as `format`, the empty last line included.
    func setFormat(_ format: LineFormat, lines range: NSRange) {
        guard let storage = storage else { return }
        if RichText.setFormat(format, in: storage, lines: range) { endLine = format }
    }

    /// Mark or unmark the selection; with nothing selected, what's typed next.
    func toggle(mark: String) {
        guard let view = textView, let storage = storage else { return }
        let range = view.selectedRange
        let on = active.contains(mark)
        if range.length == 0 {
            view.typingAttributes = RichText.attributes(view.typingAttributes, mark: mark, on: !on)
        } else {
            storage.beginEditing()
            storage.enumerateAttributes(in: range) { attributes, span, _ in
                storage.setAttributes(RichText.attributes(attributes, mark: mark, on: !on), range: span)
            }
            storage.endEditing()
            view.selectedRange = range
            report()
        }
        refresh()
    }

    /// A heading or a list for the lines the selection touches, or none if the cursor's line is one.
    func toggle(line kind: String) {
        guard let view = textView else { return }
        let range = view.selectedRange
        let current = format(at: range.location)
        // A line's a heading or in a list, not both...
        let format =
            kind == "header"
            ? LineFormat(header: current.header > 0 ? 0 : 1, list: nil)
            : LineFormat(header: 0, list: current.list == kind ? nil : kind)
        setFormat(format, lines: range)
        view.selectedRange = range
        view.typingAttributes = RichText.lineAttributes(view.typingAttributes, format)
        report()
        refresh()
    }

    /// What the toolbar shows: the marks at the cursor (or typing), and its line's formatting.
    func refresh() {
        guard let view = textView, let storage = storage else { return }
        let range = view.selectedRange
        var attributes = view.typingAttributes
        if range.length > 0, range.location < storage.length {
            attributes = storage.attributes(at: range.location, effectiveRange: nil)
        }
        var on = Set(inlineMarks.filter { RichText.has(attributes, $0) })
        let line = format(at: range.location)
        if line.header > 0 { on.insert("header") }
        if let list = line.list { on.insert(list) }
        // Only what's changed, so the screen isn't drawn again for nothing...
        if active != on { active = on }
        if isEmpty != (storage.length == 0) { isEmpty = storage.length == 0 }
    }

    /// The text changed: its delta goes to the screen, and the bullets and numbers are drawn again.
    func report() {
        guard let view = textView, let storage = storage else { return }
        let delta = RichText.delta(storage, end: endLine)
        applied = delta
        view.layoutManager.invalidateDisplay(forCharacterRange: NSRange(location: 0, length: storage.length))
        changed?(delta)
    }
}

/// The UITextView, which edits attributed text, in SwiftUI. It's TextKit 1's, with a layout
/// manager that draws lists' bullets and numbers, which aren't in the text.
///
/// It doesn't observe its model: drawn again for the model's sake alone (the toolbar's state), it
/// would have the value from before the last keystroke, and load that over what's been typed.
/// It's drawn again as the editor is, with the screen's value as it is now.
private struct RichTextView: UIViewRepresentable {
    let model: RichTextModel
    let value: String
    let placeholder: String
    let name: String
    let enabled: Bool
    let onChange: (String) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(model: model) }

    func makeUIView(context: Context) -> UITextView {
        let storage = NSTextStorage()
        let layout = ListLayoutManager()
        layout.endLine = { [weak model] in model?.endLine ?? LineFormat() }
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: CGSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        layout.addTextContainer(container)
        let view = UITextView(frame: .zero, textContainer: container)
        model.storage = storage

        view.backgroundColor = .clear
        view.font = RichText.body
        view.textContainerInset = UIEdgeInsets(top: 12, left: 10, bottom: 16, right: 10)
        view.isScrollEnabled = false
        // Its own toolbar sets the formatting, which a delta has room for...
        view.allowsEditingTextAttributes = false
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        view.delegate = context.coordinator
        // Its name is its test ID, as fields' are (the accessibility identifier)...
        view.accessibilityIdentifier = name
        view.accessibilityLabel = placeholder.isEmpty ? nil : placeholder
        view.isEditable = enabled
        model.textView = view
        model.changed = onChange
        load(view, value)
        return view
    }

    /// As tall as its text, at the width it's given.
    func sizeThatFits(_ proposal: ProposedViewSize, uiView view: UITextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite else { return nil }
        let fitted = view.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude))
        return CGSize(width: width, height: max(fitted.height, 160))
    }

    func updateUIView(_ view: UITextView, context: Context) {
        model.changed = onChange
        if view.isEditable != enabled { view.isEditable = enabled }
        guard value != model.applied else { return }
        // The same note, written another way, isn't loaded over what's being typed: loading
        // interrupts the keyboard...
        if RichText.normalized(value) == RichText.normalized(model.applied) {
            model.applied = value
            return
        }
        // ...but the screen's own, with others' edits, is, keeping the cursor where it was.
        let selection = view.selectedRange
        load(view, value)
        let location = min(selection.location, view.textStorage.length)
        view.selectedRange = NSRange(location: location, length: 0)
        view.typingAttributes = model.typingAttributes(at: location, else: view.typingAttributes)
    }

    private func load(_ view: UITextView, _ value: String) {
        let (text, end) = RichText.text(from: value)
        model.endLine = end
        view.textStorage.setAttributedString(text)
        view.typingAttributes = model.typingAttributes(at: view.selectedRange.location, else: RichText.plain)
        model.applied = value
        // Not while SwiftUI's updating the view...
        DispatchQueue.main.async { [weak model] in model?.refresh() }
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        let model: RichTextModel

        init(model: RichTextModel) { self.model = model }

        func textViewDidChange(_ textView: UITextView) { model.report() }

        func textViewDidChangeSelection(_ textView: UITextView) {
            // UIKit takes what's typed next from the character before the cursor, but without the
            // editor's own attributes (its bold, its line's formatting): they're put back...
            let range = textView.selectedRange
            if range.length == 0 {
                textView.typingAttributes = model.typingAttributes(at: range.location, else: textView.typingAttributes)
            }
            model.refresh()
        }

        func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
            let storage = textView.textStorage
            let line = model.format(at: range.location)
            guard text == "\n" else {
                // An edit that reaches the end may leave the last line empty: it keeps its formatting...
                if NSMaxRange(range) == storage.length { model.endLine = line }
                // ...and what's typed takes its line's, which the text view doesn't know of.
                textView.typingAttributes = RichText.lineAttributes(textView.typingAttributes, line)
                return true
            }

            // Enter on an empty item ends the list, as in Notes...
            let string = storage.string as NSString
            let lineRange = string.lineRange(for: NSRange(location: range.location, length: 0))
            let lineText = string.substring(with: lineRange).trimmingCharacters(in: .newlines)
            if line.list != nil && lineText.isEmpty && range.length == 0 {
                model.setFormat(LineFormat(), lines: NSRange(location: range.location, length: 0))
                textView.typingAttributes = RichText.lineAttributes(textView.typingAttributes, LineFormat())
                model.report()
                model.refresh()
                return false
            }

            // ...and otherwise ends the line, with its formatting on its newline. The next starts as
            // it says, if it's empty; split from this one, it's formatted as this one is.
            storage.beginEditing()
            storage.replaceCharacters(
                in: range, with: NSAttributedString(string: "\n", attributes: RichText.lineAttributes(textView.typingAttributes, line)))
            storage.endEditing()
            let after = range.location + 1
            textView.selectedRange = NSRange(location: after, length: 0)
            let nextRange = (storage.string as NSString).lineRange(for: NSRange(location: after, length: 0))
            let nextText = (storage.string as NSString).substring(with: nextRange).trimmingCharacters(in: .newlines)
            var next = line
            if nextText.isEmpty {
                next = line.next
                model.setFormat(next, lines: NSRange(location: after, length: 0))
            }
            textView.typingAttributes = RichText.lineAttributes(textView.typingAttributes, next)
            model.report()
            model.refresh()
            return false
        }
    }
}

/// TextKit 1's layout manager, drawing each list item's bullet, or its number, in the space its
/// indent leaves.
final class ListLayoutManager: NSLayoutManager {
    var endLine: () -> LineFormat = { LineFormat() }

    override func drawGlyphs(forGlyphRange glyphsToShow: NSRange, at origin: CGPoint) {
        super.drawGlyphs(forGlyphRange: glyphsToShow, at: origin)
        guard let storage = textStorage else { return }
        let string = storage.string as NSString
        var number = 0
        var at = 0
        while at < string.length {
            let paragraph = string.paragraphRange(for: NSRange(location: at, length: 0))
            let attributes = storage.attributes(at: paragraph.location, effectiveRange: nil)
            let list = attributes[listKey] as? String
            number = list == "ordered" ? number + 1 : 0
            let glyph = glyphIndexForCharacter(at: paragraph.location)
            if let list = list, NSLocationInRange(glyph, glyphsToShow) {
                let line = lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
                let font = attributes[.font] as? UIFont ?? RichText.body
                marker(list, number, font: font, x: origin.x + line.minX, baseline: origin.y + line.minY + location(forGlyphAt: glyph).y)
            }
            at = NSMaxRange(paragraph)
        }
        // The empty last line, which has no glyphs...
        let end = endLine()
        if let list = end.list, string.length > 0, string.hasSuffix("\n"), NSMaxRange(glyphsToShow) >= numberOfGlyphs {
            let line = extraLineFragmentRect
            let font = RichText.body
            number = list == "ordered" ? number + 1 : 0
            marker(list, number, font: font, x: origin.x + line.minX, baseline: origin.y + line.minY + font.ascender)
        }
    }

    private func marker(_ list: String, _ number: Int, font: UIFont, x: CGFloat, baseline: CGFloat) {
        let text = NSAttributedString(
            string: list == "ordered" ? "\(number)." : "•",
            attributes: [.font: UIFont.systemFont(ofSize: font.pointSize), .foregroundColor: UIColor.secondaryLabel])
        let size = text.size()
        text.draw(at: CGPoint(x: x + listIndent - 4 - size.width, y: baseline - UIFont.systemFont(ofSize: font.pointSize).ascender))
    }
}

/// Rich text: between a delta and attributed text.
enum RichText {
    static var body: UIFont { UIFont.preferredFont(forTextStyle: .body) }

    /// Plain text's attributes.
    static var plain: [NSAttributedString.Key: Any] {
        lineAttributes([.font: body, .foregroundColor: UIColor.label], LineFormat())
    }

    static func font(header: Int, bold: Bool, italic: Bool) -> UIFont {
        let size: CGFloat
        switch header {
        case 1: size = body.pointSize * 1.6
        case 2: size = body.pointSize * 1.35
        case 3: size = body.pointSize * 1.15
        default: size = body.pointSize
        }
        // The system font at the body's size, which follows the text size the person chose...
        let font = UIFont.systemFont(ofSize: size, weight: bold || header > 0 ? .bold : .regular)
        guard italic,
            let descriptor = font.fontDescriptor.withSymbolicTraits(
                font.fontDescriptor.symbolicTraits.union(.traitItalic))
        else { return font }
        return UIFont(descriptor: descriptor, size: size)
    }

    static func has(_ attributes: [NSAttributedString.Key: Any], _ mark: String) -> Bool {
        switch mark {
        case "bold":
            // Its own mark: a heading's font is bold too...
            return (attributes[boldKey] as? Bool) == true
        case "italic":
            return (attributes[.font] as? UIFont)?.fontDescriptor.symbolicTraits.contains(.traitItalic) == true
        case "underline":
            return (attributes[.underlineStyle] as? Int ?? 0) != 0
        default:
            return (attributes[.strikethroughStyle] as? Int ?? 0) != 0
        }
    }

    /// `attributes`, with `mark` on or off.
    static func attributes(_ attributes: [NSAttributedString.Key: Any], mark: String, on: Bool)
        -> [NSAttributedString.Key: Any]
    {
        var attributes = attributes
        switch mark {
        case "underline": attributes[.underlineStyle] = on ? NSUnderlineStyle.single.rawValue : nil
        case "strike": attributes[.strikethroughStyle] = on ? NSUnderlineStyle.single.rawValue : nil
        default:
            var bold = has(attributes, "bold")
            var italic = has(attributes, "italic")
            if mark == "bold" { bold = on } else { italic = on }
            attributes[boldKey] = bold ? true : nil
            attributes[.font] = font(header: attributes[headerKey] as? Int ?? 0, bold: bold, italic: italic)
        }
        return attributes
    }

    /// `attributes`, on a line formatted as `format`.
    static func lineAttributes(_ attributes: [NSAttributedString.Key: Any], _ format: LineFormat)
        -> [NSAttributedString.Key: Any]
    {
        var attributes = attributes
        attributes[headerKey] = format.header > 0 ? format.header : nil
        attributes[listKey] = format.list
        attributes[.font] = font(header: format.header, bold: has(attributes, "bold"), italic: has(attributes, "italic"))
        if attributes[.foregroundColor] == nil { attributes[.foregroundColor] = UIColor.label }
        let paragraph = NSMutableParagraphStyle()
        paragraph.paragraphSpacing = format.header > 0 ? 6 : 2
        if format.list != nil {
            paragraph.headIndent = listIndent
            paragraph.firstLineHeadIndent = listIndent
        }
        attributes[.paragraphStyle] = paragraph
        return attributes
    }

    /// Format each line `range` touches as `format`. Whether it reaches the empty last line, whose
    /// formatting the caller keeps.
    static func setFormat(_ format: LineFormat, in storage: NSTextStorage, lines range: NSRange) -> Bool {
        let string = storage.string as NSString
        let lines = string.lineRange(for: range)
        if lines.length > 0 {
            storage.beginEditing()
            storage.enumerateAttributes(in: lines) { attributes, span, _ in
                storage.setAttributes(lineAttributes(attributes, format), range: span)
            }
            storage.endEditing()
        }
        return NSMaxRange(range) == string.length && (string.length == 0 || string.hasSuffix("\n"))
    }

    /// The formatting of the line at `location` in `text`: its first character's, or `end` for the
    /// empty last line.
    static func format(of text: NSAttributedString, at location: Int, end: LineFormat) -> LineFormat {
        let string = text.string as NSString
        let line = string.lineRange(for: NSRange(location: min(location, string.length), length: 0))
        guard line.length > 0, line.location < string.length else { return end }
        let attributes = text.attributes(at: line.location, effectiveRange: nil)
        return LineFormat(header: attributes[headerKey] as? Int ?? 0, list: attributes[listKey] as? String)
    }

    /// A delta's JSON text as attributed text, and its last line's formatting. Its last newline
    /// ends its last line, as Quill's and Yjs's does: it isn't a line of its own.
    static func text(from json: String) -> (NSAttributedString, LineFormat) {
        let ops = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [[String: Any]] ?? []
        let text = NSMutableAttributedString()
        var lineStart = 0
        var end = LineFormat()
        for op in ops {
            guard let insert = op["insert"] as? String else { continue }
            let attributes = op["attributes"] as? [String: Any] ?? [:]
            let format = LineFormat(header: attributes["header"] as? Int ?? 0, list: attributes["list"] as? String)
            var inline = plain
            for mark in inlineMarks where attributes[mark] as? Bool == true {
                inline = self.attributes(inline, mark: mark, on: true)
            }
            let pieces = insert.components(separatedBy: "\n")
            for (index, piece) in pieces.enumerated() {
                text.append(NSAttributedString(string: piece, attributes: inline))
                if index < pieces.count - 1 {
                    text.append(NSAttributedString(string: "\n", attributes: plain))
                    let line = NSRange(location: lineStart, length: text.length - lineStart)
                    text.enumerateAttributes(in: line) { attributes, span, _ in
                        text.setAttributes(lineAttributes(attributes, format), range: span)
                    }
                    lineStart = text.length
                    end = format
                }
            }
        }
        if text.string.hasSuffix("\n") {
            text.deleteCharacters(in: NSRange(location: text.length - 1, length: 1))
        } else {
            // A delta should end with a newline; without one, its last line is plain...
            end = LineFormat()
        }
        return (text, end)
    }

    /// The attributed text as a delta's JSON text: each run of the same marks, and each line's
    /// newline with its formatting, the empty last line's being `end`.
    static func delta(_ text: NSAttributedString, end: LineFormat) -> String {
        var ops: [[String: Any]] = []
        func push(_ insert: String, _ attributes: [String: Any]) {
            // Next to an insert with the same attributes, one insert, as Quill and Yjs write it...
            if let last = ops.last, let previous = last["insert"] as? String,
                NSDictionary(dictionary: last["attributes"] as? [String: Any] ?? [:]).isEqual(to: attributes)
            {
                ops[ops.count - 1]["insert"] = previous + insert
                return
            }
            var op: [String: Any] = ["insert": insert]
            if !attributes.isEmpty { op["attributes"] = attributes }
            ops.append(op)
        }
        let string = text.string as NSString
        var start = 0
        while true {
            let newline = string.range(of: "\n", range: NSRange(location: start, length: string.length - start))
            let stop = newline.location == NSNotFound ? string.length : newline.location
            if stop > start {
                text.enumerateAttributes(in: NSRange(location: start, length: stop - start)) { attributes, span, _ in
                    var marks: [String: Any] = [:]
                    for mark in inlineMarks where has(attributes, mark) { marks[mark] = true }
                    push(string.substring(with: span), marks)
                }
            }
            let format = self.format(of: text, at: start, end: end)
            var formatting: [String: Any] = [:]
            if format.header > 0 { formatting["header"] = format.header }
            if let list = format.list { formatting["list"] = list }
            push("\n", formatting)
            if newline.location == NSNotFound { break }
            start = stop + 1
        }
        return json(ops)
    }

    /// A delta's JSON text, written as this editor writes it, to tell whether two say the same.
    static func normalized(_ json: String) -> String {
        let (text, end) = text(from: json)
        return delta(text, end: end)
    }

    /// JSON text, written the same way each time, so the same delta is the same text.
    static func json(_ value: Any) -> String {
        let data =
            (try? JSONSerialization.data(withJSONObject: value, options: [.sortedKeys, .withoutEscapingSlashes]))
            ?? Data("[]".utf8)
        return String(decoding: data, as: UTF8.self)
    }
}
