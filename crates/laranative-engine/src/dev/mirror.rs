//! A device's screen in the dev console, as it is: native screens, pages, the keyboard and the
//! system's own dialogs alike. `screenrecord` films it as H.264, which goes to the console's socket
//! as it comes, for the browser to decode; the console sends taps, swipes, typing and keys back,
//! which `adb shell input` does on the device.
//!
//! The console's first message is the video's size and the device's, as JSON; then a screenshot,
//! as JSON, for a screen that isn't changing; then the video, in binary messages. `screenrecord` stops after three minutes, so it starts again, with a key frame.
//!
//! An iOS simulator's screen is a screenshot at a time instead: `simctl io screenshot`, as JPEG,
//! a few times a second while it changes and less often while it doesn't, for as long as the
//! console watches. (`simctl io recordVideo` writes its movie only once it stops, so it can't be
//! streamed.) The first message is its size, with `"format": "jpeg"`, then each screenshot is a
//! binary message. Nothing comes back: `simctl` has no way to tap or type on a simulator, so the
//! console shows it, view only.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

/// The video's width: enough to read, small enough to stream over USB or Wi-Fi without lag.
const WIDTH: u32 = 720;
/// A recording that ends sooner than this didn't really start: the device has gone, or it can't
/// film the screen.
const TOO_SOON: Duration = Duration::from_secs(2);
/// How often a simulator's screen is taken while it changes: `simctl` takes a quarter of a second
/// or so for each, so a few times a second is what it can do...
const FRAME_EVERY: Duration = Duration::from_millis(250);
/// ...and while it doesn't, less and less often, down to once a second.
const STILL_EVERY: Duration = Duration::from_secs(1);
/// How long a screenshot may take before it's given up on.
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(10);
/// How often the list of simulators is looked at while a screenshot is taken: one that's shutting
/// down hangs `simctl` until it gives up.
const SHUT_DOWN_CHECK: Duration = Duration::from_millis(250);
/// Screenshots that fail in a row, of a simulator that's still booted, before the console is told.
const FAILURES: u32 = 3;
const SHUT_DOWN: &str = "The simulator was shut down. Preview it again once it's booted.";

/// Stream `serial`'s screen to `socket`, and do what comes back, until either side goes.
pub(crate) async fn stream(adb: PathBuf, serial: String, socket: WebSocket) {
    let (mut sink, mut incoming) = socket.split();
    let Some((width, height)) = screen_size(&adb, &serial).await else {
        let _ = sink
            .send(Message::Text(json!({ "error": "The device's screen size couldn't be read." }).to_string().into()))
            .await;
        return;
    };
    let (video_width, video_height) = video_size(width, height);
    let size = json!({ "width": video_width, "height": video_height, "device": { "width": width, "height": height } });
    if sink.send(Message::Text(size.to_string().into())).await.is_err() {
        return;
    }

    // The screen as it is now: `screenrecord` films only what changes, so a still screen would
    // never show...
    if let Some(still) = screenshot(&adb, &serial).await {
        let message = json!({ "still": format!("data:image/png;base64,{}", BASE64.encode(still)) });
        if sink.send(Message::Text(message.to_string().into())).await.is_err() {
            return;
        }
    }

    loop {
        let started = Instant::now();
        let mut recording = match tokio::process::Command::new(&adb)
            .args(["-s", &serial, "exec-out", "screenrecord", "--output-format=h264"])
            .arg(format!("--size={video_width}x{video_height}"))
            .args(["--bit-rate=6000000", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(recording) => recording,
            Err(error) => {
                let _ = sink
                    .send(Message::Text(json!({ "error": format!("adb didn't run: {error}") }).to_string().into()))
                    .await;
                return;
            }
        };
        let Some(mut video) = recording.stdout.take() else { return };
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            tokio::select! {
                read = video.read(&mut buffer) => match read {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        if sink.send(Message::Binary(buffer[..count].to_vec().into())).await.is_err() {
                            return;
                        }
                    }
                },
                message = incoming.next() => match message {
                    Some(Ok(Message::Text(text))) => act(&adb, &serial, text.as_str()).await,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                    Some(Ok(_)) => {}
                },
            }
        }
        if started.elapsed() < TOO_SOON {
            let message = "The device's screen couldn't be filmed: is it still connected, and unlocked?";
            let _ = sink.send(Message::Text(json!({ "error": message }).to_string().into())).await;
            return;
        }
        // Three minutes up: film it again, from a key frame...
    }
}

