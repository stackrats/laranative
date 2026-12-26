//! Serve a [`NativeApp`] to a Tauri webview through a custom URI scheme.
//!
//! ```ignore
//! laranative_runtime::tauri::init(tauri::Builder::default(), "laravel")
//!     .setup(|app| {
//!         let options = Options::new(app.path().app_data_dir()?, laranative_runtime::tauri::origin("laravel"));
//!         let native = Arc::new(tauri::async_runtime::block_on(NativeApp::start(app::configure(), options))?);
//!         app.manage(Arc::clone(&native));
//!         laranative_runtime::tauri::window(app, "main", &native)?.build()?;
//!         Ok(())
//!     })
//! ```

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use base64::Engine;
use bytes::Bytes;
use tauri::ipc::{Invoke, InvokeBody};
use tauri::{Builder, Manager, Runtime, UriSchemeContext, UriSchemeResponder, WebviewUrl, WebviewWindowBuilder};

use crate::NativeApp;

#[cfg(any(target_os = "android", target_os = "ios"))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(target_os = "android", target_os = "ios"))]
use tauri_plugin_laranative::BOOTSTRAP_PATH;

#[cfg(any(target_os = "android", target_os = "ios"))]
struct NativeLauncher {
    path: String,
    started: AtomicBool,
}

const STASH_COMMAND: &str = "laranative_stash_body";
const STREAM_COMMAND: &str = "laranative_stream";
const STREAM_CANCEL_COMMAND: &str = "laranative_stream_cancel";
#[cfg(feature = "updates")]
const TRIAL_COMMAND: &str = "laranative_update_trial";
const REQUEST_ID_HEADER: &str = "x-laranative-request-id";

const MAX_STASHED_BODIES: usize = 64;
const MAX_STASHED_BODY_BYTES: usize = 32 * 1024 * 1024;

/// Request bodies the page sent ahead over IPC, until their requests arrive.
#[derive(Default)]
struct BodyStash(Mutex<StashedBodies>);

#[derive(Default)]
struct StashedBodies {
    order: VecDeque<String>,
    bodies: HashMap<String, Bytes>,
}

impl StashedBodies {
    fn insert(&mut self, id: String, body: Bytes) {
        if self.bodies.contains_key(&id) {
            self.order.retain(|existing| existing != &id);
        }
        while self.bodies.len() >= MAX_STASHED_BODIES {
            let Some(oldest) = self.order.pop_front() else { break };
            self.bodies.remove(&oldest);
        }
        self.order.push_back(id.clone());
        self.bodies.insert(id, body);
    }

    fn remove(&mut self, id: &str) -> Option<Bytes> {
        let body = self.bodies.remove(id)?;
        self.order.retain(|existing| existing != id);
        Some(body)
    }
}

/// Responses streaming to the page, by id, to stop when it stops reading.
#[derive(Default)]
struct Streams {
    next: std::sync::atomic::AtomicU64,
    running: Mutex<HashMap<u64, tauri::async_runtime::JoinHandle<()>>>,
}

/// Register the URI scheme, the native bridge plugin (with the plugins the app includes), and the
/// IPC command that carries request bodies on Android.
///
/// Once the application has started, manage it as an `Arc<NativeApp>` and call [`connect`].
pub fn init<R: Runtime>(builder: Builder<R>, scheme: &'static str) -> Builder<R> {
    let builder = builder.plugin(tauri_plugin_laranative::init());
    #[cfg(all(feature = "links", any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_deep_link::init()).manage(Links::default());
    builder
        .manage(BodyStash::default())
        .manage(Streams::default())
        .register_asynchronous_uri_scheme_protocol(scheme, protocol)
        .invoke_handler(invoke_handler)
}

/// Register the native bridge, with the plugins the app includes, for an app with no WebView: native
/// screens only. None of the bridge's features waits for a WebView.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn init_native<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    let builder = builder.plugin(tauri_plugin_laranative::init());
    #[cfg(feature = "links")]
    let builder = builder.plugin(tauri_plugin_deep_link::init()).manage(Links::default());
    builder.manage(WebDisabled)
}

/// The app has no WebView (`--native-only`).
#[cfg(any(target_os = "android", target_os = "ios"))]
struct WebDisabled;

