//! The server phones and the dev console talk to, on the port `laranative dev` was given. It
//! stays up while the app restarts behind it:
//!
//! - `/_laranative/…` is the dev console, which answers this computer only, and LaraNative Dev's
//!   APK, which any phone on the network can download. The console is a Laravel Rust app with Vue
//!   pages (`apps/dev-console`), which [`console`] starts; the dev server keeps the plumbing it
//!   stands on, such as the webviews' DevTools, and implements [`DevServer`] for it.
//! - Phones plugged into this computer reach the same server through `adb reverse`, on a port of
//!   its own that only this computer listens on. What comes through it is a phone, not this
//!   computer, so the console refuses it, however local it looks.
//! - Everything else goes to the app on its private address: pages, assets, and the phone's
//!   WebSocket; or to Vite, on this computer's loopback, for the frontend's modules and hot
//!   reload. Only this computer, asking for `localhost`, and phones with the connect code's token
//!   get them: LaraNative Dev's webview has a session cookie for it (see [`SESSION_PATH`]). While
//!   the app is rebuilding, requests wait for it rather than fail; when it didn't build, they get a
//!   page with the compiler's errors.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::ws::{Message as AxumMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, FromRequestParts, Path, Request, State};
use axum::response::{Html, IntoResponse, Json, Response};
use axum::routing::{get, post};
use dev_console::{DevApp, DevServer, Overview, Server};
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use futures_util::{SinkExt, StreamExt};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use http_body_util::BodyExt;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use laranative_dev_protocol::{
    CONSOLE_PATH, ConnectLink, ConsoleMessage, Entry, EntryKind, FILES_PATH, SESSION_COOKIE, SESSION_PATH, STATUS_PATH,
    ServerState, TOKEN_HEADER, USB_PATH,
};
use serde_json::{Value, json};
use tokio::sync::{broadcast, watch};
use tokio_tungstenite::tungstenite::Message as WireMessage;
use tower::ServiceExt;

use super::devices::Devices;
use super::devtools::{self, Frontend};
use super::feed::Feed;

pub(crate) const PATH: &str = "/_laranative";
/// Where phones download LaraNative Dev.
pub(crate) const DEV_APP_PATH: &str = "/_laranative/dev-app.apk";
/// How long a request waits for the app to finish rebuilding: a first build of a Laravel app
/// can take minutes.
const WAIT_FOR_APP: Duration = Duration::from_secs(300);
/// How long an outbound request to the local app or Vite may wait for response headers.
const PROXY_TIMEOUT: Duration = Duration::from_secs(60);
/// How long an outbound WebSocket handshake to the app, Vite, or a device webview may take.
const SOCKET_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest text response `proxy_vite` buffers in memory to rewrite Vite's origin.
const MAX_VITE_BODY: usize = 32 * 1024 * 1024;

/// What the app is doing.
#[derive(Debug, Clone)]
pub(crate) enum Phase {
    Building { since: Instant, reason: String },
    Running,
    Failed { output: String },
}

pub(crate) struct Host {
    pub(crate) link: ConnectLink,
    /// The app's private address.
    pub(crate) app: SocketAddr,
    pub(crate) feed: Arc<Feed>,
    pub(crate) devices: Arc<Devices>,
    phase: watch::Sender<Phase>,
    dev_app: Option<PathBuf>,
    qr: String,
    dev_app_qr: Option<String>,
    phone: Mutex<Option<(String, bool)>>,
    client: Client<HttpConnector, Body>,
    devtools: Frontend,
    /// Vite, on this computer's loopback, while it serves the frontend: its modules and hot reload
    /// go through here, behind the same token as the app's pages.
    vite: Mutex<Option<Vite>>,
    /// The app's `public` folder, whose files are anyone's, as on its server.
    public: Mutex<Option<PathBuf>>,
}

/// Where Vite serves, on this computer only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Vite {
    pub(crate) address: SocketAddr,
    /// The address Laravel's Vite plugin puts in front of asset URLs, such as
    /// `http://127.0.0.1:5173`: Vite's answers lose it on their way through, so they load from
    /// wherever the page came from.
    pub(crate) origin: String,
}

impl Host {
    pub(crate) fn new(
        link: ConnectLink,
        app: SocketAddr,
        dev_app: Option<PathBuf>,
        devices: Arc<Devices>,
        feed: Arc<Feed>,
    ) -> Arc<Self> {
        // The web address: a phone's camera opens LaraNative Dev with it, or laranative.com's page
        // for getting the app, which never sees the token...
        let qr = qr_svg(&link.web()).unwrap_or_default();
        let dev_app_qr = dev_app.as_ref().and_then(|_| qr_svg(&dev_app_url(&link)));
        // No pooled connections: the app restarts often, and a pooled connection to the last
        // one fails the next request...
        let mut connector = HttpConnector::new();
        connector.set_connect_timeout(Some(Duration::from_secs(10)));
        let client = Client::builder(TokioExecutor::new()).pool_max_idle_per_host(0).build(connector);

        Arc::new(Self {
            link,
            app,
            feed,
            devices,
            phase: watch::channel(Phase::Building { since: Instant::now(), reason: "Starting".to_owned() }).0,
            dev_app,
            qr,
            dev_app_qr,
            phone: Mutex::new(None),
            client,
            devtools: Frontend::new(),
            vite: Mutex::new(None),
            public: Mutex::new(None),
        })
    }

    /// The app's `public` folder: its files are anyone's, as they are on its server, so the
    /// phone's media players, which don't carry LaraNative Dev's session, can play its videos.
    pub(crate) fn set_public(&self, public: &std::path::Path) {
        *self.public.lock().unwrap_or_else(PoisonError::into_inner) = public.canonicalize().ok();
    }

    /// Whether `request` names a file of the app's by where it is on this computer, as Vite's hot
    /// reload does for a module it imported so: `/home/you/app/resources/js/pages/Notes.vue`. Vite
    /// answers those, as it does `/@fs/`'s.
    fn is_in_project(&self, request: &Request) -> bool {
        let Some(public) = self.public.lock().unwrap_or_else(PoisonError::into_inner).clone() else { return false };
        // Use a URL path so spaces are encoded and Windows paths use forward slashes and a drive letter.
        let Some(root) = public.parent().and_then(|root| url::Url::from_directory_path(root).ok()) else {
            return false;
        };
        let path = request.uri().path();
        match root.host_str() {
            Some(host) => path.starts_with(&format!("//{host}{}", root.path())),
            None => path.starts_with(root.path()),
        }
    }

    /// Whether `request` asks for a file in the app's `public` folder, which anyone may have: a
    /// plain `GET` or `HEAD` of a file there, its path followed through any links, and not `hot`,
    /// which names Vite.
    fn is_public_file(&self, request: &Request) -> bool {
        if !matches!(*request.method(), axum::http::Method::GET | axum::http::Method::HEAD) {
            return false;
        }
        let Some(public) = self.public.lock().unwrap_or_else(PoisonError::into_inner).clone() else { return false };
        let path = request.uri().path();
        let relative = path.trim_start_matches('/');
        if relative.is_empty()
            || path.contains('%')
            || relative.split('/').any(|segment| segment.is_empty() || segment.starts_with('.'))
        {
            return false;
        }
        public
            .join(relative)
            .canonicalize()
            .is_ok_and(|file| file.starts_with(&public) && file.is_file() && file != public.join("hot"))
    }

    /// Send the frontend's modules and hot reload to `vite`, or, with `None`, to the app again.
    pub(crate) fn set_vite(&self, vite: Option<Vite>) {
        *self.vite.lock().unwrap_or_else(PoisonError::into_inner) = vite;
    }

    /// Whether `caller` may use the app: this computer, by its local name, or a phone with the
    /// token, as LaraNative Dev's session cookie or the token header.
    fn admits(&self, caller: Caller, headers: &HeaderMap) -> bool {
        caller.is_this_computer(headers) || self.has_token(headers)
    }

