import Foundation
import LaraNative
import Photos
import UniformTypeIdentifiers

/// `Photos.Save`: a photo or video the app has, saved to the owner's library, once they allow the
/// app to add to it (`NSPhotoLibraryAddUsageDescription` says what for). The app can't see the
/// library: it only adds.
final class PhotosPlugin: NativePlugin {
    func register(_ plugin: PluginContext) {
        plugin.function("Photos.Save") { call in self.save(call) }
    }

    private func save(_ call: FunctionCall) {
        let url = URL(fileURLWithPath: call.string("path") ?? "")
        guard FileManager.default.fileExists(atPath: url.path) else {
            call.fail(FunctionError("NOT_FOUND", "There's no file at \(url.path)"))
            return
        }
        let kind = UTType(filenameExtension: url.pathExtension)
        let video = kind?.conforms(to: .movie) ?? false
        guard video || (kind?.conforms(to: .image) ?? false) else {
            call.fail(FunctionError("UNSUPPORTED", "\(url.lastPathComponent) isn't a photo or a video"))
            return
        }
        PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
            guard status == .authorized || status == .limited else {
                call.fail(FunctionError("PERMISSION_DENIED", "The app may not add to the library"))
                return
            }
            PHPhotoLibrary.shared().performChanges({
                if video {
                    PHAssetChangeRequest.creationRequestForAssetFromVideo(atFileURL: url)
                } else {
                    PHAssetChangeRequest.creationRequestForAssetFromImage(atFileURL: url)
                }
            }) { saved, error in
                if saved {
                    call.answer()
                } else {
                    call.fail(FunctionError("SAVE_FAILED", "It couldn't be saved: \(error?.localizedDescription ?? "")"))
                }
            }
        }
    }
}

@_cdecl("laranative_plugin_photos")
public func laranativePhotosPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(PhotosPlugin())
}
