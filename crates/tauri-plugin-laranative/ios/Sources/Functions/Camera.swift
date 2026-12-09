import AVFoundation
import ImageIO
import PhotosUI
import UIKit
import UniformTypeIdentifiers

extension Functions {
    /// Photos and videos from the camera, and from the phone's library. Each call answers at once;
    /// what's taken or picked comes later, as the event the call names (`event`), with its `id`:
    /// the file's `path` (in the app's cache, for the app to keep where it likes), `mimeType`, and
    /// `takenAt`, `latitude` and `longitude` where they're known, as `laranative::camera::media`
    /// reads them.
    enum Camera {
        static let photoTaken = "LaraNative\\Camera\\PhotoTaken"
        static let videoRecorded = "LaraNative\\Camera\\VideoRecorded"
        static let mediaSelected = "LaraNative\\Camera\\MediaSelected"
        static let photoCancelled = "LaraNative\\Camera\\PhotoCancelled"
        static let videoCancelled = "LaraNative\\Camera\\VideoCancelled"
        /// The owner said no to the camera, now or before: `id`.
        static let permissionDenied = "LaraNative\\Camera\\PermissionDenied"

        /// `Camera.GetPhoto`: id, event. A photo, as JPEG, taken now; or `photoCancelled`.
        static func photo(_ call: FunctionCall) throws {
            try capture(call, video: false, event: call.string("event") ?? photoTaken)
        }

        /// `Camera.RecordVideo`: id, event, maxDuration (in seconds; null for no limit). A video,
        /// as QuickTime; or `videoCancelled`.
        static func video(_ call: FunctionCall) throws {
            try capture(call, video: true, event: call.string("event") ?? videoRecorded)
        }

        /// `Camera.PickMedia`: id, event, mediaType (`image`, `video` or `all`), multiple, maxItems.
        /// The phone's own picker, which needs no permission, as the app sees only what's picked:
        /// `files`, none if the owner cancels. HEIC photos and HEVC videos come as JPEG and H.264.
        static func pick(_ call: FunctionCall) throws {
            var configuration = PHPickerConfiguration()
            switch call.string("mediaType") {
            case "image": configuration.filter = .images
            case "video": configuration.filter = .videos
            default: configuration.filter = .any(of: [.images, .videos])
            }
            // As many as maxItems, or with no limit (0)...
            let most = Int(call.number("maxItems") ?? 0)
            configuration.selectionLimit = call.bool("multiple") == true ? max(most, 0) : 1
            configuration.preferredAssetRepresentationMode = .compatible
            let id = call.string("id")
            let event = call.string("event") ?? mediaSelected

            DispatchQueue.main.async {
                guard let presenter = topViewController() else {
                    call.fail(FunctionError("UNAVAILABLE", "There's no screen to show the picker over"))
                    return
                }
                LibraryPicker.open(configuration, over: presenter, id: id, event: event)
                call.answer()
            }
        }

        private static func capture(_ call: FunctionCall, video: Bool, event: String) throws {
            guard hasUsageDescription("NSCameraUsageDescription"),
                !video || hasUsageDescription("NSMicrophoneUsageDescription")
            else {
                throw FunctionError.notInstalled("The camera", plugin: "camera")
            }
            let id = call.string("id")
            let limit = call.number("maxDuration")

            DispatchQueue.main.async {
                guard UIImagePickerController.isSourceTypeAvailable(.camera) else {
                    call.fail(FunctionError("UNAVAILABLE", "This device has no camera"))
                    return
                }
                call.answer()
                allowed { granted in
                    if granted {
                        CameraScreen.open(video: video, limit: limit, id: id, event: event)
                    } else {
                        EventSink.send(permissionDenied, ["id": id])
                    }
                }
            }
        }

        /// Whether the app may use the camera, asking the owner the first time: on the main thread.
        private static func allowed(_ then: @escaping (Bool) -> Void) {
            switch AVCaptureDevice.authorizationStatus(for: .video) {
            case .authorized:
                then(true)
            case .notDetermined:
                AVCaptureDevice.requestAccess(for: .video) { granted in DispatchQueue.main.async { then(granted) } }
            default:
                then(false)
            }
        }
    }
}

