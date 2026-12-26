@_exported import LaraNative
import Foundation
import Tauri
import UIKit
import UniformTypeIdentifiers

/// The native functions every app has, which the app calls by name, such as `Dialog.Toast`: what
/// `laranative-catalog` lists as each feature's, with the parameters and answers that
/// `crates/laranative` and `go/` call them with and `conformance/calls.json` holds them to. Each
/// feature's are in a file of its own here. They go in the one registry (`NativeFunctions`, in the
/// plugin interface, `ios-api`), with the app's plugins'. Rust calls them through the plugin's
/// `call`; what comes later, such as a photo, goes back as a native event, through `EventSink`.
enum Functions {
    static let all: [String: NativeFunction] = [
        "Dialog.Alert": Dialog.alert,
        "Dialog.Toast": Dialog.toast,

        "Device.GetId": Device.id,
        "Device.GetInfo": Device.info,
        "Device.GetBatteryInfo": Device.battery,
        "Device.Vibrate": Device.vibrate,
        "Device.Flashlight": Device.flashlight,
        "Device.ToggleFlashlight": Device.toggleFlashlight,

        "Camera.GetPhoto": Camera.photo,
        "Camera.RecordVideo": Camera.video,
        "Camera.PickMedia": Camera.pick,

        "Share.Url": Share.url,
        "Share.File": Share.file,

        "File.Move": File.move,
        "File.Copy": File.copy,

        "Microphone.Start": Microphone.start,
        "Microphone.Stop": Microphone.stop,
        "Microphone.Pause": Microphone.pause,
        "Microphone.Resume": Microphone.resume,
        "Microphone.GetStatus": Microphone.status,
        "Microphone.GetLevel": Microphone.level,
        "Microphone.GetRecording": Microphone.recording,

        "Browser.Open": Browser.open,
        "Browser.OpenInApp": Browser.openInApp,
        "Browser.OpenAuth": Browser.openAuth,

        "Clipboard.WriteText": Clipboard.write,
        "Clipboard.ReadText": Clipboard.read,

        "Network.Status": Network.status,

        "System.OpenAppSettings": System.openAppSettings,

        // The phone's own pickers and screens, which answer once the owner's done, and the app's window...
        "File.Pick": SystemUi.pickFiles(_:),
        "File.Open": SystemUi.openFile,
        "Contacts.Pick": SystemUi.pickContact(_:),
        "Calendar.Add": SystemUi.addEvent(_:),
        "System.KeepAwake": SystemUi.keepAwake,
        "System.Orientation": SystemUi.lockOrientation,
        "System.PrivacyScreen": PrivacyScreen.set,

        // ...and voice recordings, played back.
        "Audio.Play": Audio.play,
        "Audio.Stop": Audio.stop,

        "SecureStorage.Set": SecureStorage.set,
        "SecureStorage.Get": SecureStorage.get,
        "SecureStorage.Delete": SecureStorage.delete,

        "Background.WhenOnline": BackgroundWork.askWhenOnline,
        "Background.Finished": BackgroundWork.finished,
    ]

    /// Put LaraNative's own in the registry, once, before any plugin's.
    static let registered: Void = {
        for (name, function) in all { NativeFunctions.register(name, owner: NativeFunctions.laraNative, function) }
    }()

    /// Run the function `name`, LaraNative's own or a plugin's, for `invoke`, with its parameters:
    /// every function Rust calls comes this way, and answers when it's done.
    static func run(_ name: String, parameters: [String: Any], invoke: Invoke) {
        _ = registered
        let call = FunctionCall(
            parameters: parameters,
            resolve: { answer in
                if let object = answer as? [String: Any] {
                    invoke.resolve(object)
                } else {
                    invoke.resolve(AnyJSON(answer))
                }
            },
            reject: { error in invoke.reject(error.message, code: error.code) })
        guard let function = NativeFunctions.named(name) else {
            call.fail(FunctionError("FUNCTION_NOT_FOUND", "There's no native function \(name) on iOS"))
            return
        }
        do {
            try function(call)
        } catch let error as FunctionError {
            call.fail(error)
        } catch {
            NSLog("LaraNative: %@ failed: %@", name, "\(error)")
            call.fail(FunctionError("UNKNOWN_ERROR", error.localizedDescription))
        }
    }
}

/// A value as JSONSerialization reads it, such as a list, for Tauri's answers, which take an object
/// or something Encodable.
struct AnyJSON: Encodable {
    let value: Any

    init(_ value: Any) {
        self.value = value
    }

    func encode(to encoder: Encoder) throws {
        switch value {
        case let object as [String: Any]:
            var container = encoder.container(keyedBy: Key.self)
            for (key, value) in object { try container.encode(AnyJSON(value), forKey: Key(key)) }
        case let list as [Any]:
            var container = encoder.unkeyedContainer()
            for value in list { try container.encode(AnyJSON(value)) }
        case let text as String:
            var container = encoder.singleValueContainer()
            try container.encode(text)
        case let number as NSNumber:
            var container = encoder.singleValueContainer()
            if CFGetTypeID(number) == CFBooleanGetTypeID() {
                try container.encode(number.boolValue)
            } else if CFNumberIsFloatType(number) {
                try container.encode(number.doubleValue)
            } else {
                try container.encode(number.int64Value)
            }
        default:
            var container = encoder.singleValueContainer()
            try container.encodeNil()
        }
    }

    private struct Key: CodingKey {
        let stringValue: String
        var intValue: Int? { nil }

        init(_ key: String) {
            stringValue = key
        }

        init?(stringValue: String) {
            self.stringValue = stringValue
        }

        init?(intValue: Int) {
            return nil
        }
    }
}

/// Where the app's files are.
enum AppFolders {
    /// The app's cache, which iOS may empty when the phone runs short of space: files the app
    /// hasn't kept yet, such as a photo just taken, and what LaraNative Dev downloads.
    static var cache: URL {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
    }

    /// The app's `storage/app`, where it keeps its files: in Application Support, under the
    /// folder that's the app's own (named by its identifier), in `laravel/`.
    static var storage: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent(Bundle.main.bundleIdentifier ?? "app", isDirectory: true)
            .appendingPathComponent("laravel/storage/app", isDirectory: true)
    }

    /// Where the files the owner picks are kept (`File.Pick`), each in a folder of its own.
    static var picked: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("picked", isDirectory: true)
    }

    /// A new file's place in the cache's `laranative/<folder>`, named by when it's made, as
    /// `photo-20261209-085301-4f1c.jpg`.
    static func newFile(in folder: String, prefix: String, extension type: String) throws -> URL {
        let directory = cache.appendingPathComponent("laranative/\(folder)", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyyMMdd-HHmmss"
        let name = "\(prefix)-\(format.string(from: Date()))-\(UUID().uuidString.prefix(4).lowercased()).\(type)"
        return directory.appendingPathComponent(name)
    }

    /// A file's MIME type, by its extension.
    static func mimeType(_ file: URL, otherwise: String = "application/octet-stream") -> String {
        UTType(filenameExtension: file.pathExtension)?.preferredMIMEType ?? otherwise
    }
}