/// Open a Laravel route directly in the native renderer when the shell is ready.
/// With the hybrid shell, a blank page initializes plugins that need a platform WebView.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn launch_native<R: Runtime>(
    app: &mut tauri::App<R>,
    label: &str,
    native: &Arc<NativeApp>,
    path: &str,
) -> tauri::Result<()> {
    if app.try_state::<WebDisabled>().is_some() {
        tracing::info!("launching the native UI without a WebView");
        // A link that opened the app opens it there instead...
        let path = first_path(app.handle()).unwrap_or_else(|| path.to_owned());
        open_native(Arc::clone(native), path);
        return Ok(());
    }

    app.manage(NativeLauncher { path: path.to_owned(), started: AtomicBool::new(false) });
    window_at(app, label, native, BOOTSTRAP_PATH)?
        .on_page_load(|window, payload| {
            if payload.event() != tauri::webview::PageLoadEvent::Finished || payload.url().path() != BOOTSTRAP_PATH {
                return;
            }
            let launcher = window.state::<NativeLauncher>();
            if !launcher.started.swap(true, Ordering::AcqRel) {
                // A link that opened the app opens it there instead...
                let path = first_path(window.app_handle()).unwrap_or_else(|| launcher.path.clone());
                open_native(Arc::clone(window.state::<Arc<NativeApp>>().inner()), path);
            }
        })
        .build()?;
    Ok(())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn open_native(native: Arc<NativeApp>, path: String) {
    tauri::async_runtime::spawn(async move {
        native
            .act_on_screen(serde_json::json!({
                "url": "/",
                "action": { "type": "visit", "url": path },
            }))
            .await;
    });
}

/// Links that open the app while its first screen is on its way.
///
/// On Android, the link that starts the app comes as an opened link, before the first screen is
/// up; on iOS it may come from `get_current` instead, or as well. Either way, the first screen
/// opens at it, once.
#[cfg(all(feature = "links", any(target_os = "android", target_os = "ios")))]
#[derive(Default)]
struct Links(Mutex<LinkState>);

#[cfg(all(feature = "links", any(target_os = "android", target_os = "ios")))]
#[derive(Default)]
struct LinkState {
    first_screen_open: bool,
    waiting: Option<String>,
    /// The last link opened, and when: the same link told twice is opened once.
    last: Option<(String, std::time::Instant)>,
}

/// The path the first screen opens at, when a link opened the app. Links after this open where
/// they lead straight away. (On the main thread: it mustn't ask the plugin anything.)
#[cfg_attr(not(feature = "links"), allow(clippy::unnecessary_wraps))]
fn first_path<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<String> {
    #[cfg(all(feature = "links", any(target_os = "android", target_os = "ios")))]
    {
        let links = app.try_state::<Links>()?;
        let mut state = links.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        state.first_screen_open = true;
        let path = state.waiting.take()?;
        state.last = Some((path.clone(), std::time::Instant::now()));
        tracing::info!(%path, "a link opened the app");
        Some(path)
    }
    #[cfg(not(all(feature = "links", any(target_os = "android", target_os = "ios"))))]
    {
        let _ = app;
        None
    }
}

/// A link that opened the app, which the bridge plugin sends in an Android build with no WebView:
/// its `url`.
#[cfg(all(feature = "links", target_os = "android"))]
const LINK_OPENED: &str = "LaraNative\\Links\\Opened";

/// Open links that arrive while the app runs, at their paths, and the one it started with.
#[cfg(all(feature = "links", any(target_os = "android", target_os = "ios")))]
fn follow_links<R: Runtime>(app: &tauri::AppHandle<R>, native: &Arc<NativeApp>) {
    use tauri_plugin_deep_link::DeepLinkExt;

    let (handle, opened) = (app.clone(), Arc::clone(native));
    app.deep_link().on_open_url(move |event| {
        if let Some(path) = event.urls().first().and_then(crate::links::path) {
            link_arrived(&handle, &opened, path);
        }
    });
    // The link the app started with, asked off the main thread, which the plugin answers on...
    let (handle, started) = (app.clone(), Arc::clone(native));
    tauri::async_runtime::spawn_blocking(move || {
        let current = handle.deep_link().get_current().ok().flatten();
        if let Some(path) = current.as_ref().and_then(|links| links.first()).and_then(crate::links::path) {
            link_arrived(&handle, &started, path);
        }
    });
}

#[cfg(all(feature = "links", any(target_os = "android", target_os = "ios")))]
fn link_arrived<R: Runtime>(handle: &tauri::AppHandle<R>, native: &Arc<NativeApp>, path: String) {
    if let Some(links) = handle.try_state::<Links>() {
        let mut state = links.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.last.as_ref().is_some_and(|(last, at)| *last == path && at.elapsed().as_secs() < 3) {
            return;
        }
        // The first screen isn't up yet: it opens here...
        if !state.first_screen_open {
            state.waiting = Some(path);
            return;
        }
        state.last = Some((path.clone(), std::time::Instant::now()));
    }
    tracing::info!(%path, "a link opened the app");
    // Native screens visit it; a page goes to it...
    let native_screens = handle.try_state::<NativeLauncher>().is_some();
    let native_screens = native_screens || handle.try_state::<WebDisabled>().is_some();
    if native_screens {
        open_native(Arc::clone(native), path);
        return;
    }
    let Ok(url) = format!("{}{path}", native.origin()).parse::<tauri::Url>() else { return };
    match handle.webview_windows().into_values().next() {
        Some(window) => {
            if let Err(error) = window.navigate(url) {
                tracing::error!(%error, "opening a link failed");
            }
        }
        None => tracing::warn!(%path, "a link came before the app had a window"),
    }
}

/// Let the application call native functions, and send it the device's events.
///
/// Each event goes to the application's listeners first, then to the
/// page as a `native-event` DOM event, so a page can reload once the listeners have run:
///
/// ```js
/// document.addEventListener('native-event', (e) => console.log(e.detail.event, e.detail.payload));
/// ```
pub fn connect<R: Runtime>(app: &tauri::AppHandle<R>, native: &Arc<NativeApp>) {
    connect_while(app, native, || true, |_, _| {});
}

/// [`connect`], for a shell whose screens aren't always its own application's: the device's
/// events, and the taps on native screens, go to the application while `owns` says so, and to
/// `elsewhere` while it doesn't, as LaraNative Dev sends them to the app it shows from a laptop.
/// (The bridge has one listener: this is it.) The application can call native functions all the
/// while.
pub fn connect_while<R: Runtime>(
    app: &tauri::AppHandle<R>,
    native: &Arc<NativeApp>,
    owns: impl Fn() -> bool + Send + Sync + 'static,
    elsewhere: impl Fn(String, serde_json::Value) + Send + Sync + 'static,
) {
    use tauri_plugin_laranative::NativeBridgeExt;

    // Phones have bridge functions; desktops have none yet, so `laranative::is_available()` stays
    // false there...
    if !cfg!(any(target_os = "android", target_os = "ios")) {
        return;
    }

    native.connect(TauriBridge(app.clone()));
    #[cfg(all(feature = "links", any(target_os = "android", target_os = "ios")))]
    follow_links(app, native);

    let (app, native) = (app.clone(), Arc::clone(native));
    let listening = app.clone().native_bridge().listen(move |name, payload| {
        if !owns() {
            elsewhere(name, payload);
            return;
        }
        let (app, native) = (app.clone(), Arc::clone(&native));
        tauri::async_runtime::spawn(async move {
            // A tap on a native screen, which goes to the app as a request...
            if name == laranative::view::ACTION {
                native.act_on_screen(payload).await;
                return;
            }
            // A link that opened the app, in an Android build with no WebView, where the deep-link
            // plugin never starts: it opens as that plugin's links do...
            #[cfg(all(feature = "links", target_os = "android"))]
            if name == LINK_OPENED {
                let link = payload["url"].as_str().and_then(|url| url.parse::<tauri::Url>().ok());
                if let Some(path) = link.as_ref().and_then(crate::links::path) {
                    link_arrived(&app, &native, path);
                }
                return;
            }
            // The phone's time in the background, with the app running: its listeners, then its
            // queue, then the phone hears it's done (iOS ends the task then)...
            if name == laranative::background::RUN {
                let finished = native.run_in_background().await;
                if let Err(error) = &finished {
                    tracing::error!(%error, "a background listener failed");
                }
                native.tell_phone("Background.Finished", serde_json::json!({ "ok": finished.is_ok() })).await;
                return;
            }
            tracing::debug!(event = %name, %payload, "native event");
            if let Err(error) = native.dispatch_native_event(name.clone(), payload.clone()).await {
                tracing::error!(event = %name, %error, "a native event listener failed");
            }

            // Native screens that reload on it do, now the listeners have run...
            native.tell_phone("View.Event", serde_json::json!({ "event": name })).await;

            let detail = serde_json::json!({ "event": name, "payload": payload });
            let script = format!("document.dispatchEvent(new CustomEvent('native-event', {{ detail: {detail} }}));");
            for window in app.webview_windows().values() {
                if let Err(error) = window.eval(&script) {
                    tracing::error!(%error, "sending a native event to the page failed");
                }
            }
        });
    });

    if let Err(error) = listening {
        tracing::error!(%error, "listening for native events failed");
    }
}

/// Runs the application's native calls through the native bridge plugin.
struct TauriBridge<R: Runtime>(tauri::AppHandle<R>);

impl<R: Runtime> laranative::Bridge for TauriBridge<R> {
    fn call(&self, function: &str, parameters: serde_json::Value) -> laranative::Call {
        use tauri_plugin_laranative::{Error, NativeBridgeExt};

        let (app, function) = (self.0.clone(), function.to_owned());
        Box::pin(async move {
            #[cfg(any(target_os = "android", target_os = "ios"))]
            if function == "View.Web"
                && app.try_state::<WebDisabled>().is_some()
                && let Some(target) = parameters["url"].as_str()
                && app.state::<Arc<NativeApp>>().is_app_url(target)
            {
                return app
                    .native_bridge()
                    .call(
                        "View.Failed",
                        serde_json::json!({
                            "screen": parameters["screen"],
                            "message": "This destination requires an in-app web view.",
                        }),
                    )
                    .await
                    .map_err(|error| laranative::Error::Native {
                        function,
                        code: "BRIDGE".to_owned(),
                        message: error.to_string(),
                    });
            }
            app.native_bridge().call(&function, parameters).await.map_err(|error| match error {
                Error::Unsupported => laranative::Error::Unavailable,
                Error::Native { code, message } => laranative::Error::Native { function, code, message },
                Error::Bridge(message) => laranative::Error::Native { function, code: "BRIDGE".to_owned(), message },
            })
        })
    }
}

/// A window that loads the application and stays on it.
///
/// # Errors
///
/// Returns an error when the application's origin isn't a valid URL.
pub fn window<'a, R: Runtime, M: Manager<R>>(
    manager: &'a M,
    label: &str,
    native: &Arc<NativeApp>,
) -> tauri::Result<WebviewWindowBuilder<'a, R, M>> {
    // A link that opened the app opens it there instead...
    let path = first_path(manager.app_handle()).unwrap_or_else(|| "/".to_owned());
    window_at(manager, label, native, &path)
}

