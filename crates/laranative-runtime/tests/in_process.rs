//! The example application, running in this process the way it runs inside a phone app.

use bytes::Bytes;
use http::{Request, StatusCode, header};
use include_dir::{Dir, include_dir};
use laranative_runtime::{Bundle, NativeApp, Options};

static PUBLIC: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../examples/notes/public");
static VIEWS: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../examples/notes/resources/views");
static LANG: Dir = include_dir!("$CARGO_MANIFEST_DIR/tests/lang");

const ORIGIN: &str = "http://laravel.localhost";

async fn start(data_dir: &std::path::Path) -> NativeApp {
    NativeApp::start(app::configure(), Options::new(data_dir, ORIGIN).bundle(Bundle::new(&PUBLIC, &VIEWS)))
        .await
        .unwrap()
}

fn get(uri: &str) -> Request<Bytes> {
    Request::get(uri).body(Bytes::new()).unwrap()
}

/// The asset version in a page's Inertia data, which the Inertia client sends with each visit.
fn inertia_version(html: &str) -> String {
    let html = html.replace("&quot;", "\"");
    let start = html.find(r#""version":""#).unwrap_or_else(|| panic!("no Inertia version in {html}")) + 11;
    html[start..].split('"').next().unwrap().to_owned()
}

fn body(response: &http::Response<Bytes>) -> String {
    String::from_utf8_lossy(response.body()).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn serves_pages_and_assets_without_a_port() {
    let data = tempfile::tempdir().unwrap();
    let native = start(data.path()).await;

    let health = native.handle(get(&format!("{ORIGIN}/up"))).await;
    assert_eq!(health.status(), StatusCode::OK);

    let page = native.handle(get(&format!("{ORIGIN}/"))).await;
    assert_eq!(page.status(), StatusCode::OK, "{}", body(&page));
    let html = body(&page);
    assert!(
        html.contains("&quot;component&quot;:&quot;Notes&quot;") || html.contains(r#""component":"Notes""#),
        "{html}"
    );

    let script = html
        .split('"')
        .find(|part| part.contains("/build/assets/app-") && part.ends_with(".js"))
        .unwrap_or_else(|| panic!("no app script in {html}"));
    let path = script.find("/build/").map_or(script, |start| &script[start..]);
    let asset = native.handle(get(path)).await;
    assert_eq!(asset.status(), StatusCode::OK, "{path}");
    assert!(!asset.body().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn saves_a_note_through_an_inertia_form() {
    let data = tempfile::tempdir().unwrap();
    let native = start(data.path()).await;

    // The first visit starts the session, which the bridge keeps as the browser would...
    let first = native.handle(get("/")).await;
    assert_eq!(first.status(), StatusCode::OK);
    let version = inertia_version(&body(&first));

    let store = Request::post("/notes")
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-inertia", "true")
        .header("x-inertia-version", &version)
        .header("x-requested-with", "XMLHttpRequest")
        .body(Bytes::from_static(br#"{"body":"Hello from inside the app"}"#))
        .unwrap();
    // The bridge follows the redirect, as the browser's XHR would, so Inertia gets the next page...
    let stored = native.handle(store).await;
    assert_eq!(stored.status(), StatusCode::OK, "{}", body(&stored));
    assert_eq!(stored.headers()["x-inertia"], "true");
    assert!(body(&stored).contains("Hello from inside the app"), "{}", body(&stored));

    // WebKit's XMLHttpRequest to a custom scheme carries neither Origin nor Referer...
    let from_xhr = Request::post("/notes")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-inertia", "true")
        .header("x-inertia-version", &version)
        .body(Bytes::from_static(br#"{"body":"Sent without an origin"}"#))
        .unwrap();
    let stored = native.handle(from_xhr).await;
    assert!(body(&stored).contains("Sent without an origin"), "{} {}", stored.status(), body(&stored));

    // A request from another site doesn't pass the CSRF check...
    let forged = Request::post("/notes")
        .header(header::ORIGIN, "https://evil.example")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from_static(br#"{"body":"forged"}"#))
        .unwrap();
    let rejected = native.handle(forged).await;
    assert_eq!(rejected.status(), StatusCode::FORBIDDEN, "{}", body(&rejected));
    assert_eq!(rejected.headers()["x-csrf-error"], "token-mismatch", "{}", body(&rejected));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_speaks_the_language_it_carries() {
    // An empty note, refused by Laravel's own validation...
    async fn refusal(data_dir: &std::path::Path, bundle: Bundle) -> String {
        // (APP_LOCALE is one of the settings `laranative_build` builds in.)
        let options = Options::new(data_dir, ORIGIN).env("APP_LOCALE", "es").bundle(bundle);
        let native = NativeApp::start(app::configure(), options).await.unwrap();
        let empty = Request::post("/notes")
            .header(header::ORIGIN, ORIGIN)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json")
            .body(Bytes::from_static(br#"{"body":""}"#))
            .unwrap();
        let refused = native.handle(empty).await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY, "{}", body(&refused));
        body(&refused)
    }

    let data = tempfile::tempdir().unwrap();
    let said = refusal(data.path(), Bundle::new(&PUBLIC, &VIEWS).translations(&LANG)).await;
    assert!(said.contains("El campo body es obligatorio."), "{said}");
    // ...and a build without the language leaves the last one's behind.
    let said = refusal(data.path(), Bundle::new(&PUBLIC, &VIEWS)).await;
    assert!(said.contains("The body field is required."), "{said}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_redirects_sends_the_webview_on() {
    let data = tempfile::tempdir().unwrap();
    let native = start(data.path()).await;
    native.handle(get("/")).await;

    // A page load, which Android can't redirect from an intercepted request: the webview gets a
    // page that goes there itself, so its address is the page it shows...
    let clear = Request::post("/notes/clear")
        .header(header::ORIGIN, ORIGIN)
        .header(header::ACCEPT, "text/html,application/xhtml+xml,*/*;q=0.8")
        .body(Bytes::new())
        .unwrap();
    let page = native.handle(clear).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert!(body(&page).contains(r#"location.replace("/")"#), "{}", body(&page));
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_data_and_key_across_launches() {
    let data = tempfile::tempdir().unwrap();

    {
        let native = start(data.path()).await;
        native.handle(get("/")).await;
        let store = Request::post("/notes")
            .header(header::ORIGIN, ORIGIN)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Bytes::from_static(br#"{"body":"Still here after a restart"}"#))
            .unwrap();
        native.handle(store).await;
    }

    let key = std::fs::read_to_string(data.path().join("laravel/storage/app.key")).unwrap();
    let native = start(data.path()).await;
    assert_eq!(std::fs::read_to_string(data.path().join("laravel/storage/app.key")).unwrap(), key);

    let page = native.handle(get("/")).await;
    assert!(body(&page).contains("Still here after a restart"));

    // ...and the session, which a login lives in, as a browser that's reopened would...
    let cookies = std::fs::read_to_string(data.path().join("laravel/storage/framework/cookies")).unwrap();
    assert!(cookies.contains("laravel_session=") && cookies.contains("Expires="), "{cookies}");
}

async fn save_note(native: &NativeApp, text: &str) {
    let store = Request::post("/notes")
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(serde_json::json!({ "body": text }).to_string()))
        .unwrap();
    native.handle(store).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_native_event_reaches_the_applications_listeners() {
    let data = tempfile::tempdir().unwrap();
    let native = start(data.path()).await;
    native.handle(get("/")).await;
    save_note(&native, "Keep me for now").await;

    // Tapping "Cancel" (index 0) on the clear alert leaves the notes alone...
    let cancel = serde_json::json!({ "index": 0, "label": "Cancel", "id": "clear-notes" });
    native.dispatch_native_event(laranative::dialog::BUTTON_PRESSED.to_owned(), cancel).await.unwrap();
    assert!(body(&native.handle(get("/")).await).contains("Keep me for now"));

    let confirm = serde_json::json!({ "index": 1, "label": "Delete all", "id": "clear-notes" });
    native.dispatch_native_event(laranative::dialog::BUTTON_PRESSED.to_owned(), confirm).await.unwrap();
    assert!(!body(&native.handle(get("/")).await).contains("Keep me for now"));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_native_bridge_clearing_needs_no_alert() {
    let data = tempfile::tempdir().unwrap();
    let native = start(data.path()).await;
    native.handle(get("/")).await;
    save_note(&native, "Gone without asking").await;

    assert!(!laranative::is_available());
    let clear = Request::post("/notes/clear").header(header::ORIGIN, ORIGIN).body(Bytes::new()).unwrap();
    assert!(native.handle(clear).await.status().is_redirection());
    assert!(!body(&native.handle(get("/")).await).contains("Gone without asking"));
}

/// A job that leaves a file behind, to show it ran.
#[derive(laravel::queue::Queueable)]
pub struct LeaveAMark {
    pub path: String,
}

#[laravel::queue::job]
impl LeaveAMark {
    async fn handle(self) {
        std::fs::write(&self.path, "ran").unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn queued_jobs_run_in_the_background() {
    let data = tempfile::tempdir().unwrap();
    let native = start(data.path()).await;
    let mark = data.path().join("mark");

    let path = mark.display().to_string();
    native
        .application()
        .expect("a Laravel Rust app")
        .scope(async || LeaveAMark { path }.dispatch().await.map(|_| ()))
        .await
        .unwrap();

    for _ in 0..100 {
        if mark.exists() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the job never ran");
}

#[tokio::test(flavor = "multi_thread")]
async fn time_in_the_background_runs_the_waiting_jobs_before_it_ends() {
    let data = tempfile::tempdir().unwrap();
    let native = start(data.path()).await;
    let mark = data.path().join("mark");

    let path = mark.display().to_string();
    native
        .application()
        .expect("a Laravel Rust app")
        .scope(async || LeaveAMark { path }.dispatch().await.map(|_| ()))
        .await
        .unwrap();

    // The phone may end the app's time as soon as it's over, so the job has run by then...
    native.run_in_background().await.unwrap();
    assert!(mark.exists(), "the job hadn't run when the background time ended");
}

#[tokio::test(flavor = "multi_thread")]
async fn scheduled_tasks_run_while_the_app_runs() {
    let data = tempfile::tempdir().unwrap();
    let mark = data.path().join("scheduled");
    let path = mark.clone();
    let configure = app::configure().with_schedule(move |schedule, _| {
        let path = path.clone();
        schedule
            .call(move || {
                let path = path.clone();
                async move { std::fs::write(path, "ran").unwrap() }
            })
            .every_minute();
    });
    let _native = NativeApp::start(configure, Options::new(data.path(), ORIGIN).bundle(Bundle::new(&PUBLIC, &VIEWS)))
        .await
        .unwrap();

    // Due now, it runs as the app starts, as it would have at the minute's start on a server...
    for _ in 0..100 {
        if mark.exists() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the scheduled task never ran");
}

#[tokio::test(flavor = "multi_thread")]
async fn ticks_repeat_while_the_app_runs() {
    use laravel::time::ToSpan;

    let data = tempfile::tempdir().unwrap();
    let mark = data.path().join("ticked");
    let path = mark.clone();
    let configure = app::configure().with_ticks(move |ticks, _| {
        let path = path.clone();
        ticks
            .every(50.milliseconds(), move || {
                let path = path.clone();
                async move { std::fs::write(path, "ticked").unwrap() }
            })
            .name("leave-a-mark");
    });
    let _native = NativeApp::start(configure, Options::new(data.path(), ORIGIN).bundle(Bundle::new(&PUBLIC, &VIEWS)))
        .await
        .unwrap();

    for _ in 0..100 {
        if mark.exists() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the tick never ran");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_that_needs_a_code_answers_as_the_phone_reads_it() {
    // What `laranative::account::issue_token` returns for a user with two-factor authentication on.
    async fn sign_in() -> laravel::Result<&'static str> {
        Err(laravel::Error::new(401, laravel::auth::TwoFactorRequired))
    }

    let data = tempfile::tempdir().unwrap();
    let configure = app::configure().with_routing(|routing, _| {
        routing.web(|route| {
            route.get("/sign-in", sign_in);
        });
    });
    let native = NativeApp::start(configure, Options::new(data.path(), ORIGIN).bundle(Bundle::new(&PUBLIC, &VIEWS)))
        .await
        .unwrap();
    let request = Request::get("/sign-in").header(header::ACCEPT, "application/json").body(Bytes::new()).unwrap();
    let answered = native.handle(request).await;
    assert_eq!((answered.status(), body(&answered).as_str()), (StatusCode::OK, r#"{"two_factor":true}"#));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_streamed_response_arrives_as_it_comes() {
    use futures_util::StreamExt as _;
    use laravel::http::Json;
    use laravel::http::sse::EventStream;

    async fn count() -> EventStream {
        let events = futures_util::stream::iter(1..=3).then(|n| async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            Json(serde_json::json!({ "n": n }))
        });
        EventStream::new(events)
    }

    let data = tempfile::tempdir().unwrap();
    let configure = app::configure().with_routing(|routing, _| {
        routing.web(|route| {
            route.get("/count", count);
        });
    });
    let native = NativeApp::start(configure, Options::new(data.path(), ORIGIN).bundle(Bundle::new(&PUBLIC, &VIEWS)))
        .await
        .unwrap();

    let started = std::time::Instant::now();
    let request = Request::get("/count").header(header::ACCEPT, "text/event-stream").body(Bytes::new()).unwrap();
    let response = native.stream(request).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/event-stream"));

    // The first event comes as soon as it's made, not once the last one is...
    let mut body = response.into_body();
    let mut received = String::new();
    while !received.contains(r#"{"n":1}"#) {
        received.push_str(&String::from_utf8_lossy(&body.next().await.expect("the first event")));
    }
    assert!(started.elapsed() < std::time::Duration::from_millis(800), "it waited for the whole stream");
    while let Some(piece) = body.next().await {
        received.push_str(&String::from_utf8_lossy(&piece));
    }
    assert!(received.contains(r#"{"n":3}"#) && received.contains("</stream>"), "{received}");
}
