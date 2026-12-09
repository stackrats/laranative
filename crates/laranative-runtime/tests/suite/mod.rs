//! LaraNative's runtime suite: one set of behaviours, run against every framework through the
//! shell, as a phone app runs it. A framework passes when its app serves the routes in
//! `conformance/runtime.md` and [`run`] passes against it.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::StreamExt as _;
use http::{Request, Response, StatusCode, header};
use laranative_runtime::{NativeApp, Options};
use serde_json::{Value, json};

/// The origin the suite's app loads from, as a phone app's does.
pub const ORIGIN: &str = "http://laravel.localhost";

/// How the suite's app starts: in `data_dir`, named as the suite checks.
pub fn options(data_dir: &Path) -> Options {
    Options::new(data_dir, ORIGIN).env("APP_NAME", "LaraNative Suite")
}

/// Run the suite against `native`, an app started with [`options`] in `data_dir`.
pub async fn run(native: &NativeApp, data_dir: &Path) {
    pages(native).await;
    requests_cross_whole(native).await;
    large_responses(native).await;
    redirects(native).await;
    settings(native).await;
    sessions(native).await;
    native_calls_without_a_phone(native).await;
    let phone = Phone::default();
    native.connect(phone.clone());
    native_calls(native, &phone).await;
    events(native).await;
    streams(native).await;
    cancelled_streams(native).await;
    the_queue_in_the_background(native, data_dir).await;
}

async fn pages(native: &NativeApp) {
    let hello = native.handle(get("/_suite/hello")).await;
    assert_eq!(hello.status(), StatusCode::OK, "{}", text(&hello));
    assert_eq!(text(&hello), "hello");

    let nowhere = native.handle(get("/_suite/nowhere")).await;
    assert_eq!(nowhere.status(), StatusCode::NOT_FOUND);
}

async fn requests_cross_whole(native: &NativeApp) {
    let body = "Hello from the suite, ".repeat(10_000);
    let request = Request::post("/_suite/echo?draft=1&tag=a%20b")
        .header("x-suite", "yes")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Bytes::from(body.clone()))
        .unwrap();
    let echoed = json_of(&native.handle(request).await);
    assert_eq!(
        echoed,
        json!({
            "method": "POST",
            "path": "/_suite/echo",
            "query": "draft=1&tag=a%20b",
            "header": "yes",
            "length": body.len(),
            "start": "Hello from the s",
        })
    );
}

async fn large_responses(native: &NativeApp) {
    let large = native.handle(get("/_suite/large?bytes=2000000")).await;
    assert_eq!(large.status(), StatusCode::OK);
    assert_eq!(large.body().len(), 2_000_000);
    assert!(large.body().iter().all(|byte| *byte == b'x'));
}