fn window_at<'a, R: Runtime, M: Manager<R>>(
    manager: &'a M,
    label: &str,
    native: &Arc<NativeApp>,
    path: &str,
) -> tauri::Result<WebviewWindowBuilder<'a, R, M>> {
    let url = format!("{}{path}", native.origin())
        .parse()
        .map_err(|error: url::ParseError| tauri::Error::InvalidUrl(error))?;
    let guard = Arc::clone(native);

    let builder =
        WebviewWindowBuilder::new(manager, label, WebviewUrl::CustomProtocol(url)).on_navigation(move |url| {
            let stays = guard.is_app_url(url.as_str());
            if !stays {
                tracing::warn!(%url, "blocked navigation away from the app");
            }
            stays
        });

    // Only Android's WebView drops the bodies of intercepted requests...
    let builder =
        if cfg!(target_os = "android") { builder.initialization_script(include_str!("body_shim.js")) } else { builder };
    // ...and none streams a custom scheme's response, so streaming requests go over IPC (after the
    // body shim, as they carry their bodies themselves).
    let builder = builder.initialization_script(include_str!("stream_shim.js"));
    // An update over the air is kept once a page is up with it...
    #[cfg(feature = "updates")]
    let builder =
        if native.is_on_trial() { builder.initialization_script(include_str!("update_shim.js")) } else { builder };
    Ok(builder)
}