    /// Whether a request carries the token: LaraNative Dev's session cookie, or the token header.
    fn has_token(&self, headers: &HeaderMap) -> bool {
        laranative_dev_protocol::has_token(
            &self.link.token,
            headers.get(TOKEN_HEADER).and_then(|value| value.to_str().ok()),
            headers.get_all(header::COOKIE).iter().filter_map(|value| value.to_str().ok()),
        )
    }

    /// What the app is doing, as `/_laranative/status` and the console's state say: the message
    /// says what changed, or has the compiler's errors.
    fn status(&self) -> serde_json::Value {
        match &*self.phase.borrow() {
            Phase::Building { reason, .. } => json!({ "state": "building", "message": reason }),
            Phase::Running => json!({ "state": "running" }),
            Phase::Failed { output } => json!({ "state": "failed", "message": output }),
        }
    }

    /// Where phones download LaraNative Dev, when there's an APK to offer.
    pub(crate) fn dev_app_url(&self) -> Option<String> {
        self.dev_app.as_ref().map(|_| dev_app_url(&self.link))
    }

    /// The app is being built and started, because of `reason`.
    pub(crate) fn building(&self, reason: &str) {
        self.phase.send_replace(Phase::Building { since: Instant::now(), reason: reason.to_owned() });
        self.feed.record(EntryKind::Server { state: ServerState::Building, message: reason.to_owned() });
    }

    /// The app didn't build or start, or it stopped by itself, having printed `output`.
    pub(crate) fn failed(&self, output: String) {
        self.phase.send_replace(Phase::Failed { output: output.clone() });
        self.feed.record(EntryKind::Server { state: ServerState::Failed, message: output });
    }

    /// Whether the app is up.
    pub(crate) fn is_running(&self) -> bool {
        matches!(*self.phase.borrow(), Phase::Running)
    }

    fn running(&self, since: Instant) {
        self.phase.send_replace(Phase::Running);
        let message = format!("The app is ready ({:.1}s)", since.elapsed().as_secs_f32());
        self.feed.record(EntryKind::Server { state: ServerState::Running, message });
    }

    /// Serve until `shutdown` completes: on each of `listeners` (this computer's network address,
    /// and its loopback), and on `usb`, the port phones reach through `adb reverse`. The rest of
    /// `/_laranative` is `console`'s, which [`console`] starts.
    pub(crate) async fn serve(
        self: Arc<Self>,
        console: axum::Router,
        listeners: Vec<tokio::net::TcpListener>,
        usb: Option<tokio::net::TcpListener>,
        tls: Option<tokio_rustls::TlsAcceptor>,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        use futures_util::FutureExt as _;

        let installer = self
            .dev_app
            .as_ref()
            .map(|_| axum::Router::new().route(DEV_APP_PATH, get(dev_app)).with_state(self.clone()));
        let router = axum::Router::new()
            .route(DEV_APP_PATH, get(dev_app))
            .route(SESSION_PATH, get(session))
            .route(&format!("{PATH}/cdp/{{target}}"), get(cdp))
            .route(&format!("{PATH}/screen/{{serial}}"), get(screen))
            .route(STATUS_PATH, get(status))
            .route(CONSOLE_PATH, post(console_lines))
            .route(USB_PATH, get(usb_proof))
            .route(&format!("{}/{{*path}}", devtools::PATH), get(devtools_file))
            .fallback(proxy)
            .layer(axum::Extension(Console(console)))
            .with_state(self);

        let mut served: futures_util::stream::FuturesUnordered<BoxFuture<'static, std::io::Result<()>>> =
            futures_util::stream::FuturesUnordered::new();
        for listener in listeners {
            if !listener.local_addr()?.ip().is_loopback() {
                let Some(tls) = tls.clone() else {
                    return Err(std::io::Error::other("network previews require TLS"));
                };
                served.push(super::secure::serve(listener, tls, router.clone(), installer.clone()).boxed());
            } else {
                served.push(
                    axum::serve(listener, router.clone().into_make_service_with_connect_info::<SocketAddr>())
                        .into_future()
                        .boxed(),
                );
            }
        }
        if let Some(usb) = usb {
            let router = router.layer(axum::Extension(ThroughUsb));
            match tls {
                Some(tls) => served.push(super::secure::serve(usb, tls, router, None).boxed()),
                #[cfg(not(test))]
                None => return Err(std::io::Error::other("USB previews require TLS")),
                #[cfg(test)]
                None => served.push(
                    axum::serve(usb, router.into_make_service_with_connect_info::<SocketAddr>()).into_future().boxed(),
                ),
            }
        }
        tokio::select! {
            () = shutdown => Ok(()),
            result = served.next() => result.unwrap_or(Ok(())),
        }
    }

    /// Notice when the app is up, then follow what it does, for as long as `laranative dev` runs.
    pub(crate) async fn follow_app(self: Arc<Self>) {
        let mut phase = self.phase.subscribe();
        // The app's own ids, so entries it sends again after a reconnect aren't shown twice...
        let mut last_seen = 0u64;

        loop {
            let current = phase.borrow_and_update().clone();
            match current {
                Phase::Building { since, .. } => {
                    if tokio::net::TcpStream::connect(self.app).await.is_ok() {
                        self.running(since);
                        continue;
                    }
                    let _ = tokio::time::timeout(Duration::from_millis(150), phase.changed()).await;
                }
                Phase::Running => {
                    self.read_app_feed(&mut last_seen).await;
                    self.phone_left();
                    let _ = tokio::time::timeout(Duration::from_millis(300), phase.changed()).await;
                }
                Phase::Failed { .. } => {
                    if phase.changed().await.is_err() {
                        return;
                    }
                }
            }
        }
    }

    /// Record the app's entries until it stops.
    async fn read_app_feed(&self, last_seen: &mut u64) {
        let Ok(request) = http::Request::get(format!("http://{}{PATH}/stream", self.app)).body(Body::empty()) else {
            return;
        };
        let Ok(Ok(response)) = tokio::time::timeout(Duration::from_secs(10), self.client.request(request)).await else {
            return;
        };
        let mut body = response.into_body();
        let mut events = SseReader::default();

        while let Some(Ok(frame)) = body.frame().await {
            let Some(chunk) = frame.data_ref() else { continue };
            for data in events.push(&String::from_utf8_lossy(chunk)) {
                if let Ok(entry) = serde_json::from_str::<Entry>(&data) {
                    self.take_from_app(entry, last_seen);
                }
            }
        }
    }

    fn take_from_app(&self, entry: Entry, last_seen: &mut u64) {
        if entry.id <= *last_seen {
            return;
        }
        *last_seen = entry.id;
        if let EntryKind::Phone { connected, device, ready } = &entry.kind {
            *self.phone.lock().unwrap_or_else(PoisonError::into_inner) = connected.then(|| (device.clone(), *ready));
        }
        self.feed.record_at(entry.at, entry.kind);
    }

    /// The app stopped, and with it the phone's connection, which it couldn't record itself.
    fn phone_left(&self) {
        if let Some((device, _)) = self.phone.lock().unwrap_or_else(PoisonError::into_inner).take() {
            self.feed.record(EntryKind::Phone { connected: false, device, ready: false });
        }
    }

    /// Wait for the app to be running, or say why it isn't.
    async fn wait_for_app(&self) -> Result<(), Response> {
        let mut phase = self.phase.subscribe();
        let waited =
            tokio::time::timeout(WAIT_FOR_APP, phase.wait_for(|phase| !matches!(phase, Phase::Building { .. }))).await;
        match waited {
            Ok(Ok(phase)) => match &*phase {
                Phase::Failed { output } => {
                    Err(waiting_page(StatusCode::SERVICE_UNAVAILABLE, "The app didn't build", output))
                }
                Phase::Running | Phase::Building { .. } => Ok(()),
            },
            Ok(Err(_)) => Err((StatusCode::SERVICE_UNAVAILABLE, "The dev server is stopping.").into_response()),
            Err(_) => Err(waiting_page(StatusCode::SERVICE_UNAVAILABLE, "The app is still building", "")),
        }
    }
}

