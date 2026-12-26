import Foundation

extension Functions {
    /// Moving and copying files in the app's own storage. (`File.Pick`, the phone's file picker, and
    /// `File.Open`, its viewer, are with the phone's other pickers and screens: `SystemUi`.)
    enum File {
        /// `File.Move`: from, to (paths). Answers success, and error when it's false.
        static func move(_ call: FunctionCall) throws {
            try transfer(call, moving: true)
        }

        /// `File.Copy`: from, to. Answers as `File.Move` does.
        static func copy(_ call: FunctionCall) throws {
            try transfer(call, moving: false)
        }

        /// Move or copy `from` to `to`, making `to`'s folder if need be, in place of a file
        /// that's there already.
        private static func transfer(_ call: FunctionCall, moving: Bool) throws {
            let from = path(try call.required("from"))
            let to = path(try call.required("to"))
            let files = FileManager.default
            guard files.fileExists(atPath: from.path) else {
                call.answer(["success": false, "error": "There's no file at \(from.path)"])
                return
            }
            if from.standardizedFileURL == to.standardizedFileURL {
                call.answer(["success": true])
                return
            }
            do {
                try files.createDirectory(at: to.deletingLastPathComponent(), withIntermediateDirectories: true)
                if files.fileExists(atPath: to.path) { try files.removeItem(at: to) }
                if moving {
                    try files.moveItem(at: from, to: to)
                } else {
                    try files.copyItem(at: from, to: to)
                }
                call.answer(["success": true])
            } catch {
                call.answer(["success": false, "error": error.localizedDescription])
            }
        }

        /// A path, or a `file:` URL, as a file URL; relative paths resolve in `storage/app`.
        static func path(_ path: String) -> URL {
            if path.hasPrefix("file:"), let url = URL(string: path), url.isFileURL { return url }
            if path.hasPrefix("/") { return URL(fileURLWithPath: path) }
            return AppFolders.storage.appendingPathComponent(path)
        }
    }
}
