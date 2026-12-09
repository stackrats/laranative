import Foundation

/// Words LaraNative shows by itself, where a screen gives none: default buttons, what VoiceOver
/// reads for its own controls, and its own messages. The bridge's are `Words.laraNative`; a plugin
/// keeps its own the same way, in a table of its own.
///
/// They're in the language iOS would choose for an app in LaraNative's languages: the app's own,
/// when the app is localised itself (its own `.lproj` folders, or `CFBundleLocalizations`), and
/// otherwise the first of the phone's languages there are words for, or else English. Words the
/// app has in a `LaraNative.strings` of its own, in that language's `.lproj` folder, take the place
/// of LaraNative's, by the same name: `"laranative_cancel" = "Dismiss";`. One with every word in
/// another language adds that language.
///
/// The tables are in the Swift, rather than a package's resources, as the app's build links the
/// bridge and its plugins as static libraries, whose resource bundles wouldn't be in the app.
public struct Words {
    /// Words by language (`en`, `pt-BR`, `zh-Hans`...), then by name: English has every name.
    public typealias Table = [String: [String: String]]

    /// The language the words are in.
    public let language: String
    private let table: Table
    /// The app's own words in that language, if it has any.
    private let app: Bundle?

    public init(_ table: Table) {
        self.table = table
        let main = Bundle.main
        let appLanguages = main.localizations.filter { $0 != "Base" }
        // The app's languages count too where it has words of its own in them...
        let available = Set(table.keys).union(
            appLanguages.filter {
                main.path(forResource: "LaraNative", ofType: "strings", inDirectory: nil, forLocalization: $0) != nil
            })
        // ...and an app localised itself, beyond words of its own for LaraNative, speaks the
        // language iOS chose for it, where any other speaks the phone's.
        let localised = appLanguages.filter { language in
            guard let folder = main.path(forResource: language, ofType: "lproj"),
                let files = try? FileManager.default.contentsOfDirectory(atPath: folder)
            else { return false }
            return files.contains { $0 != "LaraNative.strings" }
        }
        let declared = main.object(forInfoDictionaryKey: "CFBundleLocalizations") as? [String] ?? []
        let preferences =
            Set(localised).union(declared).count > 1 ? main.preferredLocalizations : Locale.preferredLanguages
        let chosen = Bundle.preferredLocalizations(from: Array(available), forPreferences: preferences).first
        language = chosen.flatMap { available.contains($0) ? $0 : nil } ?? "en"
        app = main.path(forResource: language, ofType: "lproj").flatMap { Bundle(path: $0) }
    }

    /// The words called `name`, with `arguments` in place of `%1$d`, `%2$d` (or `%1$s`...), in turn.
    public func callAsFunction(_ name: String, _ arguments: CustomStringConvertible...) -> String {
        let missing = "\u{1}"
        let own = app?.localizedString(forKey: name, value: missing, table: "LaraNative")
        var text = own.flatMap { $0 == missing ? nil : $0 } ?? table[language]?[name] ?? table["en"]?[name] ?? name
        for (index, argument) in arguments.enumerated() {
            for kind in ["d", "s"] {
                text = text.replacingOccurrences(of: "%\(index + 1)$\(kind)", with: argument.description)
            }
        }
        return text
    }
}
