//! Run the application on this computer, for a phone running the dev client.
//!
//! The phone scans the QR code this prints, loads the application from this computer, and runs
//! the native functions the application calls. Edit, restart the server (or let a watcher restart
//! it), and the phone reconnects and reloads.
//!
//! Everything the app does is recorded for LaraNative Dev's inspector on the phone, and for
//! `laranative dev`, which shows it in the dev console.
//!
//! Only this computer, asking for `localhost`, and phones with the token get the app: LaraNative
//! Dev's webview has a session cookie for it, from [`SESSION_PATH`].
//!
//! `laranative dev` runs this server behind its own: it sets `LARANATIVE_DEV_LISTEN` to a private
//! address, and `LARANATIVE_DEV_URL` and `LARANATIVE_DEV_TOKEN` to the address and token phones use.
//!
//! ```no_run
//! fn main() -> std::process::ExitCode {
//!     laranative_runtime::dev::run(app::configure(), concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
//! }
//! # mod app { pub fn configure() -> laravel::foundation::ApplicationBuilder { laravel::Application::configure() } }
//! ```

mod console;
mod files;
mod telemetry;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use laranative_dev_protocol::{
    CallError, ConnectLink, EntryKind, FILES_PATH, PATH, SESSION_COOKIE, SESSION_PATH, TOKEN_HEADER, ToHost, ToPhone,
    VERSION,
};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use url::Url;

use crate::Error;
use crate::backend::{Backend, Framework, Mode, Setup};
use crate::browser::Browser;
use crate::cookies::CookieJar;
pub use telemetry::LogLayer;
use telemetry::Telemetry;

const DEFAULT_PORT: u16 = 8000;
/// How long a call may take: some wait for the owner, such as a biometric prompt or a scan.
const CALL_TIMEOUT: Duration = Duration::from_secs(300);
/// The largest request body a page may send the app, such as a form with files.
const MAX_BODY: usize = 64 * 1024 * 1024;

/// The dev server's `main`, in an app's `native/src/bin/dev.rs`:
///
/// ```ignore
/// laranative_runtime::dev_main!(app::configure());
/// ```
#[macro_export]
macro_rules! dev_main {
    ($framework:expr) => {
        fn main() -> std::process::ExitCode {
            $crate::dev::run($framework, $crate::dev::app_dir(env!("CARGO_MANIFEST_DIR")))
        }
    };
}

/// The Laravel app's directory, for a dev server whose crate is at `crate_dir`: the current one
/// when it's the app, as `laranative dev` runs it there, or else the one above the crate. The
/// fallback is fixed at compile time, and Cargo doesn't rebuild when the project moves, so the
/// current directory comes first.
pub fn app_dir(crate_dir: &str) -> std::path::PathBuf {
    let current = std::env::current_dir().unwrap_or_default();
    if current.join("native/Cargo.toml").is_file() {
        return current;
    }
    Path::new(crate_dir).join("..")
}

