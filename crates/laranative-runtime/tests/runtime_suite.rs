//! The runtime suite (`tests/suite`), against Laravel Rust: the notes example, with the suite's
//! routes (`conformance/runtime.md`).
//!
//! The suite connects a phone, and Laravel Rust's bridge is the process's, so it has this test
//! binary to itself.

mod suite;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::StreamExt as _;

use include_dir::{Dir, include_dir};
use laranative::NativeEvent;
use laranative_runtime::{Bundle, NativeApp};
use laravel::event::Event;
use laravel::http::middleware::PreventRequestForgery;
use laravel::http::sse::EventStream;
use laravel::http::{Json, Redirect};
use laravel::prelude::*;
use serde_json::{Value, json};

static PUBLIC: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../examples/notes/public");
static VIEWS: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../examples/notes/resources/views");

#[tokio::test(flavor = "multi_thread")]
async fn laravel_rust_passes_the_runtime_suite() {
    let data = tempfile::tempdir().unwrap();
    let configure = app::configure()
        .with_routing(|routing, _| {
            routing.web(routes);
        })
        .with_events(|events, _| {
            events.listen(suite_events);
        });
    let options = suite::options(data.path()).bundle(Bundle::new(&PUBLIC, &VIEWS));
    let native = NativeApp::start(configure, options).await.unwrap();

    suite::run(&native, data.path()).await;
}

fn routes(route: &mut Router) {
    route.get("/_suite/hello", async || "hello");
    route.post("/_suite/echo", echo).without_middleware::<PreventRequestForgery>();
    route.get("/_suite/large", async |request: Request| "x".repeat(query(&request, "bytes").parse().unwrap_or(0)));
    route.get("/_suite/redirect", async || Redirect::to("/_suite/hello"));
    route.get("/_suite/env", async || laravel::config().app.name.clone());

    route.get("/_suite/session/put", async |request: Request| -> laravel::Result<&'static str> {
        request.session()?.put("suite", query(&request, "value"));
        Ok("kept")
    });
    route.get("/_suite/session/get", async |request: Request| -> laravel::Result<String> {
        Ok(request.session()?.get::<String>("suite").unwrap_or_default())
    });

    route.get("/_suite/call/{function}", call);
    route.get("/_suite/events", async || Json(PINGED.lock().unwrap().clone()));

    route.get("/_suite/stream", stream);
    route.get("/_suite/stream/endless", endless);
    route.get("/_suite/stream/ended", async || ENDED.load(Ordering::SeqCst).to_string());

    route.get("/_suite/queue", async |request: Request| -> laravel::Result<&'static str> {
        Mark { path: query(&request, "path") }.dispatch().await?;
        Ok("queued")
    });
}

/// A value in the request's query (the suite's need no decoding).
fn query(request: &Request, name: &str) -> String {
    let query = request.uri().query().unwrap_or_default();
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
        .unwrap_or_default()
}

async fn echo(request: Request) -> Json<Value> {
    let body = request.content().cloned().unwrap_or_default();
    let text = String::from_utf8_lossy(&body);
    Json(json!({
        "method": request.method().as_str(),
        "path": request.path(),
        "query": request.uri().query().unwrap_or_default(),
        "header": request.header("x-suite").unwrap_or_default(),
        "length": body.len(),
        "start": text.chars().take(16).collect::<String>(),
    }))
}

async fn call(request: Request) -> Json<Value> {
    let function = request.route("function").unwrap_or_default().to_owned();
    Json(match laranative::call(&function, json!({ "from": "the suite" })).await {
        Ok(result) => json!({ "result": result }),
        Err(laranative::Error::Unavailable) => json!({ "error": "unavailable" }),
        Err(laranative::Error::Native { code, message, .. }) => {
            json!({ "error": "native", "code": code, "message": message })
        }
        Err(error) => json!({ "error": error.to_string() }),
    })
}

/// The last ping's payload, and how many endless streams have ended.
static PINGED: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);
static ENDED: AtomicU64 = AtomicU64::new(0);

async fn suite_events(event: Event<NativeEvent>) -> laravel::Result<()> {
    if event.is(r"LaraNative\Suite\Ping") {
        *PINGED.lock().unwrap() = event.payload.clone();
    } else if event.is(r"LaraNative\Suite\Fail") {
        return Err(laravel::Error::msg("the listener failed"));
    }
    Ok(())
}

async fn stream() -> EventStream {
    let events = futures_util::stream::iter(1..=3).then(|n| async move {
        if n > 1 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Json(json!(n))
    });
    EventStream::new(events)
}

/// Counts an endless stream's end, when its reader goes and the stream is dropped.
struct Ends;

impl Drop for Ends {
    fn drop(&mut self) {
        ENDED.fetch_add(1, Ordering::SeqCst);
    }
}

async fn endless() -> EventStream {
    let ends = Ends;
    let events = futures_util::stream::iter(1..).then(move |n| {
        let _ends = &ends;
        async move {
            if n > 1 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Json(json!(n))
        }
    });
    EventStream::new(events)
}

/// Writes "ran" to the file at `path`: the suite queues it, to see the queue run in the app's
/// time in the background.
#[derive(laravel::queue::Queueable)]
pub struct Mark {
    pub path: String,
}

#[laravel::queue::job]
impl Mark {
    async fn handle(self) {
        std::fs::write(&self.path, "ran").unwrap();
    }
}