/// The camera's own screen, over the app, while it's open.
private final class CameraScreen: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
    /// The one open, kept while it is, as the picker holds its delegate weakly.
    private static var current: CameraScreen?

    private let video: Bool
    private let id: String?
    private let event: String

    private init(video: Bool, id: String?, event: String) {
        self.video = video
        self.id = id
        self.event = event
    }

    static func open(video: Bool, limit: Double?, id: String?, event: String) {
        let screen = CameraScreen(video: video, id: id, event: event)
        guard let presenter = topViewController() else {
            screen.finish(nil)
            return
        }
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.mediaTypes = [(video ? UTType.movie : UTType.image).identifier]
        if video {
            picker.cameraCaptureMode = .video
            picker.videoQuality = .typeHigh
            if let limit, limit > 0 { picker.videoMaximumDuration = limit }
        }
        picker.delegate = screen
        current = screen
        presenter.present(picker, animated: true)
    }

    func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
        picker.dismiss(animated: true)
        finish(nil)
    }

    func imagePickerController(
        _ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]
    ) {
        picker.dismiss(animated: true)
        DispatchQueue.global(qos: .userInitiated).async {
            let file = self.video ? Self.keepVideo(info) : Self.keepPhoto(info)
            DispatchQueue.main.async { self.finish(file) }
        }
    }

    /// Tell the app what was taken, or that nothing was.
    private func finish(_ file: [String: Any]?) {
        CameraScreen.current = nil
        guard let file else {
            EventSink.send(video ? Functions.Camera.videoCancelled : Functions.Camera.photoCancelled, ["id": id])
            return
        }
        var payload: [String: Any?] = file
        payload.updateValue(id, forKey: "id")
        EventSink.send(event, payload)
    }

    /// The photo as JPEG, upright by its orientation, with what the camera says of it (its EXIF).
    private static func keepPhoto(_ info: [UIImagePickerController.InfoKey: Any]) -> [String: Any]? {
        guard let image = info[.originalImage] as? UIImage, let pixels = image.cgImage,
            let file = try? AppFolders.newFile(in: "camera", prefix: "photo", extension: "jpg"),
            let destination = CGImageDestinationCreateWithURL(file as CFURL, UTType.jpeg.identifier as CFString, 1, nil)
        else { return nil }

        var metadata = info[.mediaMetadata] as? [String: Any] ?? [:]
        let orientation = CGImagePropertyOrientation(image.imageOrientation).rawValue
        metadata[kCGImagePropertyOrientation as String] = orientation
        var tiff = metadata[kCGImagePropertyTIFFDictionary as String] as? [String: Any] ?? [:]
        tiff[kCGImagePropertyTIFFOrientation as String] = orientation
        metadata[kCGImagePropertyTIFFDictionary as String] = tiff
        metadata[kCGImageDestinationLossyCompressionQuality as String] = 0.9
        CGImageDestinationAddImage(destination, pixels, metadata as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { return nil }

        var details = MediaFile.photo(file)
        if details["takenAt"] == nil { details["takenAt"] = MediaFile.iso(Date()) }
        return details
    }

    private static func keepVideo(_ info: [UIImagePickerController.InfoKey: Any]) -> [String: Any]? {
        guard let movie = info[.mediaURL] as? URL else { return nil }
        let type = movie.pathExtension.isEmpty ? "mov" : movie.pathExtension.lowercased()
        guard let file = try? AppFolders.newFile(in: "camera", prefix: "video", extension: type),
            (try? FileManager.default.moveItem(at: movie, to: file)) != nil
        else { return nil }
        return [
            "path": file.path, "mimeType": AppFolders.mimeType(file, otherwise: "video/quicktime"),
            "takenAt": MediaFile.iso(Date()),
        ]
    }
}

/// The phone's photo library's own picker, while it's open.
private final class LibraryPicker: NSObject, PHPickerViewControllerDelegate {
    private static var current: LibraryPicker?

    private let id: String?
    private let event: String

    private init(id: String?, event: String) {
        self.id = id
        self.event = event
    }

    static func open(
        _ configuration: PHPickerConfiguration, over presenter: UIViewController, id: String?, event: String
    ) {
        let picker = PHPickerViewController(configuration: configuration)
        let delegate = LibraryPicker(id: id, event: event)
        picker.delegate = delegate
        current = delegate
        presenter.present(picker, animated: true)
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        LibraryPicker.current = nil
        let (id, event) = (self.id, self.event)
        Task {
            var files: [[String: Any]] = []
            for result in results {
                if let file = await Self.keep(result.itemProvider) { files.append(file) }
            }
            EventSink.send(event, ["id": id, "files": files])
        }
    }

    /// Copy what was picked into the app's cache, which the library lends only for a moment.
    private static func keep(_ provider: NSItemProvider) async -> [String: Any]? {
        let video = provider.hasItemConformingToTypeIdentifier(UTType.movie.identifier)
        let kind: UTType = video ? .movie : .image
        guard let type = provider.registeredTypeIdentifiers.first(where: { UTType($0)?.conforms(to: kind) == true })
        else { return nil }

        let kept: URL? = await withCheckedContinuation { continuation in
            provider.loadFileRepresentation(forTypeIdentifier: type) { lent, _ in
                guard let lent else { return continuation.resume(returning: nil) }
                let fileType =
                    lent.pathExtension.isEmpty
                    ? UTType(type)?.preferredFilenameExtension ?? "bin" : lent.pathExtension.lowercased()
                let file = try? AppFolders.newFile(in: "picked", prefix: video ? "video" : "photo", extension: fileType)
                guard let file, (try? FileManager.default.copyItem(at: lent, to: file)) != nil else {
                    return continuation.resume(returning: nil)
                }
                continuation.resume(returning: file)
            }
        }
        guard let kept else { return nil }
        return video ? await MediaFile.video(kept) : MediaFile.photo(kept)
    }
}