async fn redirects(native: &NativeApp) {
    // A page load, which Android can't redirect from an intercepted request: the webview gets a
    // page that goes there itself...
    let page = Request::get("/_suite/redirect").header(header::ACCEPT, "text/html").body(Bytes::new()).unwrap();
    let page = native.handle(page).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert!(text(&page).contains(r#"location.replace("/_suite/hello")"#), "{}", text(&page));
}

async fn settings(native: &NativeApp) {
    assert_eq!(text(&native.handle(get("/_suite/env")).await), "LaraNative Suite");
}

async fn sessions(native: &NativeApp) {
    // The session's cookie stays with the app, as a browser's would...
    let kept = native.handle(get("/_suite/session/put?value=remembered")).await;
    assert_eq!(text(&kept), "kept");
    assert_eq!(text(&native.handle(get("/_suite/session/get")).await), "remembered");
}

async fn native_calls_without_a_phone(native: &NativeApp) {
    assert_eq!(json_of(&native.handle(get("/_suite/call/Suite.Echo")).await), json!({ "error": "unavailable" }));
}

async fn native_calls(native: &NativeApp, phone: &Phone) {
    let echoed = json_of(&native.handle(get("/_suite/call/Suite.Echo")).await);
    assert_eq!(echoed, json!({ "result": { "from": "the suite" } }));
    assert_eq!(phone.calls(), [("Suite.Echo".to_owned(), json!({ "from": "the suite" }))]);

    let failed = json_of(&native.handle(get("/_suite/call/Suite.Fail")).await);
    assert_eq!(failed, json!({ "error": "native", "code": "BROKEN", "message": "it broke" }));

    let missing = json_of(&native.handle(get("/_suite/call/Suite.Missing")).await);
    assert_eq!(missing, json!({ "error": "unavailable" }));
}

async fn events(native: &NativeApp) {
    assert_eq!(json_of(&native.handle(get("/_suite/events")).await), Value::Null);
    native.dispatch_native_event(r"LaraNative\Suite\Ping".to_owned(), json!({ "n": 1 })).await.unwrap();
    assert_eq!(json_of(&native.handle(get("/_suite/events")).await), json!({ "n": 1 }));

    let failed = native.dispatch_native_event(r"LaraNative\Suite\Fail".to_owned(), json!({})).await;
    let error = failed.expect_err("a listener's failure is the dispatch's");
    assert!(error.to_string().contains("the listener failed"), "{error}");
}

async fn streams(native: &NativeApp) {
    let started = Instant::now();
    let request =
        Request::get("/_suite/stream").header(header::ACCEPT, "text/event-stream").body(Bytes::new()).unwrap();
    let streamed = native.stream(request).await;
    assert_eq!(streamed.status(), StatusCode::OK);
    let content_type = streamed.headers()[header::CONTENT_TYPE].to_str().unwrap();
    assert!(content_type.starts_with("text/event-stream"), "{content_type}");

    // The first event comes as soon as it's made, not once the last one is...
    let mut body = streamed.into_body();
    let mut received = String::new();
    while !received.contains("data: 1") {
        let part = body.next().await.unwrap_or_else(|| panic!("the stream ended before its first event: {received}"));
        received.push_str(&String::from_utf8_lossy(&part));
    }
    let first = started.elapsed();
    while let Some(part) = body.next().await {
        received.push_str(&String::from_utf8_lossy(&part));
    }
    let all = started.elapsed();
    assert!(received.contains("data: 2") && received.contains("data: 3"), "{received}");
    assert!(all - first >= Duration::from_millis(80), "the events came at once: {first:?}, then {all:?}");
}

async fn cancelled_streams(native: &NativeApp) {
    async fn ended(native: &NativeApp) -> u32 {
        text(&native.handle(get("/_suite/stream/ended")).await).parse().unwrap()
    }
    let before = ended(native).await;

    let request =
        Request::get("/_suite/stream/endless").header(header::ACCEPT, "text/event-stream").body(Bytes::new()).unwrap();
    let mut body = native.stream(request).await.into_body();
    body.next().await.expect("an event");
    body.next().await.expect("another event");
    // The webview stops reading: the app's stream ends too, rather than running on...
    drop(body);

    let deadline = Instant::now() + Duration::from_secs(5);
    while ended(native).await == before {
        assert!(Instant::now() < deadline, "the endless stream ran on after its reader went");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn the_queue_in_the_background(native: &NativeApp, data_dir: &Path) {
    let mark = data_dir.join("suite-mark");
    let queued = native.handle(get(&format!("/_suite/queue?path={}", mark.display()))).await;
    assert_eq!(text(&queued), "queued");

    // The phone may end the app's time as soon as it's over, so the job has run by then.
    native.run_in_background().await.unwrap();
    assert_eq!(std::fs::read_to_string(&mark).ok().as_deref(), Some("ran"), "the job hadn't run");
}

/// The phone, for native calls: `Suite.Echo` answers with its parameters, `Suite.Fail` fails, and
/// anything else isn't on this phone.
#[derive(Clone, Default)]
pub struct Phone(Arc<Mutex<Vec<(String, Value)>>>);

impl Phone {
    fn calls(&self) -> Vec<(String, Value)> {
        self.0.lock().unwrap().clone()
    }
}

impl laranative::Bridge for Phone {
    fn call(&self, function: &str, parameters: Value) -> laranative::Call {
        self.0.lock().unwrap().push((function.to_owned(), parameters.clone()));
        let function = function.to_owned();
        Box::pin(async move {
            match function.as_str() {
                "Suite.Echo" => Ok(parameters),
                "Suite.Fail" => {
                    Err(laranative::Error::Native { function, code: "BROKEN".into(), message: "it broke".into() })
                }
                _ => Err(laranative::Error::Unavailable),
            }
        })
    }
}

fn get(path: &str) -> Request<Bytes> {
    Request::get(path).body(Bytes::new()).unwrap()
}

fn text(response: &Response<Bytes>) -> String {
    String::from_utf8_lossy(response.body()).into_owned()
}

fn json_of(response: &Response<Bytes>) -> Value {
    serde_json::from_slice(response.body()).unwrap_or_else(|error| panic!("{error}: {}", text(response)))
}