/// Where a phone on the network downloads LaraNative Dev's APK.
fn dev_app_url(link: &ConnectLink) -> String {
    format!("http://{}{DEV_APP_PATH}", link.address())
}

pub(crate) fn qr_svg(text: &str) -> Option<String> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    Some(code.render::<qrcode::render::svg::Color<'_>>().min_dimensions(240, 240).build())
}

// --- Who may use what ---

/// Marks requests that came through a phone's USB connection (`adb reverse`).
#[derive(Debug, Clone, Copy)]
struct ThroughUsb;

/// Who's asking: where the request came from, and whether it came through a phone's USB
/// connection. Those arrive from this computer's loopback, but they're the phone's: any app on it
/// can make them.
#[derive(Debug, Clone, Copy)]
struct Caller {
    peer: SocketAddr,
    through_usb: bool,
}

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut http::request::Parts, _: &S) -> Result<Self, Self::Rejection> {
        let ConnectInfo(peer) =
            *parts.extensions.get::<ConnectInfo<SocketAddr>>().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        Ok(Self { peer, through_usb: parts.extensions.get::<ThroughUsb>().is_some() })
    }
}

impl Caller {
    /// Whether this computer is asking, by its local name, so not a web page that reached it
    /// through a DNS name it controls, nor a phone through `adb reverse`.
    fn is_this_computer(self, headers: &HeaderMap) -> bool {
        !self.through_usb
            && self.peer.ip().is_loopback()
            && host(headers).is_some_and(laranative_dev_protocol::is_local_host)
    }
}

/// The console shows the app's internals and drives the phones: it answers this computer only,
/// and only by its local name, so a web page can't reach it through a DNS name it controls.
fn only_this_computer(caller: Caller, headers: &HeaderMap) -> Result<(), Response> {
    if caller.is_this_computer(headers) {
        Ok(())
    } else {
        Err((StatusCode::FORBIDDEN, "The dev console only answers this computer: open it at http://localhost.")
            .into_response())
    }
}

/// Actions come from the console's own page, not another site's.
fn from_the_console(headers: &HeaderMap) -> Result<(), Response> {
    let origin = headers.get(header::ORIGIN).and_then(|origin| origin.to_str().ok());
    if origin.is_some_and(|origin| origin.strip_prefix("http://") == host(headers)) {
        Ok(())
    } else {
        Err((StatusCode::FORBIDDEN, "Only the dev console's page can do that.").into_response())
    }
}

/// A webview's DevTools connection: the console's page, Chrome's DevTools, or a tool that isn't a
/// web page at all.
fn may_inspect(headers: &HeaderMap) -> bool {
    match headers.get(header::ORIGIN).and_then(|origin| origin.to_str().ok()) {
        None => true,
        Some(origin) => {
            origin.strip_prefix("http://") == host(headers)
                || origin == "https://chrome-devtools-frontend.appspot.com"
                || origin.starts_with("devtools://")
        }
    }
}

fn host(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::HOST).and_then(|host| host.to_str().ok())
}

/// LaraNative Dev's APK, streamed from disk: the debug build is tens of megabytes. Any phone on
/// the network may download it: it's the app phones need to connect at all.
async fn dev_app(State(host): State<Arc<Host>>) -> Response {
    let Some(apk) = &host.dev_app else {
        return (StatusCode::NOT_FOUND, "This dev server has no LaraNative Dev APK to offer.").into_response();
    };
    let file = match tokio::fs::File::open(apk).await {
        Ok(file) => file,
        Err(error) => {
            return (StatusCode::NOT_FOUND, format!("LaraNative Dev's APK can't be read: {error}")).into_response();
        }
    };
    let length = file.metadata().await.map(|metadata| metadata.len()).ok();

    let mut response = Body::from_stream(tokio_util::io::ReaderStream::new(file)).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/vnd.android.package-archive"));
    headers
        .insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment; filename=\"LaraNative-Dev.apk\""));
    if let Some(length) = length {
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    }
    response
}

/// What the app is doing, for LaraNative Dev to show while the app restarts. Phones may ask: it's
/// what the app's own pages show while it can't answer. What changed, and the compiler's errors,
/// are for this computer and phones with the token only.
async fn status(caller: Caller, headers: HeaderMap, State(host): State<Arc<Host>>) -> Response {
    let mut status = host.status();
    if !host.admits(caller, &headers)
        && let Some(fields) = status.as_object_mut()
    {
        fields.remove("message");
    }
    ([(header::CACHE_CONTROL, "no-store")], Json(status)).into_response()
}

/// Give LaraNative Dev's webview the dev server's session, as a cookie, and send it on to the
/// page it opens: see [`SESSION_PATH`]. The token is the connect link's.
async fn session(
    State(host): State<Arc<Host>>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    session_response(&host.link.token, &query)
}

/// The answer to [`SESSION_PATH`] for `query`, on the dev server with `token`.
fn session_response(token: &str, query: &std::collections::HashMap<String, String>) -> Response {
    let offered = query.get("token").map(String::as_str).unwrap_or_default();
    if !laranative_dev_protocol::is_token(token, offered) {
        return (StatusCode::FORBIDDEN, "That code is from another dev server. Scan this one's code.").into_response();
    }
    // Only a page of this dev server's, so the link can't send the webview anywhere else...
    let to = query
        .get("to")
        .map(String::as_str)
        .filter(|to| to.starts_with('/') && !to.starts_with("//") && !to.contains('\\'))
        .and_then(|to| HeaderValue::from_str(to).ok())
        .unwrap_or(HeaderValue::from_static("/"));
    let cookie =
        format!("{SESSION_COOKIE}={}; Path=/; HttpOnly; SameSite=Lax", laranative_dev_protocol::session(token));
    let Ok(cookie) = HeaderValue::from_str(&cookie) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, to),
            (header::SET_COOKIE, cookie),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (header::REFERRER_POLICY, HeaderValue::from_static("no-referrer")),
        ],
    )
        .into_response()
}

/// Prove to a phone plugged in by USB that this is its dev server, before it sends the token: see
/// [`USB_PATH`]. Only through `adb reverse`, so nobody on the network can collect answers.
async fn usb_proof(
    caller: Caller,
    State(host): State<Arc<Host>>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    if !caller.through_usb {
        return StatusCode::NOT_FOUND.into_response();
    }
    let nonce = query.get("nonce").map(String::as_str).unwrap_or_default();
    if !(16..=128).contains(&nonce.len()) || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return (StatusCode::BAD_REQUEST, "The nonce should be 16 to 128 hex digits.").into_response();
    }
    let proof = laranative_dev_protocol::usb_proof(&host.link.token, nonce);
    ([(header::CACHE_CONTROL, "no-store")], proof).into_response()
}

/// What a page in LaraNative Dev printed to its console, from the phone: its webview has the
/// session, and older builds of LaraNative Dev send the connect link's token.
async fn console_lines(
    headers: HeaderMap,
    State(host): State<Arc<Host>>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
    body: axum::body::Bytes,
) -> Response {
    let token = query.get("token").map(String::as_str);
    let phone = token
        .map_or_else(|| host.has_token(&headers), |token| laranative_dev_protocol::is_token(&host.link.token, token));
    if !phone {
        return (StatusCode::FORBIDDEN, "That's not this dev server's token.").into_response();
    }
    let device = query.get("device").cloned().unwrap_or_else(|| "A phone".to_owned());
    let Ok(lines) = serde_json::from_slice::<Vec<ConsoleMessage>>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    for line in lines.into_iter().take(100) {
        host.feed.record_console(EntryKind::Console {
            level: line.level,
            message: line.message.chars().take(4000).collect(),
            source: line.source,
            stack: line.stack.map(|stack| stack.chars().take(8000).collect()),
            device: device.clone(),
        });
    }
    StatusCode::NO_CONTENT.into_response()
}

// --- The console ---