/// A screenshot of the device's screen, as PNG.
async fn screenshot(adb: &PathBuf, serial: &str) -> Option<Vec<u8>> {
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::process::Command::new(adb)
            .args(["-s", serial, "exec-out", "screencap", "-p"])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    (output.status.success() && output.stdout.starts_with(b"\x89PNG")).then_some(output.stdout)
}

/// The device's screen, in pixels: its override, if it has one, else its own.
async fn screen_size(adb: &PathBuf, serial: &str) -> Option<(u32, u32)> {
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::process::Command::new(adb)
            .args(["-s", serial, "shell", "wm", "size"])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    parse_size(&String::from_utf8_lossy(&output.stdout))
}

fn parse_size(text: &str) -> Option<(u32, u32)> {
    let size = |label: &str| {
        text.lines().find_map(|line| line.trim().strip_prefix(label)).and_then(|size| {
            let (width, height) = size.trim().split_once('x')?;
            Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
        })
    };
    size("Override size:").or_else(|| size("Physical size:"))
}

/// The video's size: [`WIDTH`] wide, or the screen's own if that's less, and as tall as the screen
/// is for it, both in the multiples of 16 a video encoder takes.
fn video_size(width: u32, height: u32) -> (u32, u32) {
    let video_width = WIDTH.min(width) / 16 * 16;
    let video_height = (u64::from(height) * u64::from(video_width) / u64::from(width.max(1))) as u32 / 16 * 16;
    (video_width.max(16), video_height.max(16))
}

/// What the console asks of the device, in its pixels.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Input {
    Tap([u32; 2]),
    /// From, to, and how long it takes, in milliseconds: a long press, when it doesn't move.
    Swipe([u32; 5]),
    Text(String),
    /// An Android key code: 4 is back, 3 home, 66 enter, 67 delete.
    Key(u32),
}

async fn act(adb: &PathBuf, serial: &str, message: &str) {
    // Anything else isn't the screen's to do...
    let Ok(input) = serde_json::from_str::<Input>(message) else { return };
    let args: Vec<String> = match input {
        Input::Tap([x, y]) => vec!["tap".into(), x.to_string(), y.to_string()],
        Input::Swipe([x1, y1, x2, y2, millis]) => {
            vec!["swipe".into(), x1.to_string(), y1.to_string(), x2.to_string(), y2.to_string(), millis.to_string()]
        }
        Input::Text(text) if !text.is_empty() => vec!["text".into(), shell_text(&text)],
        Input::Text(_) => return,
        Input::Key(code) => vec!["keyevent".into(), code.to_string()],
    };
    // A device that's gone takes nothing: the video stops, and the console says so...
    let _ = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::process::Command::new(adb)
            .args(["-s", serial, "shell", "input"])
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await;
}

/// `text` for `input text`, through the device's shell: spaces as `%s`, which `input` reads as
/// spaces, and the rest quoted, so nothing in it is the shell's.
fn shell_text(text: &str) -> String {
    format!("'{}'", text.replace(' ', "%s").replace('\'', r"'\''"))
}

/// Show the simulator `udid`'s screen on `socket`, a screenshot at a time, until either goes.
/// `booted` says whether it still is, by the latest list of simulators.
pub(crate) async fn simulator(
    simctl: PathBuf,
    udid: String,
    booted: impl Fn() -> bool + Send + Sync,
    socket: WebSocket,
) {
    let (sink, incoming) = socket.split();
    watch_simulator(&simctl, &udid, booted, sink, incoming).await;
}

/// [`simulator`], sending to `sink` while `incoming` is open.
async fn watch_simulator<E>(
    simctl: &Path,
    udid: &str,
    booted: impl Fn() -> bool,
    mut sink: impl Sink<Message> + Unpin,
    mut incoming: impl Stream<Item = Result<Message, E>> + Unpin,
) {
    // What the console sends is ignored, as the simulator can't take it. Its socket closing stops
    // the screenshots, and `simctl` taking one...
    let closed = async move {
        while let Some(Ok(message)) = incoming.next().await {
            if matches!(message, Message::Close(_)) {
                break;
            }
        }
    };
    tokio::select! {
        () = frames(simctl, udid, booted, &mut sink) => {}
        () = closed => {}
    }
}

