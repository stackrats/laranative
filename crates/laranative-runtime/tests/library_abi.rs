//! LaraNative's application interface (`abi/laranative.h`, `docs/abi.md`), through the shell:
//! `abi/example/minimal.c`, an application in C with no framework, built here with the system's C
//! compiler, as a library in any language would be. Skipped without one (and on Windows).
//!
//! Each test builds its own copy, which loads apart from the others.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::StreamExt as _;
use http::{Request, StatusCode};
use laranative_runtime::library::{ABI_VERSION, LibraryApp};
use laranative_runtime::{NativeApp, Options};
use serde_json::{Value, json};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// `minimal.c`, built into `directory` with `defines`, or `None` with no C compiler here.
fn build(directory: &Path, defines: &[&str]) -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    let library = directory.join(if cfg!(target_os = "macos") { "libminimal.dylib" } else { "libminimal.so" });
    let mut cc = Command::new(std::env::var("CC").unwrap_or_else(|_| "cc".to_owned()));
    cc.args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-shared", "-fPIC", "-pthread"])
        .arg("-I")
        .arg(Path::new(ROOT).join("abi"))
        .args(defines.iter().map(|define| format!("-D{define}")))
        .arg("-o")
        .arg(&library)
        .arg(Path::new(ROOT).join("abi/example/minimal.c"));
    match cc.output() {
        Ok(output) if output.status.success() => Some(library),
        Ok(output) => panic!("minimal.c didn't build:\n{}", String::from_utf8_lossy(&output.stderr)),
        Err(_) => {
            eprintln!("skipped: no C compiler (cc, or set CC)");
            None
        }
    }
}

async fn start(defines: &[&str]) -> Option<(NativeApp, tempfile::TempDir)> {
    let directory = tempfile::tempdir().unwrap();
    let library = build(directory.path(), defines)?;
    let options = Options::new(directory.path(), "http://laravel.localhost").env("APP_NAME", "Minimal");
    let native = NativeApp::start(LibraryApp::new(library), options).await.unwrap();
    Some((native, directory))
}

async fn start_error(defines: &[&str], env: &[(&str, &str)]) -> Option<String> {
    let directory = tempfile::tempdir().unwrap();
    let library = build(directory.path(), defines)?;
    let mut options = Options::new(directory.path(), "http://laravel.localhost");
    for (name, value) in env {
        options = options.env(*name, *value);
    }
    match NativeApp::start(LibraryApp::new(library), options).await {
        Ok(_) => panic!("the library started"),
        Err(error) => Some(error.to_string()),
    }
}

fn get(path: &str) -> Request<Bytes> {
    Request::get(path).body(Bytes::new()).unwrap()
}