/// Serve the application from `base_path` on this computer's network, and print the QR code a
/// phone scans to connect. Reads `.env` in `base_path`, and `LARANATIVE_DEV_PORT` (default 8000).
pub fn run(framework: impl Framework, base_path: impl AsRef<Path>) -> ExitCode {
    if let Err(error) = std::env::set_current_dir(base_path.as_ref()) {
        eprintln!("Can't use `{}` as the application's directory: {error}", base_path.as_ref().display());
        return ExitCode::FAILURE;
    }

    #[cfg(feature = "laravel-rust")]
    export_env();

    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Can't start the async runtime: {error}");
            return ExitCode::FAILURE;
        }
    };

    match runtime.block_on(serve_from_env(framework)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Put the project's `.env` in the process's environment, for libraries that read it there, as
/// Laravel does when it runs the application itself. One that can't be read is Laravel's to say, as
/// it starts. (A Laravel Go app does this for itself.)
#[cfg(feature = "laravel-rust")]
fn export_env() {
    use laravel_core::config::dotenv;

    if let Ok(Some(vars)) = dotenv::read(Path::new(".env")) {
        // SAFETY: `run` is the dev server's `main`, and has started no other thread yet...
        unsafe { dotenv::export(&vars) };
    }
}

async fn serve_from_env(framework: impl Framework) -> Result<(), Error> {
    if let Ok(listen) = std::env::var("LARANATIVE_DEV_LISTEN") {
        return serve_behind_dev_tools(framework, &listen).await;
    }

    let port = std::env::var("LARANATIVE_DEV_PORT").ok().and_then(|port| port.parse().ok()).unwrap_or(DEFAULT_PORT);
    // This computer's network address, for phones, and its loopback, for this computer: not every
    // address it has, such as a VPN's or a container network's...
    let ip = laranative_dev_protocol::lan_ip().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let mut listeners: Vec<tokio::net::TcpListener> = Vec::new();
    for address in [ip, IpAddr::V4(Ipv4Addr::LOCALHOST)] {
        if listeners.iter().any(|listener| listener.local_addr().is_ok_and(|bound| bound.ip() == address)) {
            continue;
        }
        let listener = tokio::net::TcpListener::bind((address, port)).await.map_err(|error| {
            Error::Startup(format!("can't listen on {address}:{port}: {error}. Set LARANATIVE_DEV_PORT to use another"))
        })?;
        listeners.push(listener);
    }

    let url = Url::parse(&format!("http://{ip}:{port}")).map_err(|error| Error::Origin(error.to_string()))?;
    let token = token()?;

    let server = DevServer::start(framework, ConnectLink::new(url, token)).await?;

    print_connect_code(&server.link);
    server.serve_on(listeners, ctrl_c()).await.map_err(|error| Error::Startup(error.to_string()))
}

/// Serve on the private address `listen`, for `laranative dev` to pass requests to. It shows the
/// QR code and the dev console, and keeps both up while this restarts.
async fn serve_behind_dev_tools(framework: impl Framework, listen: &str) -> Result<(), Error> {
    let required =
        |name: &str| std::env::var(name).map_err(|_| Error::Startup(format!("`laranative dev` didn't set {name}")));
    let url = Url::parse(&required("LARANATIVE_DEV_URL")?).map_err(|error| Error::Origin(error.to_string()))?;
    let token = required("LARANATIVE_DEV_TOKEN")?;

    // `laranative dev` holds this process's stdin open: when it's gone, however it went, so is
    // this...
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });

    let server = DevServer::start(framework, ConnectLink::new(url, token)).await?;

    // Listening only once the app has booted tells `laranative dev` it's ready...
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|error| Error::Startup(format!("can't listen on {listen}: {error}")))?;
    server.serve(listener, ctrl_c()).await.map_err(|error| Error::Startup(error.to_string()))
}

async fn ctrl_c() {
    let _ = tokio::signal::ctrl_c().await;
}

/// The application, booted and waiting for a phone.
pub struct DevServer {
    backend: Arc<dyn Backend>,
    browser: Arc<Browser>,
    phone: Arc<Phone>,
    link: ConnectLink,
    telemetry: Arc<Telemetry>,
}

impl DevServer {
    /// Start the application with `framework`, from the current directory (its migrations run,
    /// its queue too, as they would on the phone), and send its native calls to whichever phone
    /// connects with `link`'s token.
    ///
    /// # Errors
    ///
    /// Returns an error when the application can't be built or booted, or a migration fails.
    pub async fn start(framework: impl Framework, link: ConnectLink) -> Result<Self, Error> {
        let telemetry = Arc::new(Telemetry::default());

        // The app's directory, which `run` made current: files named in calls are under it...
        let app_dir = std::env::current_dir().unwrap_or_default();
        let setup = Setup {
            base_path: app_dir.clone(),
            origin: link.url.as_str().trim_end_matches('/').to_owned(),
            mode: Mode::Dev { logs: LogLayer(Arc::clone(&telemetry)) },
            env: Vec::new(),
        };
        let backend = framework.start(setup).await?;

        let files = Arc::new(files::Files::new(app_dir.clone(), &link.url));
        let phone = Arc::new(Phone::new(Arc::clone(&telemetry), Arc::clone(&files)));
        backend.connect(Arc::new(RemoteBridge(Arc::clone(&phone))));

        // Pages and native screens go through the browser the phone's app has, with its cookies kept
        // here, so the app behaves as it will on the phone...
        let origin = link.url.as_str().trim_end_matches('/').to_owned();
        let host = http::HeaderValue::from_str(&link.url[url::Position::BeforeHost..url::Position::AfterPort])
            .map_err(|error| Error::Origin(error.to_string()))?;
        let cookies = laranative_dev_protocol::dev_dir(&app_dir)
            .map(|dir| CookieJar::persistent(dir.join(laranative_dev_protocol::COOKIES_FILE)))
            .unwrap_or_default();
        let browser = Arc::new(Browser::new(Arc::clone(&backend), origin, host, cookies).over_http());

        Ok(Self { backend, browser, phone, link, telemetry })
    }