/// Take the simulator's screen and send it on, for as long as `sink` takes it and the simulator
/// is booted.
async fn frames(simctl: &Path, udid: &str, booted: impl Fn() -> bool, sink: &mut (impl Sink<Message> + Unpin)) {
    let Ok(file) = Screenshot::new() else {
        let _ =
            sink.send(text(&json!({ "error": "Couldn't create a temporary folder for simulator screenshots." }))).await;
        return;
    };
    let mut size = None;
    let mut last = None;
    let mut every = FRAME_EVERY;
    let mut failures = 0;
    loop {
        let started = Instant::now();
        if !booted() {
            let _ = sink.send(text(&json!({ "error": SHUT_DOWN }))).await;
            return;
        }
        let shot = tokio::select! {
            shot = screenshot_simulator(simctl, udid, &file.file) => shot,
            () = shut_down(&booted) => None,
        };
        match shot {
            Some((frame, (width, height))) => {
                failures = 0;
                // Its size first, and again if it changes...
                if size != Some((width, height)) {
                    size = Some((width, height));
                    let message = json!({
                        "width": width,
                        "height": height,
                        "device": { "width": width, "height": height },
                        "format": "jpeg",
                        "input": false,
                    });
                    if sink.send(text(&message)).await.is_err() {
                        return;
                    }
                }
                let mut hasher = DefaultHasher::new();
                frame.hash(&mut hasher);
                let hash = hasher.finish();
                if last == Some(hash) {
                    every = (every * 2).min(STILL_EVERY);
                } else {
                    last = Some(hash);
                    every = FRAME_EVERY;
                    if sink.send(Message::Binary(frame.into())).await.is_err() {
                        return;
                    }
                }
            }
            None => {
                // A simulator that's shutting down takes no screenshots: the list says so, or
                // `simctl`, which can say sooner...
                let gone = !booted()
                    || super::simulators::booted(simctl)
                        .await
                        .is_some_and(|booted| booted.iter().all(|simulator| simulator.udid != udid));
                failures += 1;
                if gone || failures == FAILURES {
                    let error = if gone {
                        SHUT_DOWN
                    } else {
                        "The simulator's screen couldn't be taken: is Xcode's simctl working?"
                    };
                    let _ = sink.send(text(&json!({ "error": error }))).await;
                    return;
                }
            }
        }
        tokio::time::sleep(every.saturating_sub(started.elapsed())).await;
    }
}

/// Once the list of simulators no longer has it.
async fn shut_down(booted: &impl Fn() -> bool) {
    while booted() {
        tokio::time::sleep(SHUT_DOWN_CHECK).await;
    }
}

fn text(message: &Value) -> Message {
    Message::Text(message.to_string().into())
}

/// Where a simulator's screenshots go while it's shown, as `simctl` writes a file, not to a pipe:
/// a folder of its own, removed when it's no longer shown. A screenshot given up on can still
/// arrive later, as the simulator writes it, not `simctl`, once it can: then there's nowhere to
/// write it.
struct Screenshot {
    dir: PathBuf,
    file: PathBuf,
}

impl Screenshot {
    fn new() -> std::io::Result<Self> {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random)
            .map_err(|error| std::io::Error::other(format!("couldn't generate a screenshot path: {error}")))?;
        let dir = std::env::temp_dir().join(format!("laranative-screen-{:016x}", u64::from_ne_bytes(random)));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;

            builder.mode(0o700);
        }
        builder.create(&dir)?;
        Ok(Self { file: dir.join("screen.jpg"), dir })
    }
}

