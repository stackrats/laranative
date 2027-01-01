import AVFoundation
import Foundation
import LaraNative
import UIKit

/// QR codes and barcodes, read with the camera: `Scanner.*`, with AVFoundation. The camera covers
/// the app until a code's read or the scan ends: the owner cancels it with its button, two minutes
/// pass, or `Scanner.Cancel` is called.
final class ScannerPlugin: NativePlugin {
    private weak var open: ScannerController?

    func register(_ plugin: PluginContext) {
        plugin.function("Scanner.CheckPermissions") { call in
            call.answer(["camera": self.cameraState()])
        }
        plugin.function("Scanner.RequestPermissions") { call in
            guard AVCaptureDevice.authorizationStatus(for: .video) == .notDetermined else {
                call.answer(["camera": self.cameraState()])
                return
            }
            AVCaptureDevice.requestAccess(for: .video) { _ in call.answer(["camera": self.cameraState()]) }
        }
        plugin.function("Scanner.Scan") { call in
            DispatchQueue.main.async { self.scan(call) }
        }
        plugin.function("Scanner.Cancel") { call in
            DispatchQueue.main.async {
                self.open?.finish(nil)
                call.answer()
            }
        }
    }

    private func cameraState() -> String {
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: return "granted"
        case .denied, .restricted: return "denied"
        default: return "prompt"
        }
    }

    private func scan(_ call: FunctionCall) {
        guard open == nil else {
            call.fail(FunctionError("BUSY", "A scan is already open"))
            return
        }
        guard AVCaptureDevice.authorizationStatus(for: .video) == .authorized,
            let camera = AVCaptureDevice.default(for: .video)
        else {
            call.fail(FunctionError("UNAVAILABLE", "The camera is unavailable or permission was denied"))
            return
        }
        guard let top = topViewController() else {
            call.fail(FunctionError("UNAVAILABLE", "There's nothing to show the camera over"))
            return
        }
        let controller = ScannerController(camera: camera) { code in
            if let code = code {
                call.answer(["content": code.content, "format": code.format])
            } else {
                call.fail(FunctionError("CANCELLED", "Scan cancelled"))
            }
        }
        guard controller.ready else {
            call.fail(FunctionError("UNAVAILABLE", "The camera couldn't start"))
            return
        }
        open = controller
        controller.modalPresentationStyle = .fullScreen
        top.present(controller, animated: true)
        // The camera has no other way out, should the owner leave it be...
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.limit) { [weak controller] in controller?.finish(nil) }
    }

    /// How long a scan waits for a code.
    private static let limit: TimeInterval = 120
}

/// The camera, full screen, reading the first code it sees.
final class ScannerController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    private static let supportedTypes: [AVMetadataObject.ObjectType] = [
        .qr, .ean13, .ean8, .upce, .code128, .code39, .code39Mod43, .code93,
        .codabar, .dataMatrix, .itf14, .interleaved2of5, .pdf417, .aztec,
    ]

    /// A plain barcode has no error correction, so one that's far off or moving can read as another
    /// number that looks right: this many frames running have to agree. These formats do have it.
    private static let agreeingFrames = 3
    private static let corrected: Set<String> = ["QR_CODE", "DATA_MATRIX", "PDF_417", "AZTEC"]

    private let session = AVCaptureSession()
    private let sessionQueue = DispatchQueue(label: "com.laranative.scanner.session")
    private let done: ((content: String, format: String)?) -> Void
    private var preview: AVCaptureVideoPreviewLayer?
    private var finished = false
    private var last: (content: String, format: String)?
    private var times = 0
    private(set) var ready = false

    init(camera: AVCaptureDevice, done: @escaping ((content: String, format: String)?) -> Void) {
        self.done = done
        super.init(nibName: nil, bundle: nil)
        guard let input = try? AVCaptureDeviceInput(device: camera), session.canAddInput(input) else { return }
        session.addInput(input)
        let output = AVCaptureMetadataOutput()
        guard session.canAddOutput(output) else { return }
        session.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: .main)
        let available = Set(output.availableMetadataObjectTypes)
        output.metadataObjectTypes = Self.supportedTypes.filter { available.contains($0) }
        ready = true
    }

    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        let preview = AVCaptureVideoPreviewLayer(session: session)
        preview.videoGravity = .resizeAspectFill
        view.layer.addSublayer(preview)
        self.preview = preview

        var configuration = UIButton.Configuration.filled()
        configuration.title = Words.laraNative("laranative_cancel")
        configuration.cornerStyle = .capsule
        let cancel = UIButton(configuration: configuration)
        cancel.addAction(UIAction { [weak self] _ in self?.finish(nil) }, for: .touchUpInside)
        cancel.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(cancel)
        NSLayoutConstraint.activate([
            cancel.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            cancel.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -32),
        ])
        // Starting the camera takes a moment, and mustn't hold up the screen...
        sessionQueue.async { [session] in session.startRunning() }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        preview?.frame = view.bounds
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection
    ) {
        let codes = objects.compactMap { object -> (content: String, format: String)? in
            guard let code = object as? AVMetadataMachineReadableCodeObject, let content = code.stringValue else {
                return nil
            }
            return (content, format(code.type))
        }
        guard let code = codes.first(where: { isLast($0) }) ?? codes.first else { return }
        times = isLast(code) ? times + 1 : 1
        last = code
        if Self.corrected.contains(code.format) || times >= Self.agreeingFrames { finish(code) }
    }

    private func isLast(_ code: (content: String, format: String)) -> Bool {
        last.map { $0 == code } ?? false
    }

    /// Done, with the code read, or without one: cancelled.
    func finish(_ code: (content: String, format: String)?) {
        guard !finished else { return }
        finished = true
        sessionQueue.async { [session] in
            if session.isRunning { session.stopRunning() }
        }
        dismiss(animated: true)
        done(code)
    }

    /// A code's format, named as Android's scanner names it.
    private func format(_ type: AVMetadataObject.ObjectType) -> String {
        switch type {
        case .qr: return "QR_CODE"
        case .ean13: return "EAN_13"
        case .ean8: return "EAN_8"
        case .upce: return "UPC_E"
        case .code128: return "CODE_128"
        case .code39, .code39Mod43: return "CODE_39"
        case .code93: return "CODE_93"
        case .codabar: return "CODABAR"
        case .dataMatrix: return "DATA_MATRIX"
        case .itf14, .interleaved2of5: return "ITF"
        case .pdf417: return "PDF_417"
        case .aztec: return "AZTEC"
        default: return "UNKNOWN"
        }
    }
}

@_cdecl("laranative_plugin_scanner")
public func laranativeScannerPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(ScannerPlugin())
}