    /// What the QR code holds.
    pub fn link(&self) -> &ConnectLink {
        &self.link
    }

    /// Serve the application and the phone's WebSocket until `shutdown` completes.
    ///
    /// # Errors
    ///
    /// Returns an error when serving fails.
    pub async fn serve(
        self,
        listener: tokio::net::TcpListener,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        self.serve_on(vec![listener], shutdown).await
    }

    /// [`serve`](Self::serve) on each of `listeners`, until `shutdown` completes.
    ///
    /// # Errors
    ///
    /// Returns an error when serving fails.
    pub async fn serve_on(
        self,
        listeners: Vec<tokio::net::TcpListener>,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        use futures_util::FutureExt as _;

        let console = console::Console { telemetry: Arc::clone(&self.telemetry), phone: Arc::clone(&self.phone) };
        let browser = Arc::clone(&self.browser);
        let token: Arc<str> = Arc::from(self.link.token.as_str());
        let (session_token, app_token) = (Arc::clone(&token), Arc::clone(&token));
        let hub = Hub {
            backend: Arc::clone(&self.backend),
            browser: Arc::clone(&self.browser),
            files: Arc::clone(&self.phone.files),
            phone: self.phone,
            token,
            telemetry: Arc::clone(&self.telemetry),
        };
        let router = axum::Router::new()
            .route(
                SESSION_PATH,
                axum::routing::get(move |query: Query<HashMap<String, String>>| async move {
                    session(&session_token, &query)
                }),
            )
            .route(PATH, axum::routing::get(connect))
            .route(FILES_PATH, axum::routing::post(receive_file).layer(axum::extract::DefaultBodyLimit::disable()))
            .route(&format!("{FILES_PATH}/{{id}}/{{name}}"), axum::routing::get(send_file))
            .with_state(hub)
            .merge(console::router(console))
            .fallback(move |ConnectInfo(peer): ConnectInfo<SocketAddr>, request: axum::extract::Request| {
                let (browser, token) = (Arc::clone(&browser), Arc::clone(&app_token));
                async move {
                    // Anyone else on the network would use the app as the phone's signed-in owner...
                    if !admits(&token, peer, request.headers()) {
                        return not_yours();
                    }
                    through(&browser, request).await
                }
            })
            .layer(axum::middleware::from_fn_with_state(self.telemetry, telemetry::record_requests));

        let shutdown = shutdown.shared();
        let served = listeners.into_iter().map(|listener| {
            axum::serve(listener, router.clone().into_make_service_with_connect_info::<SocketAddr>())
                .with_graceful_shutdown(shutdown.clone())
                .into_future()
        });
        futures_util::future::try_join_all(served).await.map(|_| ())
    }
}

/// Whether a request may use the app: from this computer, by its local name (so not a web page
/// that reached it through a DNS name it controls), or with the token, as LaraNative Dev's
/// session cookie or the token header. Behind `laranative dev`, which checks the same first, its
/// requests arrive from this computer with the phone's `Host` and cookies.
fn admits(token: &str, peer: SocketAddr, headers: &http::HeaderMap) -> bool {
    let local = peer.ip().is_loopback()
        && headers
            .get(http::header::HOST)
            .and_then(|host| host.to_str().ok())
            .is_some_and(laranative_dev_protocol::is_local_host);
    local
        || laranative_dev_protocol::has_token(
            token,
            headers.get(TOKEN_HEADER).and_then(|value| value.to_str().ok()),
            headers.get_all(http::header::COOKIE).iter().filter_map(|value| value.to_str().ok()),
        )
}