/// Start the dev console, for `host`: its views and built assets installed where it runs from, a
/// directory of the system's temporary one that only this run made (see [`dev_console::install`]),
/// and its routes, for [`Host::serve`].
///
/// # Errors
///
/// Fails when its files can't be written, or it doesn't start.
pub(crate) async fn console(host: &Arc<Host>) -> std::io::Result<axum::Router> {
    let files = dev_console::install(&std::env::temp_dir())?;
    let base = files.path().to_owned();
    let application = dev_console::configure(Arc::new(Dev(Arc::clone(host), files)), &base)
        .try_create()
        .map_err(|error| std::io::Error::other(format!("the dev console didn't start: {error}")))?;
    application
        .boot()
        .await
        .map_err(|error| std::io::Error::other(format!("the dev console didn't start: {error:#}")))?;
    Ok(application.into_router())
}

/// The console's routes, everything under `/_laranative` the dev server doesn't answer itself.
#[derive(Clone)]
struct Console(axum::Router);

impl Console {
    /// Hand the console `request`, from this computer only, and its actions from its own page.
    async fn answer(self, caller: Caller, request: Request) -> Response {
        let headers = request.headers();
        let reading = matches!(*request.method(), http::Method::GET | http::Method::HEAD);
        if let Err(response) =
            only_this_computer(caller, headers).and_then(|()| if reading { Ok(()) } else { from_the_console(headers) })
        {
            return response;
        }
        match self.0.oneshot(request).await {
            Ok(response) => response,
            Err(never) => match never {},
        }
    }
}

/// The dev server, as the console sees it, and the console's files, which it runs from. (The
/// console's app holds it, and the dev server the console's routes: they live as long as
/// `laranative dev` does, and the files are removed after.)
struct Dev(Arc<Host>, #[allow(dead_code, reason = "kept for as long as the console runs")] dev_console::Installed);

impl DevServer for Dev {
    fn overview(&self) -> Overview {
        let host = &self.0;
        let phone = host.phone.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let server = match &*host.phase.borrow() {
            Phase::Building { reason, .. } => Server { state: ServerState::Building, message: Some(reason.clone()) },
            Phase::Running => Server { state: ServerState::Running, message: None },
            Phase::Failed { output } => Server { state: ServerState::Failed, message: Some(output.clone()) },
        };
        Overview {
            app: host.link.url.as_str().trim_end_matches('/').to_owned(),
            link: host.link.web().to_string(),
            qr: host.qr.clone(),
            phone: phone.as_ref().map(|(device, _)| device.clone()),
            phone_ready: phone.is_some_and(|(_, ready)| ready),
            server,
            dev_app: host.dev_app_url().map(|url| DevApp { url, qr: host.dev_app_qr.clone().unwrap_or_default() }),
        }
    }

    fn entries(&self) -> Vec<Entry> {
        self.0.feed.recent()
    }

    fn follow(&self) -> BoxStream<'static, Entry> {
        futures_util::stream::unfold(self.0.feed.subscribe(), |mut feed| async move {
            loop {
                match feed.recv().await {
                    Ok(entry) => return Some((entry, feed)),
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        })
        .boxed()
    }

    fn devices(&self) -> BoxFuture<'_, Value> {
        Box::pin(self.0.devices.snapshot())
    }

    fn act(&self, serial: String, action: String) -> BoxFuture<'_, Result<String, String>> {
        let host = &self.0;
        Box::pin(async move { host.devices.act(&serial, &action, &host.link, host.dev_app.as_deref()).await })
    }

    fn start_emulator(&self, name: String) -> BoxFuture<'_, Result<String, String>> {
        Box::pin(async move { self.0.devices.start_emulator(&name).await })
    }

    fn start_pairing(&self) -> Result<(), String> {
        self.0.devices.start_pairing().map(|_| ())
    }

    fn pairing(&self) -> Value {
        self.0.devices.pairing()
    }
}

// --- Devices ---

/// A webview's DevTools protocol, for the console's preview and for Chrome's DevTools.
async fn cdp(
    peer: Caller,
    headers: HeaderMap,
    State(host): State<Arc<Host>>,
    Path(target): Path<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    if let Err(response) = only_this_computer(peer, &headers) {
        return response;
    }
    if !may_inspect(&headers) {
        return (StatusCode::FORBIDDEN, "Only the dev console and Chrome's DevTools can inspect the phone.")
            .into_response();
    }
    let Some(url) = host.devices.socket_url(&target) else {
        return (StatusCode::NOT_FOUND, "That webview has gone: the app was closed or restarted.").into_response();
    };
    match tokio::time::timeout(SOCKET_CONNECT_TIMEOUT, tokio_tungstenite::connect_async(url.as_str())).await {
        Ok(Ok((upstream, _))) => upgrade.max_message_size(256 << 20).on_upgrade(move |socket| pump(socket, upstream)),
        Ok(Err(error)) => (StatusCode::BAD_GATEWAY, format!("The webview didn't answer: {error}")).into_response(),
        Err(_) => (StatusCode::GATEWAY_TIMEOUT, "The webview didn't answer in time.").into_response(),
    }
}

/// The device `serial`'s screen, filmed, for the console's preview, which taps and types on it in
/// turn; or an iOS simulator's, by its UDID, a screenshot at a time, view only (see `mirror`).
async fn screen(
    peer: Caller,
    headers: HeaderMap,
    State(host): State<Arc<Host>>,
    Path(serial): Path<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    if let Err(response) = only_this_computer(peer, &headers) {
        return response;
    }
    if let Err(response) = from_the_console(&headers) {
        return response;
    }
    if let Some(adb) = host.devices.ready(&serial) {
        return upgrade.on_upgrade(move |socket| super::mirror::stream(adb, serial, socket));
    }
    if let Some(simctl) = host.devices.simulator(&serial) {
        let devices = Arc::clone(&host.devices);
        let udid = serial.clone();
        let booted = move || devices.is_booted(&udid);
        return upgrade.on_upgrade(move |socket| super::mirror::simulator(simctl, serial, booted, socket));
    }
    (StatusCode::NOT_FOUND, "That device isn't connected, or adb wasn't found.").into_response()
}

/// Chrome's DevTools, from the console's own address, so they may connect to the webview.
async fn devtools_file(
    peer: Caller,
    headers: HeaderMap,
    State(host): State<Arc<Host>>,
    Path(path): Path<String>,
) -> Response {
    if let Err(response) = only_this_computer(peer, &headers) {
        return response;
    }
    match host.devtools.file(&path).await {
        Ok((content_type, bytes)) => {
            ([(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, "max-age=31536000, immutable")], bytes)
                .into_response()
        }
        Err(status) => status.into_response(),
    }
}

// --- The app ---

async fn proxy(
    State(host): State<Arc<Host>>,
    axum::Extension(console): axum::Extension<Console>,
    peer: Caller,
    request: Request,
) -> Response {
    let path = request.uri().path();
    // The console's, never the app's: the app's own `/_laranative` answers this computer, which
    // everything coming through here looks like...
    if path == PATH || path.starts_with(&format!("{PATH}/")) {
        return console.answer(peer, request).await;
    }
    // Only this computer and phones with the token: anyone else on the Wi-Fi would use the app as
    // the phone's signed-in owner. The phone's own connection and its files have the token
    // checked in the app, where they're answered...
    if !is_checked_by_the_app(path) && !host.is_public_file(&request) && !host.admits(peer, request.headers()) {
        return not_yours(&host);
    }
    let vite = host.vite.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(vite) = vite.filter(|_| is_vite(&request) || host.is_in_project(&request)) {
        return if is_websocket(&request) {
            proxy_socket(vite.address, request).await
        } else {
            proxy_vite(&host, &vite, peer, request).await
        };
    }
    if is_websocket(&request) {
        // While the app is restarting it's refused, and LaraNative Dev tries again until it's back...
        if !matches!(*host.phase.borrow(), Phase::Running) {
            return (StatusCode::SERVICE_UNAVAILABLE, "The app is restarting.").into_response();
        }
        return proxy_socket(host.app, request).await;
    }
    if let Err(response) = host.wait_for_app().await {
        return response;
    }

    let (mut parts, body) = request.into_parts();
    let path_and_query = parts.uri.path_and_query().map_or("/", |path| path.as_str());
    let Ok(uri) = format!("http://{}{path_and_query}", host.app).parse() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    parts.uri = uri;
    remove_hop_by_hop(&mut parts.headers);
    if let Ok(forwarded) = HeaderValue::from_str(&peer.peer.ip().to_string()) {
        parts.headers.insert("x-forwarded-for", forwarded);
    }

    match tokio::time::timeout(PROXY_TIMEOUT, host.client.request(Request::from_parts(parts, body))).await {
        Ok(Ok(response)) => {
            let mut response = response.map(Body::new);
            remove_hop_by_hop(response.headers_mut());
            response.into_response()
        }
        Ok(Err(error)) => waiting_page(StatusCode::BAD_GATEWAY, "The app didn't answer", &error.to_string()),
        Err(_) => waiting_page(StatusCode::GATEWAY_TIMEOUT, "The app didn't answer in time", ""),
    }
}