impl Drop for Screenshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A screenshot of the simulator `udid`, through `file`, as JPEG, with its size.
async fn screenshot_simulator(simctl: &Path, udid: &str, file: &Path) -> Option<(Vec<u8>, (u32, u32))> {
    // Not the last one again, if this one isn't written...
    let _ = tokio::fs::remove_file(file).await;
    let taking = tokio::process::Command::new(simctl)
        .args(["io", udid, "screenshot", "--type=jpeg"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status();
    if !tokio::time::timeout(SCREENSHOT_TIMEOUT, taking).await.ok()?.ok()?.success() {
        return None;
    }
    let frame = tokio::fs::read(file).await.ok()?;
    let size = jpeg_size(&frame)?;
    Some((frame, size))
}

/// A JPEG's width and height, from its frame header.
fn jpeg_size(jpeg: &[u8]) -> Option<(u32, u32)> {
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    while let [0xFF, marker, ..] = *jpeg.get(at..)? {
        // Padding before a marker...
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let length = usize::from(u16::from_be_bytes([*jpeg.get(at + 2)?, *jpeg.get(at + 3)?]));
        // A start of frame, of any kind: not the tables and other markers that share its range...
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let header = jpeg.get(at + 5..at + 9)?;
            let height = u32::from(u16::from_be_bytes([header[0], header[1]]));
            let width = u32::from(u16::from_be_bytes([header[2], header[3]]));
            return (width > 0 && height > 0).then_some((width, height));
        }
        at += 2 + length;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dev::simulators::fake_jpeg as jpeg;

    #[test]
    fn the_screen_is_its_override_if_it_has_one() {
        assert_eq!(parse_size("Physical size: 1344x2992\n"), Some((1344, 2992)));
        assert_eq!(parse_size("Physical size: 1440x3120\nOverride size: 1080x2340\n"), Some((1080, 2340)));
        assert_eq!(parse_size("error: no devices"), None);
    }

    #[test]
    fn the_video_is_720_wide_in_sixteens() {
        assert_eq!(video_size(1344, 2992), (720, 1600));
        assert_eq!(video_size(480, 800), (480, 800));
        assert_eq!(video_size(1080, 2400).0 % 16, 0);
    }

    #[test]
    fn typing_goes_through_the_shell_as_it_was_typed() {
        assert_eq!(shell_text("it's a test"), r"'it'\''s%sa%stest'");
        assert_eq!(shell_text("$(reboot)"), "'$(reboot)'");
    }

    #[test]
    fn the_console_says_what_to_do_in_json() {
        assert!(matches!(serde_json::from_str::<Input>(r#"{"tap":[10,20]}"#), Ok(Input::Tap([10, 20]))));
        assert!(matches!(serde_json::from_str::<Input>(r#"{"key":4}"#), Ok(Input::Key(4))));
        assert!(serde_json::from_str::<Input>(r#"{"reboot":true}"#).is_err());
    }

    #[test]
    fn a_jpegs_size_is_in_its_frame_header() {
        assert_eq!(jpeg_size(&jpeg(1206, 2622, 0)), Some((1206, 2622)));
        assert_eq!(jpeg_size(&jpeg(2622, 1206, 0xFF)), Some((2622, 1206)));
        assert_eq!(jpeg_size(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(jpeg_size(&jpeg(1206, 2622, 0)[..30]), None);
        assert_eq!(jpeg_size(&[0xFF, 0xD8, 0xFF, 0xD9]), None);
    }

    #[cfg(unix)]
    mod simulator {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        use tokio::sync::mpsc;

        use super::*;
        use crate::dev::simulators::fake_simctl;

        const UDID: &str = "CEEA2F56-2D56-4C00-9804-CC452CC9844F";

        /// The screen `simctl` takes next, put in place at once, as a screenshot is.
        fn show(dir: &Path, frame: &[u8]) {
            std::fs::write(dir.join("next.jpg"), frame).unwrap();
            std::fs::rename(dir.join("next.jpg"), dir.join("frame.jpg")).unwrap();
        }

        /// Watch the simulator as the console would: what's sent comes out of the receiver, and
        /// dropping the sender is the console leaving.
        fn watch(
            simctl: PathBuf,
            booted: impl Fn() -> bool + Send + Sync + 'static,
        ) -> (mpsc::UnboundedReceiver<Message>, mpsc::UnboundedSender<Message>, tokio::task::JoinHandle<()>) {
            let (sent, received) = mpsc::unbounded_channel::<Message>();
            let sink = Box::pin(futures_util::sink::unfold(sent, |sent, message: Message| async move {
                sent.send(message).map(|()| sent).map_err(|_| ())
            }));
            let (console, from_console) = mpsc::unbounded_channel::<Message>();
            let incoming = Box::pin(futures_util::stream::unfold(from_console, |mut from| async move {
                from.recv().await.map(|message| (Ok::<_, ()>(message), from))
            }));
            let watching = tokio::spawn(async move { watch_simulator(&simctl, UDID, booted, sink, incoming).await });
            (received, console, watching)
        }

        async fn next(received: &mut mpsc::UnboundedReceiver<Message>) -> Message {
            tokio::time::timeout(Duration::from_secs(10), received.recv()).await.unwrap().unwrap()
        }

        async fn next_json(received: &mut mpsc::UnboundedReceiver<Message>) -> Value {
            match next(received).await {
                Message::Text(text) => serde_json::from_str(text.as_str()).unwrap(),
                other => panic!("{other:?}"),
            }
        }

        async fn next_frame(received: &mut mpsc::UnboundedReceiver<Message>) -> Vec<u8> {
            match next(received).await {
                Message::Binary(frame) => frame.to_vec(),
                other => panic!("{other:?}"),
            }
        }

        #[tokio::test]
        async fn its_screen_comes_while_the_console_watches_and_stops_when_it_leaves() {
            let dir = tempfile::tempdir().unwrap();
            let simctl = fake_simctl(dir.path());
            show(dir.path(), &jpeg(1206, 2622, 1));
            let (mut received, console, watching) = watch(simctl, || true);

            // Its size, as JPEG frames the console can't tap on, then the screen...
            assert_eq!(
                next_json(&mut received).await,
                json!({
                    "width": 1206,
                    "height": 2622,
                    "device": { "width": 1206, "height": 2622 },
                    "format": "jpeg",
                    "input": false,
                })
            );
            assert_eq!(next_frame(&mut received).await, jpeg(1206, 2622, 1));

            // ...not again while it's the same, but when it changes...
            show(dir.path(), &jpeg(1206, 2622, 2));
            assert_eq!(next_frame(&mut received).await, jpeg(1206, 2622, 2));
            // ...with its new size first, when it's turned...
            show(dir.path(), &jpeg(2622, 1206, 3));
            assert_eq!(next_json(&mut received).await["width"], 2622);
            assert_eq!(next_frame(&mut received).await, jpeg(2622, 1206, 3));

            // ...until the console leaves: then no more are taken, and the screenshots' folder goes.
            drop(console);
            tokio::time::timeout(Duration::from_secs(5), watching).await.unwrap().unwrap();
            let calls = || std::fs::read_to_string(dir.path().join("calls")).unwrap();
            let taken = calls();
            let file = taken.lines().rfind(|call| call.contains("screenshot")).unwrap().rsplit(' ').next().unwrap();
            let folder = Path::new(file).parent().unwrap();
            assert!(file.ends_with("screen.jpg") && !folder.exists(), "{file}");
            tokio::time::sleep(Duration::from_millis(1200)).await;
            assert_eq!(calls(), taken);
        }

        #[tokio::test]
        async fn a_simulator_shut_down_says_so_and_ends_it() {
            let dir = tempfile::tempdir().unwrap();
            let simctl = fake_simctl(dir.path());
            show(dir.path(), &jpeg(1206, 2622, 1));

            // When its screenshots fail, `simctl` says it's no longer booted...
            let (mut received, _console, watching) = watch(simctl.clone(), || true);
            next_json(&mut received).await;
            next_frame(&mut received).await;
            std::fs::write(dir.path().join("shut-down"), "").unwrap();
            assert_eq!(next_json(&mut received).await, json!({ "error": SHUT_DOWN }));
            tokio::time::timeout(Duration::from_secs(5), watching).await.unwrap().unwrap();
            assert!(received.recv().await.is_none());

            // ...as the list of simulators does, sooner, even while a screenshot hangs, as
            // `simctl`'s do while it shuts down...
            std::fs::remove_file(dir.path().join("shut-down")).unwrap();
            let booted = Arc::new(AtomicBool::new(true));
            let still = Arc::clone(&booted);
            let (mut received, _console, watching) = watch(simctl, move || still.load(Ordering::SeqCst));
            next_json(&mut received).await;
            next_frame(&mut received).await;
            let screenshots = || {
                let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default();
                calls.lines().filter(|call| call.contains("screenshot")).count()
            };
            let before = screenshots();
            std::fs::write(dir.path().join("hang"), "").unwrap();
            while screenshots() == before {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            booted.store(false, Ordering::SeqCst);
            let said = tokio::time::timeout(Duration::from_secs(2), received.recv()).await.unwrap().unwrap();
            assert_eq!(said, Message::Text(json!({ "error": SHUT_DOWN }).to_string().into()));
            tokio::time::timeout(Duration::from_secs(5), watching).await.unwrap().unwrap();
            std::fs::remove_file(dir.path().join("hang")).unwrap();

            // ...and one that was never booted says so at once.
            let (mut received, _console, _) = watch(dir.path().join("simctl"), || false);
            assert_eq!(next_json(&mut received).await, json!({ "error": SHUT_DOWN }));
        }
    }
}
