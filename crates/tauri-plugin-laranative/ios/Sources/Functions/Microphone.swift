import AVFoundation

extension Functions {
    /// Recording audio, such as a voice note, as M4A (AAC). The recording goes to the app as the
    /// event `Microphone.Start` names, once it stops: its `path` (in the app's cache), `mimeType`,
    /// and the call's `id`.
    enum Microphone {
        static let recorded = "LaraNative\\Microphone\\Recorded"
        /// A recording that failed, such as when the microphone was taken away: `id`.
        static let cancelled = "LaraNative\\Microphone\\Cancelled"

        /// `Microphone.Start`: id, event, format (`m4a`), maxDuration (in seconds; null for no
        /// limit). Asks the owner the first time; answers once it's recording. A recording that
        /// was going stops first, and goes to the app.
        static func start(_ call: FunctionCall) throws {
            guard hasUsageDescription("NSMicrophoneUsageDescription") else {
                throw FunctionError.notInstalled("Recording", plugin: "microphone")
            }
            let id = call.string("id")
            let event = call.string("event") ?? recorded
            let limit = call.number("maxDuration").flatMap { $0 > 0 ? $0 : nil }
            allowed { granted in
                guard granted else {
                    call.fail(
                        FunctionError(
                            "PERMISSION_DENIED", "The microphone isn't allowed: the app's page in Settings allows it"))
                    return
                }
                do {
                    Recording.current?.finish(successfully: true)
                    try Recording.begin(id: id, event: event, limit: limit)
                    call.answer()
                } catch let error as FunctionError {
                    call.fail(error)
                } catch {
                    call.fail(
                        FunctionError("UNAVAILABLE", "The microphone can't record: \(error.localizedDescription)"))
                }
            }
        }

        /// `Microphone.Stop`: the recording goes to the app. Nothing, when there's none.
        static func stop(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                Recording.current?.finish(successfully: true)
                call.answer()
            }
        }

        static func pause(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                Recording.current?.pause()
                call.answer()
            }
        }

        static func resume(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                Recording.current?.resume()
                call.answer()
            }
        }

        /// `Microphone.GetStatus`: status, `idle`, `recording` or `paused`.
        static func status(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                let status = Recording.current.map { $0.paused ? "paused" : "recording" } ?? "idle"
                call.answer(["status": status])
            }
        }

        /// `Microphone.GetLevel`: level, how loud it is now, from 0 to 1, for a meter; 0 when it
        /// isn't recording.
        static func level(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                call.answer(["level": Recording.current?.level() ?? 0])
            }
        }

        /// `Microphone.GetRecording`: the last recording, as its event brought it (path, mimeType,
        /// id); path is null before there's been one.
        static func recording(_ call: FunctionCall) throws {
            DispatchQueue.main.async {
                call.answer(Recording.last ?? ["path": nil])
            }
        }

        /// Whether the app may record, asking the owner the first time: on the main thread.
        private static func allowed(_ then: @escaping (Bool) -> Void) {
            let answer = { (granted: Bool) in DispatchQueue.main.async { then(granted) } }
            if #available(iOS 17.0, *) {
                AVAudioApplication.requestRecordPermission(completionHandler: answer)
            } else {
                AVAudioSession.sharedInstance().requestRecordPermission(answer)
            }
        }
    }
}

/// The recording, while there is one. Used on the main thread.
private final class Recording: NSObject, AVAudioRecorderDelegate {
    static var current: Recording?
    /// What the last recording's event brought.
    static var last: [String: Any?]?

    private let recorder: AVAudioRecorder
    private let id: String?
    private let event: String
    private var timer: Timer?
    private var interruptionObserver: NSObjectProtocol?
    private(set) var paused = false
    private var finished = false

    deinit {
        if let observer = interruptionObserver {
            NotificationCenter.default.removeObserver(observer)
        }
    }

    private init(recorder: AVAudioRecorder, id: String?, event: String) {
        self.recorder = recorder
        self.id = id
        self.event = event
    }

    static func begin(id: String?, event: String, limit: TimeInterval?) throws {
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker])
        try session.setActive(true)

        let file = try AppFolders.newFile(in: "recordings", prefix: "recording", extension: "m4a")
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatMPEG4AAC,
            AVSampleRateKey: 44_100,
            AVNumberOfChannelsKey: 1,
            AVEncoderAudioQualityKey: AVAudioQuality.high.rawValue,
        ]
        let recorder = try AVAudioRecorder(url: file, settings: settings)
        recorder.isMeteringEnabled = true
        let recording = Recording(recorder: recorder, id: id, event: event)
        recorder.delegate = recording
        guard recorder.record() else {
            recorder.deleteRecording()
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
            throw FunctionError("UNAVAILABLE", "The microphone didn't start recording")
        }
        current = recording
        recording.interruptionObserver = NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification,
            object: session,
            queue: .main
        ) { [weak recording] notification in
            guard let recording,
                let rawType = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
                let type = AVAudioSession.InterruptionType(rawValue: rawType)
            else { return }
            switch type {
            case .began:
                recording.pause()
            case .ended:
                let rawOptions = notification.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
                let options = AVAudioSession.InterruptionOptions(rawValue: rawOptions)
                if options.contains(.shouldResume) {
                    try? AVAudioSession.sharedInstance().setActive(true)
                    recording.resume()
                }
            @unknown default:
                break
            }
        }
        // It stops by itself at its limit, which time paused doesn't count towards...
        if let limit {
            recording.timer = Timer.scheduledTimer(withTimeInterval: 0.2, repeats: true) { [weak recording] _ in
                guard let recording, recording.recorder.currentTime >= limit else { return }
                recording.finish(successfully: true)
            }
        }
    }

    func pause() {
        guard !paused else { return }
        recorder.pause()
        paused = true
    }

    func resume() {
        guard paused else { return }
        paused = !recorder.record()
    }

    /// How loud it is, from 0 to 1: the average power, from decibels.
    func level() -> Double {
        guard !paused else { return 0 }
        recorder.updateMeters()
        return min(max(pow(10, Double(recorder.averagePower(forChannel: 0)) / 20), 0), 1)
    }

    /// Stop, and tell the app: its recording, or that it failed.
    func finish(successfully: Bool) {
        guard !finished else { return }
        finished = true
        timer?.invalidate()
        if let observer = interruptionObserver {
            NotificationCenter.default.removeObserver(observer)
            interruptionObserver = nil
        }
        recorder.stop()
        if Recording.current === self { Recording.current = nil }
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)

        guard successfully else {
            recorder.deleteRecording()
            EventSink.send(Functions.Microphone.cancelled, ["id": id])
            return
        }
        let file = recorder.url
        let recording: [String: Any?] = [
            "path": file.path, "mimeType": AppFolders.mimeType(file, otherwise: "audio/mp4"), "id": id,
        ]
        Recording.last = recording
        EventSink.send(event, recording)
    }

    func audioRecorderDidFinishRecording(_ recorder: AVAudioRecorder, successfully: Bool) {
        DispatchQueue.main.async { self.finish(successfully: successfully) }
    }

    func audioRecorderEncodeErrorDidOccur(_ recorder: AVAudioRecorder, error: Error?) {
        DispatchQueue.main.async { self.finish(successfully: false) }
    }
}