fn not_yours() -> Response {
    (
        http::StatusCode::FORBIDDEN,
        [(http::header::CACHE_CONTROL, "no-store")],
        "This is a LaraNative dev server, and this device reaches it. It shows the app in LaraNative Dev, connected with its code, and on the computer running it, at http://localhost.",
    )
        .into_response()
}

/// Give LaraNative Dev's webview the dev server's session, as a cookie, and send it on to the page
/// it opens: see [`SESSION_PATH`].
fn session(token: &str, query: &HashMap<String, String>) -> Response {
    let offered = query.get("token").map(String::as_str).unwrap_or_default();
    if !laranative_dev_protocol::is_token(token, offered) {
        return (http::StatusCode::FORBIDDEN, "That code is from another dev server. Scan this one's code.")
            .into_response();
    }
    // Only a page of this dev server's, so the link can't send the webview anywhere else...
    let to = query
        .get("to")
        .map(String::as_str)
        .filter(|to| to.starts_with('/') && !to.starts_with("//") && !to.contains('\\'))
        .and_then(|to| http::HeaderValue::from_str(to).ok())
        .unwrap_or(http::HeaderValue::from_static("/"));
    let cookie =
        format!("{SESSION_COOKIE}={}; Path=/; HttpOnly; SameSite=Lax", laranative_dev_protocol::session(token));
    let Ok(cookie) = http::HeaderValue::from_str(&cookie) else {
        return http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    (
        http::StatusCode::SEE_OTHER,
        [
            (http::header::LOCATION, to),
            (http::header::SET_COOKIE, cookie),
            (http::header::CACHE_CONTROL, http::HeaderValue::from_static("no-store")),
            (http::header::REFERRER_POLICY, http::HeaderValue::from_static("no-referrer")),
        ],
    )
        .into_response()
}

/// The app's answer to a request, through the browser: as it comes for a request that asks for
/// a stream, such as an EventSource's, and whole otherwise.
async fn through(browser: &Browser, request: axum::extract::Request) -> Response {
    use futures_util::StreamExt as _;

    let (mut parts, body) = request.into_parts();
    // The token was for the dev server, not the app...
    parts.headers.remove(TOKEN_HEADER);
    let body = match axum::body::to_bytes(body, MAX_BODY).await {
        Ok(body) => body,
        Err(_) => {
            let message = format!("The request is larger than the dev server takes ({} MB).", MAX_BODY / 1024 / 1024);
            return (http::StatusCode::PAYLOAD_TOO_LARGE, message).into_response();
        }
    };
    let streams = parts.headers.contains_key("x-laranative-stream")
        || parts
            .headers
            .get(http::header::ACCEPT)
            .and_then(|accept| accept.to_str().ok())
            .is_some_and(|accept| accept.contains("text/event-stream"));
    let request = http::Request::from_parts(parts, body);
    if streams {
        let response = browser.stream(request).await;
        return response.map(|body| axum::body::Body::from_stream(body.map(Ok::<_, std::convert::Infallible>)));
    }
    browser.handle(request).await.map(axum::body::Body::from)
}

#[derive(Clone)]
struct Hub {
    backend: Arc<dyn Backend>,
    browser: Arc<Browser>,
    phone: Arc<Phone>,
    files: Arc<files::Files>,
    token: Arc<str>,
    telemetry: Arc<Telemetry>,
}

/// A file from the phone that an event or result names, such as a photo just taken: kept in the
/// app's storage, and answered with its path here.
async fn receive_file(
    Query(query): Query<HashMap<String, String>>,
    State(hub): State<Hub>,
    body: axum::body::Body,
) -> Response {
    if !laranative_dev_protocol::is_token(&hub.token, query.get("token").map(String::as_str).unwrap_or_default()) {
        return (http::StatusCode::FORBIDDEN, "That's not this dev server's token.").into_response();
    }
    let name = query.get("name").map_or("file", String::as_str);
    match hub.files.receive(name, body).await {
        Ok(path) => axum::Json(serde_json::json!({ "path": path })).into_response(),
        Err(refusal) => refusal.into_response(),
    }
}

/// A file of the app's that a call named, for the phone to download: once, as it streams.
async fn send_file(
    axum::extract::Path((id, _name)): axum::extract::Path<(String, String)>,
    State(hub): State<Hub>,
) -> Response {
    hub.files.send(&id).await
}

async fn connect(
    upgrade: WebSocketUpgrade,
    Query(query): Query<HashMap<String, String>>,
    State(hub): State<Hub>,
) -> Response {
    if !laranative_dev_protocol::is_token(&hub.token, query.get("token").map(String::as_str).unwrap_or_default()) {
        return (http::StatusCode::FORBIDDEN, "That code is from another dev server. Scan this one's code.")
            .into_response();
    }

    upgrade.on_upgrade(move |socket| hub.attach(socket))
}

impl Hub {
    async fn attach(self, socket: WebSocket) {
        let (mut sink, mut stream) = socket.split();
        let (sender, mut outgoing) = mpsc::unbounded_channel::<ToPhone>();
        let session = self.phone.connect(sender.clone());

        // The inspector on the phone starts with what happened lately, then follows along...
        let mut feed = self.telemetry.subscribe();
        let backlog = self.telemetry.recent(200);
        let forwarder = tokio::spawn(async move {
            for entry in backlog {
                if sender.send(ToPhone::Telemetry { entry }).is_err() {
                    return;
                }
            }
            loop {
                match feed.recv().await {
                    Ok(entry) => {
                        if sender.send(ToPhone::Telemetry { entry }).is_err() {
                            return;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                }
            }
        });

        let writer = tokio::spawn(async move {
            while let Some(message) = outgoing.recv().await {
                let Ok(text) = serde_json::to_string(&message) else { continue };
                if sink.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
        });

        while let Some(Ok(message)) = stream.next().await {
            let text = match message {
                Message::Text(text) => text,
                Message::Close(_) => break,
                _ => continue,
            };

            match serde_json::from_str::<ToHost>(&text) {
                Ok(ToHost::Hello { platform, device, protocol }) => {
                    println!("📱 {device} ({platform}) connected");
                    self.phone.name(session, &device);
                    if protocol != VERSION {
                        let older = if protocol < VERSION { "an older" } else { "a newer" };
                        let message = format!(
                            "LaraNative Dev on {device} is {older} version than this dev server (protocol {protocol}, here {VERSION}), so some of it may not work: install this one's, from \"Get the app\" in the dev console or Install LaraNative Dev under Devices."
                        );
                        println!("! {message}");
                        self.telemetry.record(EntryKind::Log {
                            level: "WARN".to_owned(),
                            target: "laranative::dev".to_owned(),
                            message,
                        });
                    }
                    self.telemetry.record(EntryKind::Phone { connected: true, device, ready: false });
                }
                Ok(ToHost::PreviewReady) => {
                    if let Some(device) = self.phone.preview_device(session) {
                        self.telemetry.record(EntryKind::Phone { connected: true, device, ready: true });
                    }
                }
                Ok(ToHost::Result { id, value, error }) => self.phone.resolve(id, value, error),
                Ok(ToHost::Event { event, payload }) => self.deliver(event, payload),
                Err(error) => tracing::warn!(%error, "the phone sent a message that couldn't be read"),
            }
        }

        let device = self.phone.device().unwrap_or_else(|| "The phone".to_owned());
        let disconnected = self.phone.disconnect(session);
        writer.abort();
        forwarder.abort();
        if disconnected {
            println!("📱 {device} disconnected");
            self.telemetry.record(EntryKind::Phone { connected: false, device, ready: false });
        }
    }

    /// The application's listeners first, then the page, so the page can reload after them.
    fn deliver(&self, event: String, payload: Value) {
        let mut recorded = for_the_record(&payload);
        if event == laranative::view::ACTION
            && let Some(form) = recorded.as_object_mut()
        {
            form.remove("values");
        }
        self.telemetry.record(EntryKind::NativeEvent { event: event.clone(), payload: recorded });
        // A tap on a native screen, which goes to the app as a request...
        if event == laranative::view::ACTION {
            let (browser, telemetry) = (Arc::clone(&self.browser), Arc::clone(&self.telemetry));
            let phone = RemoteBridge(Arc::clone(&self.phone));
            tokio::spawn(async move {
                let record = |fetched: crate::screens::Fetched| {
                    telemetry.record(EntryKind::Request {
                        asset: false,
                        method: fetched.method,
                        path: fetched.path,
                        status: fetched.status,
                        duration_us: telemetry::micros(fetched.started),
                        inertia: false,
                        location: fetched.location,
                        csrf: fetched.csrf,
                    });
                };
                crate::screens::act(&browser, &phone, payload, &record).await;
            });
            return;
        }
        let (backend, phone) = (Arc::clone(&self.backend), Arc::clone(&self.phone));
        tokio::spawn(async move {
            if let Err(error) = backend.dispatch_event(event.clone(), payload.clone()).await {
                tracing::error!(%event, %error, "a native event listener failed");
            }
            phone.send(ToPhone::PageEvent { event, payload });
        });
    }
}

/// The connected phone, if there is one, and the calls waiting for its answers.
struct Phone {
    session: Mutex<Option<Session>>,
    sessions: AtomicU64,
    calls: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, CallError>>>>,
    telemetry: Arc<Telemetry>,
    files: Arc<files::Files>,
}

struct Session {
    id: u64,
    sender: mpsc::UnboundedSender<ToPhone>,
    device: Option<String>,
}

impl Phone {
    fn new(telemetry: Arc<Telemetry>, files: Arc<files::Files>) -> Self {
        Self {
            session: Mutex::new(None),
            sessions: AtomicU64::new(0),
            calls: AtomicU64::new(0),
            pending: Mutex::new(HashMap::new()),
            telemetry,
            files,
        }
    }

    /// Take over from any phone connected before.
    fn connect(&self, sender: mpsc::UnboundedSender<ToPhone>) -> u64 {
        let id = self.sessions.fetch_add(1, Ordering::Relaxed);
        *self.session.lock().unwrap_or_else(PoisonError::into_inner) = Some(Session { id, sender, device: None });
        // It may be another phone, whose device info isn't the last one's...
        laranative::phone_changed();
        id
    }

    /// Remember the name the phone gave when it said hello.
    fn name(&self, session: u64, device: &str) {
        if let Some(current) = self.session.lock().unwrap_or_else(PoisonError::into_inner).as_mut()
            && current.id == session
        {
            current.device = Some(device.to_owned());
        }
    }

    /// The connected phone's name, once it has said hello.
    fn device(&self) -> Option<String> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|session| session.device.clone())
    }

    fn preview_device(&self, session: u64) -> Option<String> {
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|current| current.id == session)
            .and_then(|current| current.device.clone())
    }

    fn disconnect(&self, session: u64) -> bool {
        let mut current = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if current.as_ref().is_some_and(|current| current.id == session) {
            *current = None;
            // Dropping the senders fails the calls still waiting...
            self.pending.lock().unwrap_or_else(PoisonError::into_inner).clear();
            return true;
        }
        false
    }

    fn is_connected(&self) -> bool {
        self.session.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }

    fn send(&self, message: ToPhone) -> bool {
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|session| session.sender.send(message).is_ok())
    }

    async fn call(&self, function: String, parameters: Value) -> Result<Value, laranative::Error> {
        let started = Instant::now();
        let secure = function.starts_with("SecureStorage.");
        let recorded = if secure { Value::Null } else { for_the_record(&parameters) };
        let result = self.call_phone(function.clone(), parameters).await;

        self.telemetry.record(EntryKind::NativeCall {
            function,
            parameters: recorded,
            duration_us: telemetry::micros(started),
            error: result
                .as_ref()
                .err()
                .map(|error| if secure { "Secure storage call failed".to_owned() } else { error.to_string() }),
        });
        result
    }

    async fn call_phone(&self, function: String, mut parameters: Value) -> Result<Value, laranative::Error> {
        // The app's files are on this computer: the phone downloads the ones a call names...
        self.files.offer(&mut parameters);
        let id = self.calls.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = oneshot::channel();
        self.pending.lock().unwrap_or_else(PoisonError::into_inner).insert(id, answer);

        if !self.send(ToPhone::Call { id, function: function.clone(), parameters }) {
            self.pending.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
            return Err(laranative::Error::Unavailable);
        }

        match tokio::time::timeout(CALL_TIMEOUT, answered).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(error))) => Err(laranative::Error::Native { function, code: error.code, message: error.message }),
            Ok(Err(_)) => Err(laranative::Error::Unavailable),
            Err(_) => {
                self.pending.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
                Err(laranative::Error::Native {
                    function,
                    code: "TIMEOUT".to_owned(),
                    message: format!("the phone didn't answer within {}s", CALL_TIMEOUT.as_secs()),
                })
            }
        }
    }

    fn resolve(&self, id: u64, value: Option<Value>, error: Option<CallError>) {
        let Some(answer) = self.pending.lock().unwrap_or_else(PoisonError::into_inner).remove(&id) else {
            return;
        };
        let _ = answer.send(match error {
            Some(error) => Err(error),
            None => Ok(value.unwrap_or(Value::Null)),
        });
    }
}