/// The URL a webview loads the custom scheme from.
///
/// Android and Windows webviews only intercept `http(s)` URLs, so Tauri serves a scheme there at
/// `http://<scheme>.localhost`. Elsewhere it's `<scheme>://localhost`.
pub fn origin(scheme: &str) -> String {
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{scheme}.localhost")
    } else {
        format!("{scheme}://localhost")
    }
}

/// The URI scheme protocol handler.
pub fn protocol<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: http::Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    if request.uri().path() == BOOTSTRAP_PATH {
        responder.respond(
            http::Response::builder()
                .header(http::header::CONTENT_TYPE, "text/html; charset=utf-8")
                .body(b"<!doctype html><meta name=color-scheme content=dark>".to_vec())
                .unwrap_or_default(),
        );
        return;
    }
    let app = context.app_handle();
    let Some(native) = app.try_state::<Arc<NativeApp>>().map(|state| Arc::clone(&state)) else {
        let unavailable = http::Response::builder()
            .status(http::StatusCode::SERVICE_UNAVAILABLE)
            .body(b"The application is still starting.".to_vec());
        responder.respond(unavailable.unwrap_or_default());
        return;
    };

    let (mut parts, body) = request.into_parts();
    let mut body = Bytes::from(body);
    if let Some(id) = parts.headers.remove(REQUEST_ID_HEADER) {
        let stashed = app.try_state::<BodyStash>().and_then(|stash| {
            let id = id.to_str().ok()?;
            stash.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id)
        });
        match stashed {
            Some(stashed) => body = stashed,
            None => tracing::warn!(?id, "a request's body was never sent ahead"),
        }
    }

    tauri::async_runtime::spawn(async move {
        let started = std::time::Instant::now();
        let (method, uri) = (parts.method.clone(), parts.uri.clone());
        tracing::trace!(%method, %uri, headers = ?parts.headers, "webview request headers");

        let response = native.handle(http::Request::from_parts(parts, body)).await;
        tracing::debug!(%method, %uri, status = response.status().as_u16(), elapsed = ?started.elapsed(), "webview request");

        let (parts, body) = response.into_parts();
        responder.respond(http::Response::from_parts(parts, body.to_vec()));
    });
}