/// What a photo or video file says of itself: when and where it was taken, where it says.
enum MediaFile {
    static func iso(_ date: Date) -> String {
        ISO8601DateFormatter().string(from: date)
    }

    /// A photo's path and type, and from its EXIF, when it was taken (in the phone's time zone
    /// unless it says its own) and where (its GPS).
    static func photo(_ file: URL) -> [String: Any] {
        var details: [String: Any] = [
            "path": file.path, "mimeType": AppFolders.mimeType(file, otherwise: "image/jpeg"),
        ]
        guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
            let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [String: Any]
        else { return details }

        let exif = properties[kCGImagePropertyExifDictionary as String] as? [String: Any] ?? [:]
        if let taken = exif[kCGImagePropertyExifDateTimeOriginal as String] as? String {
            let format = DateFormatter()
            format.locale = Locale(identifier: "en_US_POSIX")
            format.dateFormat = "yyyy:MM:dd HH:mm:ss"
            if let offset = exif[kCGImagePropertyExifOffsetTimeOriginal as String] as? String {
                format.timeZone = timeZone(offset)
            }
            if let date = format.date(from: taken) { details["takenAt"] = iso(date) }
        }

        let gps = properties[kCGImagePropertyGPSDictionary as String] as? [String: Any] ?? [:]
        if let latitude = (gps[kCGImagePropertyGPSLatitude as String] as? NSNumber)?.doubleValue,
            let longitude = (gps[kCGImagePropertyGPSLongitude as String] as? NSNumber)?.doubleValue
        {
            let south = gps[kCGImagePropertyGPSLatitudeRef as String] as? String == "S"
            let west = gps[kCGImagePropertyGPSLongitudeRef as String] as? String == "W"
            details["latitude"] = south ? -latitude : latitude
            details["longitude"] = west ? -longitude : longitude
        }
        return details
    }

    /// A video's path and type, and when and where it was recorded, as its metadata says.
    static func video(_ file: URL) async -> [String: Any] {
        var details: [String: Any] = [
            "path": file.path, "mimeType": AppFolders.mimeType(file, otherwise: "video/quicktime"),
        ]
        let asset = AVURLAsset(url: file)
        if let created = try? await asset.load(.creationDate), let date = try? await created.load(.dateValue) {
            details["takenAt"] = iso(date)
        }
        if let metadata = try? await asset.load(.metadata) {
            let places =
                AVMetadataItem.metadataItems(from: metadata, filteredByIdentifier: .quickTimeMetadataLocationISO6709)
                + AVMetadataItem.metadataItems(from: metadata, filteredByIdentifier: .commonIdentifierLocation)
            for place in places {
                guard let text = try? await place.load(.stringValue), let position = iso6709(text) else { continue }
                details["latitude"] = position.latitude
                details["longitude"] = position.longitude
                break
            }
        }
        return details
    }

    /// `+13:00`'s time zone.
    private static func timeZone(_ offset: String) -> TimeZone? {
        let parts = offset.dropFirst().split(separator: ":").compactMap { Int($0) }
        guard let sign = offset.first, sign == "+" || sign == "-", parts.count == 2 else { return nil }
        return TimeZone(secondsFromGMT: (sign == "-" ? -1 : 1) * (parts[0] * 3600 + parts[1] * 60))
    }

    /// The latitude and longitude of an ISO 6709 place, as `+36.8485+174.7633+012.000/`.
    private static func iso6709(_ text: String) -> (latitude: Double, longitude: Double)? {
        let numbers = text.split(whereSeparator: { $0 == "/" }).first.map(String.init) ?? text
        var values: [Double] = []
        var current = ""
        for character in numbers {
            if character == "+" || character == "-", !current.isEmpty {
                values.append(Double(current) ?? .nan)
                current = ""
            }
            current.append(character)
        }
        if !current.isEmpty { values.append(Double(current) ?? .nan) }
        guard values.count >= 2, !values[0].isNaN, !values[1].isNaN else { return nil }
        return (values[0], values[1])
    }
}

extension CGImagePropertyOrientation {
    init(_ orientation: UIImage.Orientation) {
        switch orientation {
        case .up: self = .up
        case .upMirrored: self = .upMirrored
        case .down: self = .down
        case .downMirrored: self = .downMirrored
        case .left: self = .left
        case .leftMirrored: self = .leftMirrored
        case .right: self = .right
        case .rightMirrored: self = .rightMirrored
        @unknown default: self = .up
        }
    }
}
