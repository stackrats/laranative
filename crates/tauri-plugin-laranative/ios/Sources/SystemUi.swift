import ContactsUI
import EventKit
import EventKitUI
import QuickLook
import UIKit
import UniformTypeIdentifiers

/// The phone's own pickers and screens, which the owner uses and the app hears back from: the file
/// picker (`File.Pick`), the contact picker (`Contacts.Pick`), and the calendar's screen for a new
/// event (`Calendar.Add`). None needs a permission: the app sees only what the owner picks or adds.
/// And iOS's own viewer, for a file of the app's (`File.Open`), and the screen: kept awake (`System.KeepAwake`), and held upright or sideways
/// (`System.Orientation`). Each is a function in the registry, like any other, which answers once
/// the owner's done.
final class SystemUi: NSObject {
    /// Which ways the app's own screens may turn: all, unless the app holds them one way. A view
    /// controller of LaraNative's own (the screens' window, with no web view) answers with it.
    static var orientations: UIInterfaceOrientationMask = .all

    /// The one that's the pickers' delegate, and keeps the calls waiting on them. On the main thread.
    private static let shared = SystemUi()

    private var picking: FunctionCall?
    private var choosing: FunctionCall?
    private var adding: FunctionCall?
    private lazy var events = EKEventStore()

    private func present(_ controller: UIViewController, for call: FunctionCall) -> Bool {
        guard let presenter = topViewController() else {
            call.fail(FunctionError("UNAVAILABLE", "There's nothing to show it over"))
            return false
        }
        presenter.present(controller, animated: true)
        return true
    }

    /// `File.Pick`: the file picker, for `types` (MIME types; any, when there are none).
    static func pickFiles(_ call: FunctionCall) {
        let types = call.parameters["types"] as? [String] ?? []
        let multiple = call.bool("multiple") ?? false
        DispatchQueue.main.async { Self.shared.pickFiles(call, types: types, multiple: multiple) }
    }