async fn text(native: &NativeApp, path: &str) -> String {
    String::from_utf8_lossy(native.handle(get(path)).await.body()).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_library_starts_with_the_shells_setup() {
    let Some((native, directory)) = start(&[]).await else { return };
    let setup: Value = serde_json::from_str(&text(&native, "/setup").await).unwrap();
    assert_eq!(setup["origin"], "http://laravel.localhost");
    assert_eq!(setup["mode"], "phone");
    assert_eq!(setup["base_path"], json!(directory.path().join("laravel")));
    assert!(setup["env"].as_array().unwrap().contains(&json!(["APP_NAME", "Minimal"])), "{setup}");
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_and_responses_cross_whole() {
    let Some((native, _directory)) = start(&[]).await else { return };
    let request = Request::post("/echo?draft=1").header("x-minimal", "yes").body(Bytes::from_static(b"a\0b")).unwrap();
    let echoed = native.handle(request).await;
    assert_eq!(echoed.status(), StatusCode::OK);
    let echoed = echoed.body();
    assert!(echoed.starts_with(b"POST /echo?draft=1 HTTP/1.1\r\n"), "{echoed:?}");
    assert!(String::from_utf8_lossy(echoed).contains("x-minimal: yes\r\n"), "{echoed:?}");
    assert!(echoed.ends_with(b"content-length: 3\r\n\r\na\0b"), "{echoed:?}");

    assert_eq!(native.handle(get("/nowhere")).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn streams_come_in_parts_and_stop_when_the_reader_goes() {
    let Some((native, _directory)) = start(&[]).await else { return };
    let request = Request::get("/stream").header("accept", "text/event-stream").body(Bytes::new()).unwrap();
    let streamed = native.stream(request).await;
    assert_eq!(streamed.headers()["content-type"], "text/event-stream");
    let parts: Vec<Bytes> = streamed.into_body().collect().await;
    assert_eq!(parts, [Bytes::from_static(b"one"), Bytes::from_static(b"two")]);

    let request = Request::get("/stream/endless").header("accept", "text/event-stream").body(Bytes::new()).unwrap();
    let mut body = native.stream(request).await.into_body();
    assert_eq!(body.next().await.unwrap(), "tick");
    drop(body);
    let deadline = Instant::now() + Duration::from_secs(5);
    while text(&native, "/cancelled").await != "1" {
        assert!(Instant::now() < deadline, "the stream wasn't cancelled");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The phone: `Device.Vibrate` answers, `Dialog.Fail` fails, anything else isn't on this phone.
struct Phone(Arc<Mutex<Vec<String>>>);

impl laranative::Bridge for Phone {
    fn call(&self, function: &str, parameters: Value) -> laranative::Call {
        self.0.lock().unwrap().push(format!("{function} {parameters}"));
        let function = function.to_owned();
        Box::pin(async move {
            match function.as_str() {
                "Device.Vibrate" => Ok(json!({ "vibrated": true })),
                "Dialog.Fail" => Err(laranative::Error::Native { function, code: "NOPE".into(), message: "no".into() }),
                _ => Err(laranative::Error::Unavailable),
            }
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn native_calls_go_to_the_phone_and_are_answered() {
    let Some((native, _directory)) = start(&[]).await else { return };
    assert_eq!(native.handle(get("/call/Device.Vibrate")).await.status(), StatusCode::SERVICE_UNAVAILABLE);

    let calls = Arc::new(Mutex::new(Vec::new()));
    native.connect(Phone(Arc::clone(&calls)));
    for (function, outcome, result) in [
        ("Device.Vibrate", "0", json!({ "vibrated": true })),
        ("Dialog.Fail", "1", json!({ "function": "Dialog.Fail", "code": "NOPE", "message": "no" })),
        ("Camera.Missing", "2", Value::Null),
    ] {
        assert_eq!(native.handle(get(&format!("/call/{function}"))).await.status(), StatusCode::ACCEPTED);
        // The library's answer, as "<id> <outcome> <result>", once it comes...
        let answered = |answer: &str| {
            let mut parts = answer.splitn(3, ' ');
            parts.next() == Some("7")
                && parts.next() == Some(outcome)
                && parts.next().and_then(|json| serde_json::from_str::<Value>(json).ok()).as_ref() == Some(&result)
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !answered(&text(&native, "/answer").await) {
            assert!(Instant::now() < deadline, "no answer to {function}: {}", text(&native, "/answer").await);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    assert_eq!(calls.lock().unwrap()[0], r#"Device.Vibrate {"from":"C"}"#);
}

#[tokio::test(flavor = "multi_thread")]
async fn events_reach_the_library_and_its_failures_come_back() {
    let Some((native, _directory)) = start(&[]).await else { return };
    native.dispatch_native_event("Minimal.Ping".to_owned(), json!({ "n": 1 })).await.unwrap();
    assert_eq!(text(&native, "/event").await, r#"Minimal.Ping {"n":1}"#);

    let failed = native.dispatch_native_event("Minimal.Fail".to_owned(), json!(null)).await;
    assert!(failed.unwrap_err().to_string().contains("the listener failed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn time_in_the_background_works_the_queue() {
    let Some((native, _directory)) = start(&[]).await else { return };
    native.run_in_background().await.unwrap();
    assert_eq!(text(&native, "/queue").await, "1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_library_that_cant_start_says_why() {
    let Some(error) = start_error(&[], &[("MINIMAL_FAIL", "1")]).await else { return };
    assert!(error.contains("asked to fail"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_library_of_another_version_is_refused_with_what_to_update() {
    let newer = format!("MINIMAL_ABI_VERSION={}", ABI_VERSION + 1);
    let Some(error) = start_error(&[&newer], &[]).await else { return };
    assert!(error.contains(&format!("version {}", ABI_VERSION + 1)), "{error}");
    assert!(error.contains("update laranative-runtime"), "{error}");

    let Some(error) = start_error(&["MINIMAL_ABI_VERSION=0"], &[]).await else { return };
    assert!(error.contains("version 0") && error.contains("rebuild it"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_library_missing_a_function_is_refused_by_name() {
    let Some(error) = start_error(&["MINIMAL_WITHOUT_EVENT"], &[]).await else { return };
    assert!(error.contains("`laranative_event`"), "{error}");
}

#[test]
fn laravel_gos_header_is_the_interfaces() {
    let header = std::fs::read_to_string(Path::new(ROOT).join("abi/laranative.h")).unwrap();
    let go = std::fs::read_to_string(Path::new(ROOT).join("go/phone/laranative.h")).unwrap();
    assert!(header == go, "go/phone/laranative.h isn't abi/laranative.h: copy it over");
    assert!(header.contains(&format!("#define LARANATIVE_ABI_VERSION {ABI_VERSION}")));
}