/// The phone's WebSocket and its files, which the app answers itself, checking the token: the
/// WebSocket and uploads carry it, and a download's address is a ticket for that file alone.
fn is_checked_by_the_app(path: &str) -> bool {
    use laranative_dev_protocol::PATH as SOCKET_PATH;

    path == SOCKET_PATH
        || path == FILES_PATH
        || path.strip_prefix(FILES_PATH).and_then(|rest| rest.strip_prefix('/')).is_some_and(|rest| {
            let mut segments = rest.split('/');
            segments.next().is_some_and(|id| !id.is_empty())
                && segments.next().is_some_and(|name| !name.is_empty())
                && segments.next().is_none()
        })
}

/// The answer to anyone else: the dev server is there, but the app isn't theirs to use.
fn not_yours(host: &Host) -> Response {
    let port = host.link.url.port_or_known_default().unwrap_or(80);
    let message = format!(
        "This is a LaraNative dev server, and this device reaches it. It shows the app in LaraNative Dev, connected with its code, and on the computer running it, at http://localhost:{port}."
    );
    (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")], message).into_response()
}

fn is_websocket(request: &Request) -> bool {
    request.headers().get(header::UPGRADE).is_some_and(|upgrade| upgrade.as_bytes().eq_ignore_ascii_case(b"websocket"))
}

/// Whether Vite answers `request`: its own paths, the frontend's sources in `resources/`, the
/// packages it bundles, and its hot reload's WebSocket.
fn is_vite(request: &Request) -> bool {
    let path = request.uri().path();
    let hot_reload = request
        .headers()
        .get(header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|protocols| protocols.to_str().ok())
        .is_some_and(|protocols| {
            protocols.split(',').any(|protocol| matches!(protocol.trim(), "vite-hmr" | "vite-ping"))
        });
    hot_reload
        || ["/@vite/", "/@fs/", "/@id/", "/@react-refresh", "/resources/", "/node_modules/", "/__vite"]
            .iter()
            .any(|prefix| path.starts_with(prefix))
}

/// Pass `request` to Vite, and its answer back without Vite's own address in it, so what it
/// names loads from wherever the page came from: the phone can't reach Vite itself.
async fn proxy_vite(host: &Host, vite: &Vite, peer: Caller, request: Request) -> Response {
    let (mut parts, body) = request.into_parts();
    let path_and_query = parts.uri.path_and_query().map_or("/", |path| path.as_str());
    let Ok(uri) = format!("http://{}{path_and_query}", vite.address).parse() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    parts.uri = uri;
    remove_hop_by_hop(&mut parts.headers);
    // Vite needs neither the session nor the token, and answers uncompressed, to be rewritten...
    for name in [header::COOKIE, header::ACCEPT_ENCODING] {
        parts.headers.remove(name);
    }
    parts.headers.remove(TOKEN_HEADER);
    if let Ok(forwarded) = HeaderValue::from_str(&peer.peer.ip().to_string()) {
        parts.headers.insert("x-forwarded-for", forwarded);
    }

    let response =
        match tokio::time::timeout(PROXY_TIMEOUT, host.client.request(Request::from_parts(parts, body))).await {
            Ok(Ok(response)) => response,
            Ok(Err(error)) => return (StatusCode::BAD_GATEWAY, format!("Vite didn't answer: {error}")).into_response(),
            Err(_) => return (StatusCode::GATEWAY_TIMEOUT, "Vite didn't answer in time.").into_response(),
        };
    let (mut parts, body) = response.into_parts();
    remove_hop_by_hop(&mut parts.headers);
    let text = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| ["javascript", "css", "json", "html", "text/"].iter().any(|text| kind.contains(text)));
    if !text || vite.origin.is_empty() {
        return Response::from_parts(parts, Body::new(body));
    }
    let Ok(collected) = http_body_util::Limited::new(body, MAX_VITE_BODY).collect().await else {
        return (StatusCode::BAD_GATEWAY, "Vite's answer was too large or cut short.").into_response();
    };
    let bytes = collected.to_bytes();
    let rewritten = match std::str::from_utf8(&bytes) {
        Ok(text) if text.contains(&vite.origin) => axum::body::Bytes::from(text.replace(&vite.origin, "")),
        _ => bytes,
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(rewritten))
}

/// A WebSocket to `upstream`: the phone's to the app, or Vite's hot reload. The protocol the page
/// asked for goes along, as Vite's needs, and connecting first passes the answer on, such as a
/// refused token.
async fn proxy_socket(upstream: SocketAddr, request: Request) -> Response {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;

    let (mut parts, _) = request.into_parts();
    let path_and_query = parts.uri.path_and_query().map_or("/", |path| path.as_str()).to_owned();
    let protocols = parts.headers.get(header::SEC_WEBSOCKET_PROTOCOL).cloned();
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };

    let Ok(mut outgoing) = format!("ws://{upstream}{path_and_query}").into_client_request() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if let Some(protocols) = &protocols {
        outgoing.headers_mut().insert(header::SEC_WEBSOCKET_PROTOCOL, protocols.clone());
    }
    match tokio::time::timeout(SOCKET_CONNECT_TIMEOUT, tokio_tungstenite::connect_async(outgoing)).await {
        Ok(Ok((upstream, answer))) => {
            let chosen = answer
                .headers()
                .get(header::SEC_WEBSOCKET_PROTOCOL)
                .and_then(|protocol| protocol.to_str().ok())
                .map(str::to_owned);
            let upgrade = match chosen {
                Some(protocol) => upgrade.protocols([protocol]),
                None => upgrade,
            };
            upgrade.on_upgrade(move |socket| pump(socket, upstream))
        }
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(response))) => {
            let status = response.status();
            let body = response.into_body().map(|body| String::from_utf8_lossy(&body).into_owned()).unwrap_or_default();
            (status, body).into_response()
        }
        Ok(Err(error)) => (StatusCode::BAD_GATEWAY, format!("The app didn't answer: {error}")).into_response(),
        Err(_) => (StatusCode::GATEWAY_TIMEOUT, "The app didn't answer in time.").into_response(),
    }
}

/// Pass messages both ways until either side closes.
async fn pump<S>(client: WebSocket, upstream: tokio_tungstenite::WebSocketStream<S>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (mut client_sink, mut client_stream) = client.split();
    let (mut upstream_sink, mut upstream_stream) = upstream.split();

    let to_upstream = async {
        while let Some(Ok(message)) = client_stream.next().await {
            let message = match message {
                AxumMessage::Text(text) => WireMessage::text(text.as_str()),
                AxumMessage::Binary(bytes) => WireMessage::binary(bytes),
                AxumMessage::Close(_) => break,
                AxumMessage::Ping(_) | AxumMessage::Pong(_) => continue,
            };
            if upstream_sink.send(message).await.is_err() {
                break;
            }
        }
        let _ = upstream_sink.close().await;
    };
    let to_client = async {
        while let Some(Ok(message)) = upstream_stream.next().await {
            let message = match message {
                WireMessage::Text(text) => AxumMessage::Text(text.as_str().into()),
                WireMessage::Binary(bytes) => AxumMessage::Binary(bytes),
                WireMessage::Close(_) => break,
                WireMessage::Ping(_) | WireMessage::Pong(_) | WireMessage::Frame(_) => continue,
            };
            if client_sink.send(message).await.is_err() {
                break;
            }
        }
        let _ = client_sink.close().await;
    };

    tokio::select! {
        () = to_upstream => {}
        () = to_client => {}
    }
}

