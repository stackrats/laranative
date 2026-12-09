import LinkPresentation
import UIKit

extension Functions {
    /// The system's share sheet: a link, some text or a file, to another app. Each answers once
    /// the sheet shows, or with `error` when it can't: `laranative::share` reads that.
    enum Share {
        /// `Share.Url`: title, text, url (a link, or "" for just the text).
        static func url(_ call: FunctionCall) throws {
            let title = call.string("title") ?? ""
            let text = call.string("text") ?? ""
            let link = call.string("url") ?? ""
            var items: [Any] = []
            if !link.isEmpty {
                guard let url = URL(string: link), url.scheme != nil else {
                    call.answer(["error": "\(link) isn't a link"])
                    return
                }
                items.append(Titled(url, title: title))
            }
            if !text.isEmpty {
                items.append(items.isEmpty ? Titled(text, title: title) : text)
            }
            guard !items.isEmpty else {
                call.answer(["error": "There's nothing to share: no link and no text"])
                return
            }
            DispatchQueue.main.async { show(items, call) }
        }

        /// `Share.File`: title, message, filePath. Only a file in the app's cache or its
        /// `storage/app` goes: the app can't hand other apps anything else it can read, such as
        /// its database, its keys, or its cookies.
        static func file(_ call: FunctionCall) throws {
            let path = call.string("filePath") ?? ""
            guard let file = shareable(path) else {
                call.answer([
                    "error": "Only a file in the app's storage/app or its cache can be shared, and \(path) isn't one"
                ])
                return
            }
            let message = call.string("message") ?? ""
            var items: [Any] = [Titled(file, title: call.string("title") ?? "")]
            if !message.isEmpty { items.append(message) }
            DispatchQueue.main.async { show(items, call) }
        }

        /// `path`, as it really is (with `..` and symbolic links followed), if it's a file inside
        /// the app's cache or its `storage/app`.
        static func shareable(_ path: String) -> URL? {
            let path = path.hasPrefix("file:") ? URL(string: path)?.path ?? "" : path
            guard !path.isEmpty, let real = realPath(path) else { return nil }
            var folder: ObjCBool = false
            guard FileManager.default.fileExists(atPath: real, isDirectory: &folder), !folder.boolValue else {
                return nil
            }
            let roots = [AppFolders.cache, AppFolders.storage].compactMap { realPath($0.path) }
            guard roots.contains(where: { real.hasPrefix($0.hasSuffix("/") ? $0 : $0 + "/") }) else { return nil }
            return URL(fileURLWithPath: real)
        }

        /// The path with every symbolic link, `.` and `..` resolved; nil when it doesn't exist.
        private static func realPath(_ path: String) -> String? {
            guard let resolved = realpath(path, nil) else { return nil }
            defer { free(resolved) }
            return String(cString: resolved)
        }

        private static func show(_ items: [Any], _ call: FunctionCall) {
            guard let presenter = topViewController() else {
                call.answer(["error": "There's no screen to show the share sheet over"])
                return
            }
            let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
            // On an iPad, it points at the bottom of the screen...
            if let popover = sheet.popoverPresentationController {
                popover.sourceView = presenter.view
                popover.sourceRect = CGRect(
                    x: presenter.view.bounds.midX, y: presenter.view.bounds.maxY - 1, width: 1, height: 1)
                popover.permittedArrowDirections = []
            }
            presenter.present(sheet, animated: true)
            call.answer()
        }
    }
}

/// Something to share, with its title: the sheet's heading, and an email's subject.
private final class Titled: NSObject, UIActivityItemSource {
    private let item: Any
    private let title: String

    init(_ item: Any, title: String) {
        self.item = item
        self.title = title
    }

    func activityViewControllerPlaceholderItem(_ controller: UIActivityViewController) -> Any {
        item
    }

    func activityViewController(_ sheet: UIActivityViewController, itemForActivityType type: UIActivity.ActivityType?)
        -> Any?
    {
        item
    }

    func activityViewController(
        _ controller: UIActivityViewController, subjectForActivityType type: UIActivity.ActivityType?
    ) -> String {
        title
    }

    func activityViewControllerLinkMetadata(_ controller: UIActivityViewController) -> LPLinkMetadata? {
        guard !title.isEmpty else { return nil }
        let metadata = LPLinkMetadata()
        metadata.title = title
        if let url = item as? URL {
            metadata.originalURL = url
            metadata.url = url
            // A file shows itself, as a photo's picture...
            if url.isFileURL { metadata.iconProvider = NSItemProvider(contentsOf: url) }
        }
        return metadata
    }
}