/// `value` as the dev console shows it: long strings, such as a native screen's images, cut short.
fn for_the_record(value: &Value) -> Value {
    const LONGEST: usize = 240;
    match value {
        Value::String(text) if text.len() > LONGEST => {
            let cut = (0..=LONGEST).rev().find(|index| text.is_char_boundary(*index)).unwrap_or(0);
            Value::String(format!("{}… ({} KB)", &text[..cut], text.len() / 1024))
        }
        Value::Array(values) => Value::Array(values.iter().map(for_the_record).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), for_the_record(value))).collect())
        }
        value => value.clone(),
    }
}

/// Sends the application's native calls to the connected phone.
struct RemoteBridge(Arc<Phone>);

impl laranative::Bridge for RemoteBridge {
    fn call(&self, function: &str, parameters: Value) -> laranative::Call {
        let (phone, function) = (Arc::clone(&self.0), function.to_owned());
        Box::pin(async move { phone.call(function, parameters).await })
    }

    fn is_connected(&self) -> bool {
        self.0.is_connected()
    }
}

/// The token phones connect with, kept outside the app (see [`laranative_dev_protocol::dev_dir`]):
/// the same one `laranative dev` uses, so a phone reconnects to either, and after a restart.
fn token() -> Result<String, Error> {
    let dir = laranative_dev_protocol::dev_dir(Path::new("."))
        .map_err(|source| Error::Files { path: laranative_dev_protocol::LEGACY_DEV_DIR.into(), source })?;
    let path = dir.join(laranative_dev_protocol::TOKEN_FILE);
    if let Ok(token) = std::fs::read_to_string(&path)
        && !token.trim().is_empty()
    {
        return Ok(token.trim().to_owned());
    }

    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| Error::Startup(format!("couldn't make a token: {error}")))?;
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    laranative_dev_protocol::write_private(&path, &token).map_err(|source| Error::Files { path, source })?;
    Ok(token)
}