fn remove_hop_by_hop(headers: &mut HeaderMap) {
    for name in [header::CONNECTION, header::TE, header::TRAILER, header::TRANSFER_ENCODING, header::UPGRADE] {
        headers.remove(name);
    }
    headers.remove("keep-alive");
    headers.remove("proxy-connection");
}

/// A page for the phone while the app can't answer, which reloads until it can.
fn waiting_page(status: StatusCode, title: &str, detail: &str) -> Response {
    let detail = if detail.is_empty() { String::new() } else { format!("<pre>{}</pre>", escape(detail)) };
    let page = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="refresh" content="3"><title>{title}</title>
<style>body{{margin:0;padding:20px;background:#111110;color:#ededec;font:14px/1.5 system-ui,sans-serif}}h1{{font-size:18px;margin:0 0 4px;color:#f85149}}p{{margin:0 0 14px;color:#9a9a95}}pre{{white-space:pre-wrap;word-break:break-word;font:12px/1.45 ui-monospace,monospace;background:#1b1b18;border:1px solid #2c2c28;border-radius:8px;padding:12px}}</style></head>
<body><h1>{title}</h1><p>Fix it and save: this page reloads once the app is back. The dev console on your computer shows more.</p>{detail}</body></html>"#
    );
    (status, Html(page)).into_response()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Server-sent events, from chunks that split them anywhere.
#[derive(Default)]
struct SseReader {
    buffer: String,
}

impl SseReader {
    /// The data of each event `chunk` completes.
    fn push(&mut self, chunk: &str) -> Vec<String> {
        self.buffer.push_str(&chunk.replace("\r\n", "\n"));
        let mut events = Vec::new();
        while let Some(end) = self.buffer.find("\n\n") {
            let event: String = self.buffer.drain(..end + 2).collect();
            let data: Vec<&str> = event
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(|data| data.strip_prefix(' ').unwrap_or(data))
                .collect();
            if !data.is_empty() {
                events.push(data.join("\n"));
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use axum::response::sse::Sse;

    use super::*;

    #[test]
    fn events_are_read_however_they_arrive() {
        let mut reader = SseReader::default();
        assert!(reader.push("data: {\"a\"").is_empty());
        assert_eq!(
            reader.push(":1}\n\n: keep-alive\n\ndata: two\r\n\r\ndata"),
            vec!["{\"a\":1}".to_owned(), "two".to_owned()]
        );
        assert_eq!(reader.push(": three\n\n"), vec!["three".to_owned()]);
    }

    #[test]
    fn only_the_phones_own_connection_and_files_skip_the_token_here() {
        assert!(is_checked_by_the_app("/_native/dev"));
        assert!(is_checked_by_the_app("/_native/dev/files"));
        assert!(is_checked_by_the_app("/_native/dev/files/ticket/photo.jpg"));
        for path in
            ["/", "/_native/dev/other", "/_native/dev/files/ticket", "/_native/dev/files/a/b/c", "/_native/devx"]
        {
            assert!(!is_checked_by_the_app(path), "{path}");
        }
    }

    /// The app stands in for a Laravel app behind `laranative dev`: a page, the phone's
    /// WebSocket, and its feed of entries.
    async fn serve_app(listener: tokio::net::TcpListener) {
        use axum::response::sse::Event;

        async fn socket(
            upgrade: WebSocketUpgrade,
            axum::extract::RawQuery(query): axum::extract::RawQuery,
        ) -> Response {
            if query.as_deref() != Some("token=secret") {
                return (StatusCode::FORBIDDEN, "That code is from another dev server.").into_response();
            }
            upgrade.on_upgrade(|mut socket| async move {
                while let Some(Ok(AxumMessage::Text(text))) = socket.recv().await {
                    let _ = socket.send(AxumMessage::Text(format!("app got {}", text.as_str()).into())).await;
                }
            })
        }
        let feed = || async {
            let entry = Entry {
                id: 7,
                at: 1,
                kind: EntryKind::Phone { connected: true, device: "Test phone".into(), ready: true },
            };
            let events = futures_util::stream::iter([Ok::<_, Infallible>(
                Event::default().data(serde_json::to_string(&entry).unwrap()),
            )])
            .chain(futures_util::stream::pending());
            Sse::new(events)
        };
        let app = axum::Router::new()
            .route("/hello", get(|| async { "hi from the app" }))
            .route("/_native/dev", get(socket))
            .route("/_laranative/stream", get(feed));
        axum::serve(listener, app).await.unwrap();
    }

    async fn http(address: SocketAddr, request: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        stream.write_all(request.replace("{address}", &address.to_string()).as_bytes()).await.unwrap();
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut response)).await.unwrap().unwrap();
        String::from_utf8_lossy(&response).into_owned()
    }

    async fn get_path(address: SocketAddr, path: &str) -> String {
        http(address, &format!("GET {path} HTTP/1.1\r\nHost: {{address}}\r\nConnection: close\r\n\r\n")).await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn requests_wait_for_the_app_and_the_console_outlives_it() {
        // The app's address, before it's listening: it's still building...
        let app = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let link = ConnectLink::new("http://preview.test:8000".parse().unwrap(), "secret");
        let feed = Arc::new(Feed::default());
        let devices = Arc::new(Devices::new(None, None, None, Arc::clone(&feed)));
        let host = Host::new(link, app, None, devices, feed);
        let console = console(&host).await.unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let usb = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let usb_address = usb.local_addr().unwrap();
        tokio::spawn(Arc::clone(&host).serve(console, vec![listener], Some(usb), None, std::future::pending()));
        tokio::spawn(Arc::clone(&host).follow_app());
        host.building("src/main.rs changed");

        // A page asked for while the app builds waits for it...
        let page = tokio::spawn(async move { get_path(address, "/hello").await });
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!page.is_finished());
        tokio::spawn(serve_app(tokio::net::TcpListener::bind(app).await.unwrap()));
        let page = page.await.unwrap();
        assert!(page.starts_with("HTTP/1.1 200") && page.ends_with("hi from the app"), "{page}");

        // ...the phone's WebSocket goes through, token and all...
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://{address}/_native/dev?token=secret")).await.unwrap();
        socket.send(WireMessage::text("hello")).await.unwrap();
        let answer = socket.next().await.unwrap().unwrap();
        assert_eq!(answer.into_text().unwrap().as_str(), "app got hello");
        assert!(tokio_tungstenite::connect_async(format!("ws://{address}/_native/dev?token=wrong")).await.is_err());

        // ...the console has the app's entries and its own, and the phone the app reported...
        let console = get_path(address, "/_laranative").await;
        assert!(console.starts_with("HTTP/1.1 200") && console.contains("LaraNative dev console"), "{console}");
        assert!(console.contains(r#""phone":"Test phone""#) && console.contains(r#""state":"running""#), "{console}");
        // ...with its scripts and styles, from its own build...
        let script = console.split(r#"src="/_laranative/build/"#).nth(1).and_then(|rest| rest.split('"').next());
        let script = get_path(address, &format!("/_laranative/build/{}", script.unwrap_or_default())).await;
        assert!(script.starts_with("HTTP/1.1 200"), "{script}");
        let entries: Vec<String> =
            host.feed.recent().iter().map(|entry| serde_json::to_string(entry).unwrap()).collect();
        assert!(entries[0].contains(r#""state":"building","message":"src/main.rs changed""#), "{entries:?}");
        assert!(entries.iter().any(|entry| entry.contains(r#""state":"running""#)), "{entries:?}");
        assert!(entries.iter().any(|entry| entry.contains(r#""device":"Test phone""#)), "{entries:?}");

        // ...the app's own `/_laranative` isn't reachable through here, and actions need the
        // console's page...
        assert!(get_path(address, "/_laranative/anything").await.starts_with("HTTP/1.1 404"));
        let action = http(address, "POST /_laranative/devices/emulator-5554/back HTTP/1.1\r\nHost: {address}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
        assert!(action.starts_with("HTTP/1.1 403"), "{action}");
        let elsewhere =
            http(address, "GET /_laranative HTTP/1.1\r\nHost: rebound.example:8000\r\nConnection: close\r\n\r\n").await;
        assert!(elsewhere.starts_with("HTTP/1.1 403"), "{elsewhere}");

        // ...anyone else gets nothing of the app, nor what's still building, without the token:
        // another device on the network, a web page reaching this computer by another name...
        let elsewhere = |path: &str, extra: &str| {
            format!("GET {path} HTTP/1.1\r\nHost: 192.168.1.20:8000\r\n{extra}Connection: close\r\n\r\n")
        };
        let refused = http(address, &elsewhere("/hello", "")).await;
        assert!(refused.starts_with("HTTP/1.1 403") && refused.contains("http://localhost:8000"), "{refused}");
        assert!(
            http(address, &elsewhere("/hello", "Cookie: laranative_dev_session=secret\r\n"))
                .await
                .starts_with("HTTP/1.1 403")
        );
        assert!(
            http(address, &elsewhere("/hello", "X-LaraNative-Dev-Token: wrong\r\n")).await.starts_with("HTTP/1.1 403")
        );
        // ...but with the token, or LaraNative Dev's session, it's the app...
        let with_token = http(address, &elsewhere("/hello", "X-LaraNative-Dev-Token: secret\r\n")).await;
        assert!(with_token.ends_with("hi from the app"), "{with_token}");
        let session = laranative_dev_protocol::session("secret");
        let cookie = format!("Cookie: theme=dark; {SESSION_COOKIE}={session}\r\n");
        assert!(http(address, &elsewhere("/hello", &cookie)).await.ends_with("hi from the app"));
        // ...and the files in its `public` folder are anyone's, as on its server, for the phone's
        // media players, which don't carry the session: but nothing else, not `hot`, nor dotfiles...
        let public = tempfile::tempdir().unwrap();
        std::fs::write(public.path().join("video.mp4"), "mp4").unwrap();
        std::fs::write(public.path().join("hot"), "http://127.0.0.1:5173").unwrap();
        std::fs::write(public.path().join(".env"), "SECRET=1").unwrap();
        host.set_public(public.path());
        // (The test's app answers `/hello` alone: a request that reaches it gets its 404.)
        let video = http(address, &elsewhere("/video.mp4", "")).await;
        assert!(!video.starts_with("HTTP/1.1 403") && !video.contains("LaraNative dev server"), "{video}");
        for refused in ["/hot", "/.env", "/missing.mp4", "/%2e%2e/Cargo.toml", "/"] {
            assert!(http(address, &elsewhere(refused, "")).await.starts_with("HTTP/1.1 403"), "{refused}");
        }
        let posted =
            "POST /video.mp4 HTTP/1.1\r\nHost: 192.168.1.20:8000\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        assert!(http(address, posted).await.starts_with("HTTP/1.1 403"));
        // ...which the session link gives LaraNative Dev's webview, sending it on to the app's page,
        // and only to a page of the dev server's...
        let given = get_path(address, "/_laranative/session?token=secret&to=/hello%3Fa%3D1").await;
        assert!(given.starts_with("HTTP/1.1 303") && given.contains("location: /hello?a=1"), "{given}");
        assert!(
            given.contains(&format!("set-cookie: {SESSION_COOKIE}={session}; Path=/; HttpOnly; SameSite=Lax")),
            "{given}"
        );
        assert!(get_path(address, "/_laranative/session?token=wrong&to=/").await.starts_with("HTTP/1.1 403"));
        let away = get_path(address, "/_laranative/session?token=secret&to=//evil.example/").await;
        assert!(away.contains("location: /\r\n"), "{away}");

        // ...a phone through USB reaches the app with its session, and the dev server proves itself
        // to it, but the console doesn't answer it, though it comes from this computer's loopback...
        assert!(get_path(usb_address, "/hello").await.starts_with("HTTP/1.1 403"));
        let through_usb = http(
            usb_address,
            &format!("GET /hello HTTP/1.1\r\nHost: 127.0.0.1:8000\r\n{cookie}Connection: close\r\n\r\n"),
        )
        .await;
        assert!(through_usb.starts_with("HTTP/1.1 200") && through_usb.ends_with("hi from the app"), "{through_usb}");
        for path in ["/_laranative", "/_laranative/stream", "/_laranative/build/manifest.json"] {
            let refused = get_path(usb_address, path).await;
            assert!(refused.starts_with("HTTP/1.1 403"), "{path}: {refused}");
        }
        let proof = get_path(usb_address, "/_laranative/usb?nonce=0123456789abcdef").await;
        let proof = proof.split("\r\n\r\n").nth(1).unwrap_or_default();
        assert!(laranative_dev_protocol::is_usb_proof("secret", "0123456789abcdef", proof), "{proof}");
        assert!(get_path(usb_address, "/_laranative/usb?nonce=short").await.starts_with("HTTP/1.1 400"));
        // ...and only through USB, so nobody on the network can collect proofs...
        assert!(get_path(address, "/_laranative/usb?nonce=0123456789abcdef").await.starts_with("HTTP/1.1 404"));

        // ...LaraNative Dev reports its page's console, with the token...
        let lines = r#"[{"level":"error","message":"Uncaught TypeError: x is null","stack":"at app.js:1"}]"#;
        let post = |token: &str| {
            format!(
                "POST /_laranative/console?token={token}&device=Pixel%208 HTTP/1.1\r\nHost: {{address}}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{lines}",
                lines.len()
            )
        };
        assert!(http(address, &post("wrong")).await.starts_with("HTTP/1.1 403"));
        assert!(http(address, &post("secret")).await.starts_with("HTTP/1.1 204"));
        // ...or, as its webview does now, with the session, which a page elsewhere can't send...
        let with_session = |cookie: &str| {
            format!(
                "POST /_laranative/console?device=Pixel%208 HTTP/1.1\r\nHost: {{address}}\r\n{cookie}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{lines}",
                lines.len()
            )
        };
        assert!(http(address, &with_session("")).await.starts_with("HTTP/1.1 403"));
        assert!(http(address, &with_session(&cookie)).await.starts_with("HTTP/1.1 204"));
        let console = serde_json::to_string(&host.feed.recent().last().unwrap().kind).unwrap();
        assert!(
            console.contains(r#""message":"Uncaught TypeError: x is null""#)
                && console.contains(r#""device":"Pixel 8""#),
            "{console}"
        );

        // ...and when the app doesn't build, pages say why, and so does the status phones ask for,
        // but only to this computer and phones with the token...
        host.failed("error[E0308]: mismatched types <String>".to_owned());
        let failed = get_path(address, "/hello").await;
        assert!(
            failed.starts_with("HTTP/1.1 503") && failed.contains("error[E0308]: mismatched types &lt;String&gt;"),
            "{failed}"
        );
        let status = get_path(address, "/_laranative/status").await;
        assert!(status.contains(r#""state":"failed""#) && status.contains("mismatched types"), "{status}");
        for request in [elsewhere("/hello", ""), elsewhere("/_laranative/status", "")] {
            let answer = http(address, &request).await;
            assert!(!answer.contains("mismatched types"), "{answer}");
        }
        assert!(http(address, &elsewhere("/_laranative/status", "")).await.contains(r#""state":"failed""#));
        let phone = http(address, &elsewhere("/_laranative/status", "X-LaraNative-Dev-Token: secret\r\n")).await;
        assert!(phone.contains("mismatched types"), "{phone}");
        host.building("src/lib.rs changed");
        let status = get_path(address, "/_laranative/status").await;
        // Key order depends on serde_json's features, which other crates in a build can change...
        assert!(
            status.contains(r#""state":"building""#) && status.contains(r#""message":"src/lib.rs changed""#),
            "{status}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn vite_answers_through_the_dev_server_without_its_own_address() {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;

        // Vite, as this computer's loopback has it: a module that names Vite's own address, and
        // hot reload, which only answers its own protocol...
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let vite_address = listener.local_addr().unwrap();
        let origin = format!("http://{vite_address}");
        let module = format!("import '{origin}/@vite/client';\nexport default '{origin}/resources/images/logo.png';");
        let vite = axum::Router::new()
            .route(
                "/resources/js/app.ts",
                get(move || {
                    let module = module.clone();
                    async move { ([(header::CONTENT_TYPE, "text/javascript")], module) }
                }),
            )
            .fallback(|uri: axum::http::Uri| async move { format!("vite has {}", uri.path()) })
            .route(
                "/",
                get(|upgrade: WebSocketUpgrade| async move {
                    upgrade.protocols(["vite-hmr"]).on_upgrade(|mut socket| async move {
                        let _ = socket.send(AxumMessage::Text(r#"{"type":"connected"}"#.into())).await;
                    })
                }),
            );
        tokio::spawn(async move { axum::serve(listener, vite).await.unwrap() });

        // ...and the app, which never starts: Vite answers anyway.
        let app = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let feed = Arc::new(Feed::default());
        let devices = Arc::new(Devices::new(None, None, None, Arc::clone(&feed)));
        let link = ConnectLink::new("http://preview.test:8000".parse().unwrap(), "secret");
        let host = Host::new(link, app, None, devices, feed);
        host.set_vite(Some(Vite { address: vite_address, origin: origin.clone() }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(Arc::clone(&host).serve(axum::Router::new(), vec![listener], None, None, std::future::pending()));

        let module = get_path(address, "/resources/js/app.ts").await;
        assert!(module.starts_with("HTTP/1.1 200"), "{module}");
        assert!(
            module.contains("import '/@vite/client'") && module.contains("'/resources/images/logo.png'"),
            "{module}"
        );
        assert!(!module.contains(&origin), "{module}");
        // A module Vite names by where it is on this computer, as its hot reload does, is Vite's...
        let project = tempfile::Builder::new().prefix("Vite project ").tempdir().unwrap();
        std::fs::create_dir_all(project.path().join("public")).unwrap();
        host.set_public(&project.path().join("public"));
        let root = project.path().canonicalize().unwrap();
        let module_url = url::Url::from_file_path(root.join("resources/js/pages/Notes.vue")).unwrap();
        let page = module_url.path();
        assert!(page.contains("/Vite%20project%20"), "{page}");
        let answer = get_path(address, page).await;
        assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with(&format!("vite has {page}")), "{answer}");
        let elsewhere = format!("GET {page} HTTP/1.1\r\nHost: 192.168.1.20:8000\r\nConnection: close\r\n\r\n");
        assert!(http(address, &elsewhere).await.starts_with("HTTP/1.1 403"));
        // Nobody else gets the frontend's source, nor its hot reload, without the token...
        let elsewhere = "GET /resources/js/app.ts HTTP/1.1\r\nHost: 192.168.1.20:8000\r\nConnection: close\r\n\r\n";
        assert!(http(address, elsewhere).await.starts_with("HTTP/1.1 403"));
        let mut refused = format!("ws://{address}/?token=vite").into_client_request().unwrap();
        refused.headers_mut().insert(header::SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static("vite-hmr"));
        refused.headers_mut().insert(header::HOST, HeaderValue::from_static("192.168.1.20:8000"));
        assert!(tokio_tungstenite::connect_async(refused).await.is_err());

        // ...but the page's hot reload connects through, in Vite's own protocol.
        let mut request = format!("ws://{address}/?token=vite").into_client_request().unwrap();
        request.headers_mut().insert(header::SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static("vite-hmr"));
        let (mut socket, answer) = tokio_tungstenite::connect_async(request).await.unwrap();
        assert_eq!(answer.headers()[header::SEC_WEBSOCKET_PROTOCOL], "vite-hmr");
        let first = tokio::time::timeout(Duration::from_secs(5), socket.next()).await.unwrap().unwrap().unwrap();
        assert!(first.into_text().unwrap().contains("connected"));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn the_console_lists_a_booted_simulator_and_shows_its_screen() {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;

        use super::super::simulators::{fake_jpeg, fake_simctl};

        let dir = tempfile::tempdir().unwrap();
        let simctl = fake_simctl(dir.path());
        std::fs::write(dir.path().join("frame.jpg"), fake_jpeg(1206, 2622, 1)).unwrap();
        let feed = Arc::new(Feed::default());
        let devices = Arc::new(Devices::new(None, None, None, Arc::clone(&feed)).with_simulators(Some(simctl)));
        devices.poll_simulators().await;
        let app = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let link = ConnectLink::new("http://preview.test:8000".parse().unwrap(), "secret");
        let host = Host::new(link, app, None, Arc::clone(&devices), feed);
        let console = console(&host).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(Arc::clone(&host).serve(console, vec![listener], None, None, std::future::pending()));

        // The console lists it, beside the devices `adb` sees...
        let page = get_path(address, "/_laranative").await;
        assert!(page.contains(r#""xcode":true"#), "{page}");
        assert!(
            page.contains(r#""udid":"CEEA2F56-2D56-4C00-9804-CC452CC9844F","name":"iPhone 17","runtime":"iOS 26.5""#),
            "{page}"
        );

        // ...shows its screen to the console's own page, as JPEGs it can't tap on...
        let screen = |udid: &str, origin: &str| {
            let mut request = format!("ws://{address}/_laranative/screen/{udid}").into_client_request().unwrap();
            request.headers_mut().insert(header::ORIGIN, HeaderValue::from_str(origin).unwrap());
            request
        };
        let udid = "CEEA2F56-2D56-4C00-9804-CC452CC9844F";
        let (mut socket, _) =
            tokio_tungstenite::connect_async(screen(udid, &format!("http://{address}"))).await.unwrap();
        let mut next =
            async || tokio::time::timeout(Duration::from_secs(10), socket.next()).await.unwrap().unwrap().unwrap();
        let size: Value = serde_json::from_str(next().await.into_text().unwrap().as_str()).unwrap();
        assert_eq!((&size["format"], &size["input"], &size["width"]), (&json!("jpeg"), &json!(false), &json!(1206)));
        assert_eq!(next().await.into_data().to_vec(), fake_jpeg(1206, 2622, 1));

        // ...but not to another site's page, nor a simulator that isn't booted...
        let elsewhere = tokio_tungstenite::connect_async(screen(udid, "https://evil.example")).await;
        assert!(elsewhere.is_err());
        let missing = tokio_tungstenite::connect_async(screen("0000-gone", &format!("http://{address}"))).await;
        assert!(missing.is_err());

        // ...and its buttons are the Simulator app's.
        let pressed = host.devices.act(udid, "back", &host.link, None).await.unwrap_err();
        assert!(pressed.contains("Simulator app"), "{pressed}");
    }

    #[test]
    fn actions_need_the_consoles_own_origin() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("localhost:8000"));
        assert!(from_the_console(&headers).is_err());
        headers.insert(header::ORIGIN, HeaderValue::from_static("https://evil.example"));
        assert!(from_the_console(&headers).is_err());
        assert!(!may_inspect(&headers));
        headers.insert(header::ORIGIN, HeaderValue::from_static("http://localhost:8000"));
        assert!(from_the_console(&headers).is_ok());
        assert!(may_inspect(&headers));
        headers.insert(header::ORIGIN, HeaderValue::from_static("https://chrome-devtools-frontend.appspot.com"));
        assert!(may_inspect(&headers));
    }
}