/// Handles the bridge's own IPC commands, and returns `false` for any other.
pub fn invoke_handler<R: Runtime>(invoke: Invoke<R>) -> bool {
    match invoke.message.command() {
        STASH_COMMAND => stash_body(invoke),
        STREAM_COMMAND => start_stream(invoke),
        STREAM_CANCEL_COMMAND => cancel_stream(invoke),
        #[cfg(feature = "updates")]
        TRIAL_COMMAND => trial(invoke),
        _ => return false,
    }
    true
}

/// What the page says of the update that's on trial (`update_shim.js`): whether it can be seen, or
/// that it's up, or can't be. Answers whether that has the app go back to what it had.
#[cfg(feature = "updates")]
fn trial<R: Runtime>(invoke: Invoke<R>) {
    let native = invoke.message.webview_ref().try_state::<Arc<NativeApp>>().map(|native| Arc::clone(&native));
    let left = match (native, invoke.message.payload()) {
        (Some(native), InvokeBody::Json(said)) => {
            if let Some(seen) = said["seen"].as_bool() {
                native.trial_is_seen(seen);
            }
            match said["works"].as_bool() {
                Some(true) => native.end_trial(Ok(())),
                Some(false) => native.end_trial(Err(said["reason"].as_str().unwrap_or("its page stayed blank"))),
                None => false,
            }
        }
        _ => false,
    };
    invoke.resolver.resolve(left);
}

fn stash_body<R: Runtime>(invoke: Invoke<R>) {
    #[derive(serde::Deserialize)]
    struct Stashed {
        id: String,
        body: String,
    }

    let stashed = match invoke.message.payload() {
        InvokeBody::Json(json) => serde_json::from_value::<Stashed>(json.clone()).ok(),
        InvokeBody::Raw(_) => None,
    };
    let Some(stashed) = stashed else {
        invoke.resolver.reject("expected `{ id, body }` with a base64 body");
        return;
    };
    if stashed.body.len() > (MAX_STASHED_BODY_BYTES / 3 + 1) * 4 {
        invoke.resolver.reject("request body exceeds maximum allowed size");
        return;
    }
    let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(stashed.body) else {
        invoke.resolver.reject("expected `{ id, body }` with a base64 body");
        return;
    };
    if decoded.len() > MAX_STASHED_BODY_BYTES {
        invoke.resolver.reject("request body exceeds maximum allowed size");
        return;
    }
    let (id, body) = (stashed.id, Bytes::from(decoded));

    match invoke.message.webview().try_state::<BodyStash>() {
        Some(stash) => {
            let mut bodies = stash.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            bodies.insert(id, body);
            invoke.resolver.resolve(());
        }
        None => invoke.resolver.reject("laranative_runtime::tauri::init wasn't called"),
    }
}