fn print_connect_code(link: &ConnectLink) {
    use qrcode::render::{svg, unicode};

    // The web address: a phone's camera opens LaraNative Dev with it, or laranative.com's page for
    // getting the app, which never sees the token...
    let text = link.web();
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        println!("Open this on the phone: {text}");
        return;
    };

    // Dark terminals show light-on-dark, which phone cameras read as well as the usual way round...
    let terminal = code
        .render::<unicode::Dense1x2>()
        .dark_color(unicode::Dense1x2::Light)
        .light_color(unicode::Dense1x2::Dark)
        .quiet_zone(true)
        .build();
    let image = code.render::<svg::Color<'_>>().min_dimensions(320, 320).build();
    let saved =
        laranative_dev_protocol::dev_dir(Path::new(".")).ok().map(|dir| dir.join(laranative_dev_protocol::QR_FILE));
    if let Some(path) = &saved {
        let _ = laranative_dev_protocol::write_private(path, image);
    }

    println!("\n{terminal}");
    println!("  Scan this with the phone's camera, or in LaraNative Dev, on the same Wi-Fi as this computer.");
    println!("  App:  {}", link.url);
    println!("  Link: {text}");
    if let Some(path) = saved {
        println!("  (The code is also in {}. It holds the token: keep it to yourself.)", path.display());
    }
    println!("  For the dev console, and restarts when files change, run `laranative dev` instead.\n");
}
