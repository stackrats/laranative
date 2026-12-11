import AVFoundation
import Foundation

extension Functions {
    /// Voice recordings, played back: one at a time.
    enum Audio {
        /// What's playing. On the main thread.
        private static var player: AVAudioPlayer?

        /// `Audio.Play`: path. Answers once the recording is playing.
        static func play(_ call: FunctionCall) throws {
            let path = try call.required("path")
            DispatchQueue.main.async {
                do {
                    let player = try AVAudioPlayer(contentsOf: URL(fileURLWithPath: path))
                    Self.player?.stop()
                    let session = AVAudioSession.sharedInstance()
                    try session.setCategory(.playback, mode: .spokenAudio)
                    try session.setActive(true)
                    guard player.play() else {
                        call.fail(FunctionError("PLAYBACK_FAILED", "The recording couldn’t be played"))
                        return
                    }
                    Self.player = player
                    call.answer()
                } catch {
                    call.fail(FunctionError("PLAYBACK_FAILED", "The recording couldn’t be opened"))
                }
            }
        }

        /// `Audio.Stop`.
        static func stop(_ call: FunctionCall) {
            DispatchQueue.main.async {
                Self.player?.stop()
                Self.player = nil
                call.answer()
            }
        }
    }
}