/// A request whose response the page reads as it comes (`stream_shim.js`): the response's head,
/// then each piece of its body as raw bytes, go through `channel`; the channel's end is the
/// body's. Answers the stream's id, to cancel it with.
fn start_stream<R: Runtime>(invoke: Invoke<R>) {
    use futures_util::StreamExt as _;
    use tauri::ipc::{InvokeResponseBody, JavaScriptChannelId};

    #[derive(serde::Deserialize)]
    struct Streamed {
        url: String,
        method: String,
        headers: Vec<(String, String)>,
        body: Option<String>,
        channel: JavaScriptChannelId,
    }

    let webview = invoke.message.webview();
    let streamed = match invoke.message.payload() {
        InvokeBody::Json(json) => serde_json::from_value::<Streamed>(json.clone()).ok(),
        InvokeBody::Raw(_) => None,
    };
    let (Some(streamed), Some(native), Some(streams)) =
        (streamed, webview.try_state::<Arc<NativeApp>>(), webview.try_state::<Streams>())
    else {
        invoke.resolver.reject("expected `{ url, method, headers, body, channel }` from an app that has started");
        return;
    };
    let native = Arc::clone(&native);
    if !native.is_app_url(&streamed.url) {
        invoke.resolver.reject("only the application's own responses stream through the bridge");
        return;
    }

    let mut request = http::Request::builder().method(streamed.method.as_str()).uri(streamed.url.as_str());
    for (name, value) in &streamed.headers {
        request = request.header(name, value);
    }
    let body = streamed.body.and_then(|body| base64::engine::general_purpose::STANDARD.decode(body).ok());
    let Ok(request) = request.body(Bytes::from(body.unwrap_or_default())) else {
        invoke.resolver.reject("the request isn't valid");
        return;
    };

    let channel = streamed.channel.channel_on::<R, InvokeResponseBody>(webview.clone());
    let id = streams.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let app = webview.app_handle().clone();
    let task = tauri::async_runtime::spawn(async move {
        let (parts, mut body) = native.stream(request).await.into_parts();
        let headers: Vec<(&str, &str)> =
            parts.headers.iter().filter_map(|(name, value)| Some((name.as_str(), value.to_str().ok()?))).collect();
        let head = serde_json::json!({ "status": parts.status.as_u16(), "headers": headers });
        if channel.send(InvokeResponseBody::Json(head.to_string())).is_ok() {
            while let Some(piece) = body.next().await {
                if !piece.is_empty() && channel.send(InvokeResponseBody::Raw(piece.to_vec())).is_err() {
                    break;
                }
            }
            // The body ended: said in so many words, as dropping the channel says it only on
            // desktop. On phones Tauri (2.13) keeps every channel, for native plugins to reach,
            // so the page would never hear of the end...
            let _ = channel.send(InvokeResponseBody::Json(r#"{"end":true}"#.to_owned()));
        }
        drop(channel);
        if let Some(streams) = app.try_state::<Streams>() {
            streams.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&id);
        }
    });
    let mut running = streams.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    running.retain(|_, task| !task.inner().is_finished());
    running.insert(id, task);
    invoke.resolver.resolve(serde_json::json!({ "id": id }));
}

/// The page stopped reading a stream, such as an EventSource it closed: stop the response.
fn cancel_stream<R: Runtime>(invoke: Invoke<R>) {
    let id = match invoke.message.payload() {
        InvokeBody::Json(json) => json.get("id").and_then(serde_json::Value::as_u64),
        InvokeBody::Raw(_) => None,
    };
    let webview = invoke.message.webview();
    let task = id.and_then(|id| {
        let streams = webview.try_state::<Streams>()?;
        let mut running = streams.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        running.remove(&id)
    });
    if let Some(task) = task {
        task.abort();
    }
    invoke.resolver.resolve(());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_stash_evicts_only_the_oldest_entry() {
        let mut stash = StashedBodies::default();
        for index in 0..=MAX_STASHED_BODIES {
            stash.insert(format!("req-{index}"), Bytes::from(format!("body-{index}")));
        }
        assert_eq!(stash.bodies.len(), MAX_STASHED_BODIES);
        assert_eq!(stash.remove("req-0"), None, "oldest entry was evicted");
        assert_eq!(stash.remove("req-1"), Some(Bytes::from("body-1")), "newer entries stay");
        assert_eq!(
            stash.remove(&format!("req-{MAX_STASHED_BODIES}")),
            Some(Bytes::from(format!("body-{MAX_STASHED_BODIES}")))
        );
    }
}
