import UIKit

extension Functions {
    /// Copying and pasting text.
    enum Clipboard {
        /// `Clipboard.WriteText`: text, copied.
        static func write(_ call: FunctionCall) throws {
            guard let text = call.string("text") else { throw FunctionError.invalid("text is required") }
            DispatchQueue.main.async {
                UIPasteboard.general.string = text
                call.answer()
            }
        }

        /// `Clipboard.ReadText`: text, copied last, or "" when there's none. iOS asks the owner
        /// first, when another app copied it.
        static func read(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                call.answer(["text": UIPasteboard.general.string ?? ""])
            }
        }
    }
}