    private func pickFiles(_ call: FunctionCall, types: [String], multiple: Bool) {
        let kinds = types.compactMap { UTType(mimeType: $0) }
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: kinds.isEmpty ? [.item] : kinds, asCopy: true)
        picker.allowsMultipleSelection = multiple
        picker.delegate = self
        picking?.answer(["files": [Any]()])
        picking = call
        if !present(picker, for: call) { picking = nil }
    }

    /// `File.Open`: the file at `path`, in iOS's own viewer, over the app. Only a file that's
    /// `shareable`: the owner can send it on from there.
    static func openFile(_ call: FunctionCall) throws {
        let path = try call.required("path")
        guard let file = Functions.Share.shareable(path) else {
            throw FunctionError("NOT_FOUND", "There's no file of the app's to open at \(path)")
        }
        DispatchQueue.main.async {
            guard QLPreviewController.canPreview(file as NSURL) else {
                call.fail(FunctionError("UNAVAILABLE", "iOS can't show \(file.lastPathComponent)"))
                return
            }
            if Self.shared.present(FileViewer(file), for: call) { call.answer() }
        }
    }

    /// `Contacts.Pick`: the contact picker, for a phone number or an email address.
    static func pickContact(_ call: FunctionCall) {
        let email = call.string("detail") == "email"
        DispatchQueue.main.async { Self.shared.pickContact(call, email: email) }
    }

    private func pickContact(_ call: FunctionCall, email: Bool) {
        let picker = CNContactPickerViewController()
        let key = email ? CNContactEmailAddressesKey : CNContactPhoneNumbersKey
        picker.displayedPropertyKeys = [key]
        picker.predicateForEnablingContact = NSPredicate(format: "%K.@count > 0", key)
        // A contact opens, to pick which of its numbers (or addresses)...
        picker.predicateForSelectionOfContact = NSPredicate(value: false)
        picker.predicateForSelectionOfProperty = NSPredicate(format: "key == %@", key)
        picker.delegate = self
        choosing?.answer(["contact": nil])
        choosing = call
        if !present(picker, for: call) { choosing = nil }
    }

    /// `Calendar.Add`: the calendar's screen for the event, filled in, for the owner to add. It
    /// answers once they're done: `saved`, or `cancelled`. Before iOS 17, that screen needed the
    /// app to have the calendar's permission, which it doesn't ask.
    static func addEvent(_ call: FunctionCall) {
        guard #available(iOS 17.0, *) else {
            call.fail(FunctionError("UNAVAILABLE", "Adding to the calendar needs iOS 17"))
            return
        }
        let details = call.parameters
        DispatchQueue.main.async { Self.shared.addEvent(call, details) }
    }

    private func addEvent(_ call: FunctionCall, _ details: [String: Any]) {
        let date = { (key: String) in Date(timeIntervalSince1970: ((details[key] as? NSNumber)?.doubleValue ?? 0) / 1000) }
        let event = EKEvent(eventStore: events)
        event.title = details["title"] as? String
        event.startDate = date("starts")
        event.endDate = date("ends")
        event.isAllDay = details["all_day"] as? Bool ?? false
        event.location = details["location"] as? String
        event.notes = details["notes"] as? String
        let editor = EKEventEditViewController()
        editor.eventStore = events
        editor.event = event
        editor.editViewDelegate = self
        adding?.answer(["outcome": "cancelled"])
        adding = call
        if !present(editor, for: call) { adding = nil }
    }

    /// `System.KeepAwake`: the screen kept on while the app's open, or let sleep again.
    static func keepAwake(_ call: FunctionCall) {
        let on = call.bool("on") ?? false
        DispatchQueue.main.async {
            UIApplication.shared.isIdleTimerDisabled = on
            call.answer()
        }
    }

    /// `System.Orientation`: the app turned upright or sideways, and held so where its screens are
    /// LaraNative's own window (with no web view), or let turn. With a web view, its window is
    /// Tauri's, so it turns, and turns again with the phone.
    static func lockOrientation(_ call: FunctionCall) {
        let name = call.string("orientation") ?? "any"
        DispatchQueue.main.async {
            Self.hold(name)
            call.answer()
        }
    }

    private static func hold(_ name: String) {
        let mask: UIInterfaceOrientationMask =
            name == "portrait" ? .portrait : name == "landscape" ? .landscape : .all
        Self.orientations = mask
        guard let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first else {
            return
        }
        for window in scene.windows { window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations() }
        if mask != .all { scene.requestGeometryUpdate(.iOS(interfaceOrientations: mask)) { _ in } }
    }

    /// Copy a picked file into the app's storage, where it's the app's to keep: its path, name, type
    /// and size, as `laranative::file::PickedFile` reads them.
    private static func keep(_ url: URL) throws -> [String: Any] {
        let files = FileManager.default
        // Its own folder, so files with the same name don't meet...
        let folder = AppFolders.picked.appendingPathComponent(
            "\(Int(Date().timeIntervalSince1970 * 1000))-\(UUID().uuidString.prefix(8))", isDirectory: true)
        try files.createDirectory(at: folder, withIntermediateDirectories: true)
        let kept = folder.appendingPathComponent(url.lastPathComponent)
        try files.copyItem(at: url, to: kept)
        let size = (try? files.attributesOfItem(atPath: kept.path)[.size] as? NSNumber)?.int64Value ?? 0
        let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
        return ["path": kept.path, "name": url.lastPathComponent, "mime_type": mime, "size": size]
    }
}

/// iOS's viewer, showing one file.
private final class FileViewer: QLPreviewController, QLPreviewControllerDataSource {
    private let file: URL

    init(_ file: URL) {
        self.file = file
        super.init(nibName: nil, bundle: nil)
        dataSource = self
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("It's made with a file") }

    func numberOfPreviewItems(in controller: QLPreviewController) -> Int { 1 }

    func previewController(_ controller: QLPreviewController, previewItemAt index: Int) -> QLPreviewItem {
        file as NSURL
    }
}

extension SystemUi: UIDocumentPickerDelegate {
    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let call = picking else { return }
        picking = nil
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                call.answer(["files": try urls.map(Self.keep)])
            } catch {
                call.fail(FunctionError("FILE_FAILED", "The file couldn't be copied: \(error.localizedDescription)"))
            }
        }
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        picking?.answer(["files": [Any]()])
        picking = nil
    }
}

extension SystemUi: CNContactPickerDelegate {
    func contactPicker(_ picker: CNContactPickerViewController, didSelect property: CNContactProperty) {
        guard let call = choosing else { return }
        choosing = nil
        let name = CNContactFormatter.string(from: property.contact, style: .fullName) ?? ""
        let value = (property.value as? CNPhoneNumber)?.stringValue ?? (property.value as? String) ?? ""
        call.answer(["contact": ["name": name, "value": value]])
    }

    func contactPickerDidCancel(_ picker: CNContactPickerViewController) {
        choosing?.answer(["contact": nil])
        choosing = nil
    }
}

extension SystemUi: EKEventEditViewDelegate {
    func eventEditViewController(_ controller: EKEventEditViewController, didCompleteWith action: EKEventEditViewAction) {
        controller.dismiss(animated: true)
        adding?.answer(["outcome": action == .saved ? "saved" : "cancelled"])
        adding = nil
    }
}
