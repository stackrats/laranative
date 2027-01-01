//! LaraNative Dev's phone shell. Its own screens are a LaraNative app, `laranative-dev` (`..`),
//! which runs inside it as any app's does. When those screens ask (`app::connection`), this crate
//! connects the phone to `laranative dev` on a laptop, and shows the laptop's app in their place:
//! its pages and screens load from the laptop, its taps and the device's events go there, and the
//! native functions it calls run here, over the dev server's WebSocket. When the dev server
//! restarts, it reconnects and refreshes the screen; back from the laptop's first screen, the
//! connection ends and LaraNative Dev's own screens come back.
//!
//! Connecting hands the dev server the phone's native functions, so a dev server the owner hasn't
//! said yes to is asked about first, however its link arrived: scanned, pasted, or opening the
//! app. Each dev server's secure storage is its own, and only files the phone's native code made
//! go to the laptop. Each of the dev server's calls keeps the connection it came on (see
//! [`calls`]).

mod approvals;
mod calls;
mod files;
mod transport;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::connection::{CHANGED, OPENED, Stage, Status};
use calls::{Calls, Session};
use futures_util::future::BoxFuture;
use futures_util::{SinkExt, StreamExt};
use laranative_catalog::media_event::{MEDIA_SELECTED, PHOTO_TAKEN, RECORDED, VIDEO_RECORDED};
use laranative_dev_protocol::{ConnectLink, Entry, ToHost, ToPhone};
use laranative_runtime::{Bundle, NativeApp};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_laranative::NativeBridgeExt;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const BUILD_WAIT: Duration = Duration::from_secs(60);

const NEARBY_DEVICES_DENIED: &str = "Android is keeping this app off your local network, so it can't reach the laptop. \
     Allow Nearby devices for this app in Settings, then try again.";
/// What else to try when the Wi-Fi doesn't reach the laptop.
const USB_HINT: &str = if cfg!(target_os = "android") {
    " Or plug the phone into the laptop with USB debugging on, and try again."
} else {
    ""
};
/// The demo didn't answer, or it isn't the server that has its key.
const DEMO_AWAY: &str = "The demo didn't answer. Check this phone's internet connection, then try again.";
const DEMO_FULL: &str = "The demo is full just now. Try again in a few minutes.";
/// A copy of the demo lasts half an hour, and goes a moment after its phone does.
const DEMO_OVER: &str = "That copy of the demo has finished. Try again for a new one.";
const RECONNECT_EVERY: Duration = Duration::from_secs(1);
/// How many of the app's entries the inspector keeps.
const KEEP_ENTRIES: usize = 300;
const INSPECTOR: &str = include_str!("inspector.js");
/// Sends what pages from the dev server print to their console to the dev server: it runs before
/// each page's own scripts.
const CONSOLE_HOOK: &str = include_str!("console-hook.js");
/// How often new entries go to the inspector: a burst, such as the backlog sent on connecting,
/// becomes one script rather than hundreds.
const FLUSH_EVERY: Duration = Duration::from_millis(250);

/// What LaraNative Dev's own app carries: no web files, and its views, which are its screens.
static PUBLIC: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../public");
static VIEWS: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../resources/views");

/// The current connection: the task that keeps it, and its socket, while it's open.
#[derive(Default)]
struct Connection {
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    preview: Option<transport::Preview>,
    /// The socket to the dev server while it's open: messages to the laptop go through it.
    session: Option<Arc<Session>>,
    /// How many sockets have opened: each one's [`Session::generation`].
    generation: u64,
    media_events: VecDeque<MediaEvent>,
    next_media: u64,
    /// What the app has been doing, for the inspector to show after each page load.
    entries: VecDeque<Entry>,
    /// Entries the page hasn't been given yet, and whether a flush is on its way.
    unsent: Vec<Entry>,
    flushing: bool,
    preview_loaded: bool,
    /// The connected dev server's token, and this phone's name, which pages send their console
    /// with.
    token: Option<String>,
    device: Option<String>,
    /// The connected dev server, which files move to and from. While there's one, its app is
    /// showing, and taps and the device's events go to it.
    link: Option<ConnectLink>,
    /// The last link asked for, as it was scanned or pasted: to try again, and to keep once its
    /// app is open.
    last_link: Option<(String, ConnectLink)>,
    /// How connecting is going, for LaraNative Dev's screens.
    status: Status,
    /// A link waiting for the owner to say whether to connect, as it was given and as read.
    asking: Option<(String, ConnectLink)>,
}

/// Keep a capture until the server echoes the event after running its listeners.
#[derive(Clone)]
struct MediaEvent {
    id: u64,
    event: String,
    payload: serde_json::Value,
    uploaded: Option<serde_json::Value>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_logging();

    // The runtime's shell: the native bridge with every module, for whichever app connects, and
    // the URI scheme LaraNative Dev's own app answers on...
    let builder = laranative_runtime::tauri::init(tauri::Builder::default(), laranative_runtime::shell::SCHEME)
        .plugin(tauri::plugin::Builder::<_, ()>::new("laranative-console").js_init_script(CONSOLE_HOOK).build());
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_deep_link::init());

    builder
        .manage(Mutex::new(Connection::default()))
        .on_page_load(|webview, payload| {
            if payload.event() != tauri::webview::PageLoadEvent::Finished {
                return;
            }
            let app = webview.app_handle();
            if is_laptop_page(app, payload.url()) {
                show_inspector(webview);
                preview_loaded(app, payload.url());
            } else if connection(app).preview_loaded {
                // Back on LaraNative Dev's own screens, from the laptop's first one: it's over.
                // (Not its home screen's first load, which a link opening the app can connect
                // before: the laptop's app hasn't shown yet.)
                back_home(app);
            }
        })
        .on_window_event(|_window, _event| {
            #[cfg(target_os = "ios")]
            if matches!(_event, tauri::WindowEvent::Resumed)
                && let Some(preview) = &connection(_window.app_handle()).preview
            {
                preview.listen_again();
            }
        })
        .setup(|app| {
            let shell = laranative_runtime::shell::Shell::new("LaraNative Dev", env!("CARGO_PKG_NAME"))
                .bundle(Bundle::new(&PUBLIC, &VIEWS));
            let options = shell.options(app.path().app_data_dir()?);
            let native = Arc::new(tauri::async_runtime::block_on(NativeApp::start(app::configure(), options))?);
            app.manage(Arc::clone(&native));

            // Its own app has the taps and the device's events until a laptop's app is showing;
            // then they go to the laptop...
            let (handle, laptop) = (app.handle().clone(), app.handle().clone());
            laranative_runtime::tauri::connect_while(
                app.handle(),
                &native,
                move || connection(&handle).link.is_none(),
                move |event, payload| forward_native_event(&laptop, event, payload),
            );
            app::connection::install(Arc::new(PhoneShell(app.handle().clone())));

            window(app, &native)?;
            #[cfg(mobile)]
            open_connect_links(app.handle());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running LaraNative Dev");
}

/// The window: LaraNative Dev's own home screen, a page that holds a screen, so going back to it
/// from the laptop's app loads it afresh. It goes to the connected laptop, and nowhere else.
fn window<R: Runtime>(app: &tauri::App<R>, native: &Arc<NativeApp>) -> tauri::Result<()> {
    let home =
        format!("{}/", native.origin()).parse().map_err(|error: url::ParseError| tauri::Error::InvalidUrl(error))?;
    let (handle, own) = (app.handle().clone(), Arc::clone(native));
    let builder = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::CustomProtocol(home)).on_navigation(
        move |url| {
            let stays = own.is_app_url(url.as_str()) || is_laptop_page(&handle, url);
            if !stays {
                tracing::warn!("blocked navigation away from LaraNative Dev and the laptop");
            }
            stays
        },
    );
    #[cfg(not(mobile))]
    let builder = builder.title("LaraNative Dev").inner_size(420.0, 820.0);
    let window = builder.build()?;
    #[cfg(target_os = "ios")]
    window.with_webview(|webview| make_inspectable(&webview))?;
    #[cfg(not(target_os = "ios"))]
    let _ = window;
    Ok(())
}

/// Let Safari on a Mac inspect the page in a release build, from iOS 16.4: only on an iPhone whose
/// owner has Web Inspector on. With WebKit's public setting: Tauri's `devtools` feature sets a
/// private one too.
#[cfg(target_os = "ios")]
fn make_inspectable(webview: &tauri::webview::PlatformWebview) {
    use objc2::runtime::AnyObject;
    use objc2::{msg_send, sel};

    // SAFETY: Tauri lends its own `WKWebView`, on the main thread, for as long as this runs, and
    // `setInspectable:` is called only where it's there.
    unsafe {
        let webview: &AnyObject = &*webview.inner().cast();
        let inspectable: bool = msg_send![webview, respondsToSelector: sel!(setInspectable:)];
        if inspectable {
            let (): () = msg_send![webview, setInspectable: true];
        }
    }
}

/// LaraNative Dev's own home screen loaded, after the laptop's app: the connection ends, unless the
/// web view is already on its way back there. Android restarts the activity for a new font size, say,
/// and the new web view starts at the home screen.
fn back_home<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let going_to = app.get_webview_window("main").and_then(|window| window.url().ok());
        if !going_to.is_some_and(|url| is_laptop_page(&app, &url)) {
            leave(&app);
        }
    });
}

/// Whether `url` is the connected laptop's, rather than LaraNative Dev's own.
fn is_laptop_page<R: Runtime>(app: &AppHandle<R>, url: &tauri::Url) -> bool {
    connection(app).link.as_ref().is_some_and(|link| link.url.origin() == url.origin())
}

/// The connection, as LaraNative Dev's own screens use it.
struct PhoneShell<R: Runtime>(AppHandle<R>);

impl<R: Runtime> app::connection::Shell for PhoneShell<R> {
    fn connect(&self, link: String) {
        match ConnectLink::parse(&link) {
            Ok(parsed) if !parsed.is_secure() => {
                set_status(
                    &self.0,
                    Stage::Failed,
                    "Update the LaraNative CLI to 0.2 or later, restart laranative dev and scan the new encrypted code.",
                );
            }
            Ok(parsed) if approvals::has(&self.0, &parsed) => begin(&self.0, link, parsed),
            Ok(parsed) => ask(&self.0, link, parsed),
            Err(message) => set_status(&self.0, Stage::Failed, message),
        }
    }

    fn approve(&self) {
        let asking = connection(&self.0).asking.take();
        if let Some((text, link)) = asking {
            // (Each code for the demo is another token: keeping them would push the laptops out.)
            if !app::demo::is(&link) {
                approvals::add(&self.0, &link);
            }
            // The question's answered: connecting starts afresh...
            connection(&self.0).status = Status::default();
            begin(&self.0, text, link);
        }
    }

    fn decline(&self) {
        let declined = connection(&self.0).asking.take();
        if let Some((_, link)) = declined {
            tracing::info!(server = %link.address(), "the owner chose not to connect");
        }
        show_status(&self.0, Status::default());
    }

    fn demo(&self) {
        let link = app::demo::link();
        begin(&self.0, link.web(), link);
    }

    fn retry(&self) {
        let last = connection(&self.0).last_link.clone();
        match last {
            // Its copy may have finished: a new one...
            Some((_, link)) if app::demo::is(&link) => self.demo(),
            Some((text, link)) => begin(&self.0, text, link),
            None => {}
        }
    }

    fn status(&self) -> Status {
        connection(&self.0).status.clone()
    }

    fn version(&self) -> String {
        self.0.package_info().version.to_string()
    }
}

/// Ask the owner whether to connect to `link`, on LaraNative Dev's home screen, naming the dev
/// server: connecting gives it the phone's native functions. A laptop's app that's showing gives
/// way to the question.
fn ask<R: Runtime>(app: &AppHandle<R>, text: String, link: ConnectLink) {
    let showing = {
        let mut state = connection(app);
        if state.status.stage.is_under_way() && state.link.is_none() {
            return;
        }
        state.asking = Some((text, link.clone()));
        state.link.is_some()
    };
    tracing::info!(server = %link.address(), "asking before connecting to a dev server");
    let demo = app::demo::is(&link);
    if showing {
        leave(app);
        go_home(app);
    }
    show_status(
        app,
        Status {
            stage: Stage::Asking,
            server: link.address(),
            elsewhere: !demo && !link.is_on_local_network(),
            demo,
            ..Status::default()
        },
    );
}

/// Back to LaraNative Dev's home screen.
fn go_home<R: Runtime>(app: &AppHandle<R>) {
    let home = format!("{}/", app.state::<Arc<NativeApp>>().origin());
    if let (Some(window), Ok(home)) = (app.get_webview_window("main"), home.parse::<tauri::Url>())
        && let Err(error) = window.navigate(home)
    {
        tracing::warn!(%error, "going back to LaraNative Dev's home screen failed");
    }
}

/// Start connecting to `link`, unless a connection's already on its way.
fn begin<R: Runtime>(app: &AppHandle<R>, text: String, link: ConnectLink) {
    {
        let mut state = connection(app);
        if state.status.stage.is_under_way() && state.link.is_none() {
            return;
        }
        state.last_link = Some((text, link.clone()));
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(message) = start(app.clone(), link).await {
            set_status(&app, Stage::Failed, message);
        }
    });
}

async fn start<R: Runtime>(app: AppHandle<R>, link: ConnectLink) -> Result<(), String> {
    // Keep secure storage scoped to this pairing, even if another project uses its IP and port.
    let storage = link.fingerprint();
    let (preview, link, socket) = reach(&app, link).await?;
    let another = connection(&app).link.is_some();
    stop(&app);
    screen_connection(&app, serde_json::json!({ "state": "reset" })).await;
    if another {
        undo(&app).await;
    }
    {
        let mut state = connection(&app);
        state.preview = Some(preview);
        state.entries.clear();
        state.token = Some(link.token.clone());
        state.link = Some(link.clone());
        let demo = app::demo::is(&link);
        let message = if demo { "Connected." } else { "Connected. Opening your app…" }.to_owned();
        state.status = Status { stage: Stage::Opening, message, demo, ..Status::default() };
    }

    tracing::info!(url = %link.url, "connected to the dev server");
    let task = tauri::async_runtime::spawn(keep_connected(app.clone(), link.clone(), storage, socket));
    connection(&app).task = Some(task);

    // The session link gives the webview the dev server's session, as a cookie, then opens the
    // app: the dev server shows its pages to nobody else on the network...
    let window = app.get_webview_window("main").ok_or("The app has no main window.")?;
    window.navigate(link.session_url()).map_err(|error| error.to_string())
}

/// Over the Wi-Fi, or through the cable when the laptop doesn't answer there. Both routes require
/// the same server key. The USB port leads to the laptop only while it's plugged in, so never send
/// credentials just because it is local.
async fn reach<R: Runtime>(
    app: &AppHandle<R>,
    link: ConnectLink,
) -> Result<(transport::Preview, ConnectLink, Socket), String> {
    let (preview, local) = if link.is_over_usb() {
        set_status(app, Stage::Laptop, "Connecting securely over USB…");
        transport::Preview::start(&link).await?
    } else if app::demo::is(&link) {
        // On the internet: it takes no local network access, and no cable...
        set_status(app, Stage::Laptop, "Connecting securely…");
        transport::Preview::start(&link).await.map_err(|error| {
            tracing::warn!(%error, "the demo didn't answer");
            DEMO_AWAY
        })?
    } else {
        set_status(app, Stage::Network, "Checking local network access…");
        let wifi = if app.native_bridge().local_network_access().await.unwrap_or(true) {
            set_status(app, Stage::Laptop, "Verifying your development computer…");
            transport::Preview::start(&link).await
        } else {
            Err(format!("{NEARBY_DEVICES_DENIED}{USB_HINT}"))
        };
        match wifi {
            Ok(connected) => connected,
            Err(error) if cfg!(mobile) => {
                set_status(app, Stage::Laptop, "Trying an encrypted USB connection…");
                transport::Preview::start(&link.over_usb()).await.map_err(|_| error)?
            }
            Err(error) => return Err(error),
        }
    };
    let socket = open(&local, BUILD_WAIT, |message| set_status(app, Stage::Building, message))
        .await
        .map_err(Failure::into_message)?;
    Ok((preview, local, socket))
}

/// Where connecting has got to. LaraNative Dev's screens, while they're showing, load again to
/// show it.
fn set_status<R: Runtime>(app: &AppHandle<R>, stage: Stage, message: impl Into<String>) {
    let message = message.into();
    let failed = stage == Stage::Failed;
    let lower = message.to_lowercase();
    let (retry, demo) = {
        let state = connection(app);
        let demo = state.last_link.as_ref().is_some_and(|(_, link)| app::demo::is(link));
        (failed && state.last_link.is_some(), demo)
    };
    show_status(
        app,
        Status {
            stage,
            demo,
            settings: failed && ["settings", "nearby devices", "local network"].iter().any(|word| lower.contains(word)),
            retry,
            message,
            ..Status::default()
        },
    );
}

/// Show `status` on LaraNative Dev's screens, which load again to show it while they're showing.
fn show_status<R: Runtime>(app: &AppHandle<R>, status: Status) {
    let own_screens = {
        let mut state = connection(app);
        state.status = status;
        state.link.is_none()
    };
    if own_screens {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { load_own_screens_again(&app).await });
    }
}

async fn load_own_screens_again<R: Runtime>(app: &AppHandle<R>) {
    if let Err(error) = app.native_bridge().call("View.Event", serde_json::json!({ "event": CHANGED })).await {
        tracing::debug!(%error, "LaraNative Dev's screens didn't hear the connection moved on");
    }
}

fn preview_loaded<R: Runtime>(app: &AppHandle<R>, url: &tauri::Url) {
    let opened = {
        let mut state = connection(app);
        if state.preview_loaded || !state.link.as_ref().is_some_and(|link| link.url.origin() == url.origin()) {
            return;
        }
        state.preview_loaded = true;
        // The app is open: the home screen has nothing under way to show when it's back...
        state.status = Status::default();
        if let Some(session) = &state.session {
            session.send(ToHost::PreviewReady);
        }
        state.last_link.clone()
    };
    // The demo is always on the home screen, and each time it's a new copy...
    if opened.as_ref().is_some_and(|(_, link)| app::demo::is(link)) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // LaraNative Dev's own app keeps the dev server, to open again...
        if let Some((text, link)) = opened {
            let native = Arc::clone(app.state::<Arc<NativeApp>>().inner());
            let payload = serde_json::json!({ "url": link.url.as_str().trim_end_matches('/'), "link": text });
            if let Err(error) = native.dispatch_native_event(OPENED.to_owned(), payload).await {
                tracing::warn!(%error, "keeping the dev server failed");
            }
        }
        let _ = app
            .native_bridge()
            .call("Dialog.Toast", serde_json::json!({ "message": "Development environment connected" }))
            .await;
    });
}

/// The connection ends: LaraNative Dev's own screens have the taps again, and the dev server's
/// native screens, with their reconnecting banner, are gone.
fn leave<R: Runtime>(app: &AppHandle<R>) {
    tracing::info!("left the dev server's app");
    stop(app);
    connection(app).status = Status::default();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // (The home screen takes its screens' place, and may have by now: this hides neither.)
        screen_connection(&app, serde_json::json!({ "state": "left" })).await;
        // The home screen lists this dev server now...
        load_own_screens_again(&app).await;
        undo(&app).await;
    });
}

/// What a dev server's app may have left the phone doing, which its own app would stop as it
/// closed: the next one, and LaraNative Dev's own screens, start without it.
const LEFT_ON: &[(&str, &str)] = &[
    ("System.KeepAwake", r#"{"on":false}"#),
    ("System.Orientation", r#"{"orientation":"any"}"#),
    ("System.PrivacyScreen", r#"{"on":false}"#),
    ("Device.Flashlight", r#"{"on":false}"#),
    ("Geolocation.StopWatching", "{}"),
    ("Audio.Stop", "{}"),
];

async fn undo<R: Runtime>(app: &AppHandle<R>) {
    for (function, parameters) in LEFT_ON {
        let parameters = serde_json::from_str(parameters).unwrap_or_default();
        // A phone with no flash says so, which is as good...
        if let Err(error) = app.native_bridge().call(function, parameters).await {
            tracing::debug!(%error, function, "nothing to undo");
        }
    }
}

fn stop<R: Runtime>(app: &AppHandle<R>) {
    let mut connection = connection(app);
    if let Some(task) = connection.task.take() {
        task.abort();
    }
    // Its calls still running stop, and their answers go nowhere...
    if let Some(session) = connection.session.take() {
        session.end();
    }
    connection.link = None;
    connection.preview = None;
    connection.token = None;
    connection.preview_loaded = false;
    connection.media_events.clear();
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Why the dev server's socket didn't open.
enum Failure {
    /// Nothing answered: the Wi-Fi doesn't reach it, or it isn't running.
    Unreachable(String),
    /// It answered, and refused: another run's code, or an app that didn't build.
    Refused(String),
}

impl Failure {
    fn into_message(self) -> String {
        match self {
            Self::Unreachable(message) | Self::Refused(message) => message,
        }
    }
}

async fn open(link: &ConnectLink, wait_for_build: Duration, waiting: impl Fn(&str)) -> Result<Socket, Failure> {
    if !link.is_preview_relay() {
        return Err(Failure::Refused("An encrypted preview is required.".into()));
    }
    let demo = app::demo::is(link);
    let socket_url = link.socket_url();
    let deadline = tokio::time::Instant::now() + wait_for_build;
    loop {
        let attempt =
            tokio::time::timeout(CONNECT_TIMEOUT, tokio_tungstenite::connect_async(socket_url.as_str())).await;
        match attempt {
            Ok(Ok((socket, _))) => return Ok(socket),
            Ok(Err(tokio_tungstenite::tungstenite::Error::Http(response))) if response.status() == 403 => {
                let why = if demo {
                    DEMO_OVER
                } else {
                    "That code is from an earlier run of the dev server. Scan the code it shows now."
                };
                return Err(Failure::Refused(why.to_owned()));
            }
            Ok(Err(tokio_tungstenite::tungstenite::Error::Http(response))) if response.status() == 503 => {
                if tokio::time::Instant::now() >= deadline {
                    let why = if demo {
                        DEMO_FULL
                    } else {
                        "The dev app isn't ready yet. Check its build status in the LaraNative dev console."
                    };
                    return Err(Failure::Refused(why.to_owned()));
                }
                if let Some(status) = files::build_status(link).await {
                    let detail = status["message"].as_str().unwrap_or_default();
                    if demo {
                        if status["state"] == "failed" {
                            return Err(Failure::Refused(DEMO_OVER.to_owned()));
                        }
                        waiting(if detail.is_empty() { "Starting your copy…" } else { detail });
                        tokio::time::sleep(RECONNECT_EVERY).await;
                        continue;
                    }
                    if status["state"] == "failed" {
                        let error = detail
                            .lines()
                            .find(|line| line.starts_with("error"))
                            .unwrap_or("See the dev console for the compiler output.");
                        return Err(Failure::Refused(format!("The app didn’t build. {error}")));
                    }
                    let message = if detail.is_empty() {
                        "Waiting for the Rust build…".to_owned()
                    } else {
                        format!("Waiting for the Rust build. {}", detail.lines().next().unwrap_or_default())
                    };
                    waiting(&message);
                } else {
                    waiting(if demo { "Starting your copy…" } else { "Waiting for the Rust build…" });
                }
                tokio::time::sleep(RECONNECT_EVERY).await;
            }
            Ok(Err(_)) | Err(_) => {
                return Err(Failure::Unreachable(
                    "The encrypted preview stopped responding. Check laranative dev and reconnect.".into(),
                ));
            }
        }
    }
}

/// Keep the dev server connected while a rebuild is in progress.
async fn keep_connected<R: Runtime>(app: AppHandle<R>, link: ConnectLink, storage: String, first: Socket) {
    serve(&app, &link, &storage, first, false).await;
    loop {
        let status = files::build_status(&link).await;
        if app::demo::is(&link) && status.as_ref().is_some_and(|status| status["state"] == "failed") {
            // This copy has had its time, and won't be back. (On its own: leaving ends this task.)
            tauri::async_runtime::spawn(async move {
                leave(&app);
                go_home(&app);
                set_status(&app, Stage::Failed, DEMO_OVER);
            });
            return;
        }
        let status = status
            .filter(|value| matches!(value["state"].as_str(), Some("building" | "failed")))
            .unwrap_or_else(|| {
                serde_json::json!({
                    "state": "reconnecting",
                    "message": "Waiting for the dev server",
                })
            });
        let native = screen_connection(&app, status).await;
        if !native {
            eval(&app, &reconnecting_banner(&link));
            eval(&app, "window.__laranative && window.__laranative.connected(false);");
        }

        match open(&link, Duration::ZERO, |_| {}).await {
            Ok(socket) => serve(&app, &link, &storage, socket, true).await,
            Err(_) => tokio::time::sleep(RECONNECT_EVERY).await,
        }
    }
}

async fn screen_connection<R: Runtime>(app: &AppHandle<R>, status: serde_json::Value) -> bool {
    app.native_bridge()
        .call("View.Connection", status)
        .await
        .ok()
        .and_then(|result| result["visible"].as_bool())
        .unwrap_or(false)
}

/// Answer the server's calls until the connection closes. Each socket is a connection of its own:
/// its calls are answered on it, or not at all.
async fn serve<R: Runtime>(app: &AppHandle<R>, link: &ConnectLink, storage: &str, socket: Socket, reconnecting: bool) {
    let (mut sink, mut stream) = socket.split();
    let (outgoing, mut to_send) = mpsc::unbounded_channel::<ToHost>();
    let device = device_name(app).await;
    let (session, preview_loaded) = {
        let mut state = connection(app);
        state.generation += 1;
        let session = Session::new(state.generation, link.clone(), storage.to_owned(), outgoing);
        state.device = Some(device.clone());
        state.session = Some(Arc::clone(&session));
        (session, state.preview_loaded)
    };
    session.send(ToHost::Hello {
        platform: std::env::consts::OS.to_owned(),
        device,
        protocol: laranative_dev_protocol::VERSION,
    });
    if preview_loaded {
        session.send(ToHost::PreviewReady);
    }
    let mut calls = Calls::new(Arc::new(Bridge(app.clone())), Arc::clone(&session));

    if reconnecting {
        tracing::info!("reconnected to the dev server");
        let pending: Vec<_> = connection(app).media_events.iter().map(|event| event.id).collect();
        for id in pending {
            send_media_event(app, &session, id).await;
        }
        let status = serde_json::json!({ "state": "running" });
        if screen_connection(app, status).await {
            eval(
                app,
                "document.getElementById('laranative-reconnecting')?.remove(); window.__laranative?.connected(true);",
            );
        } else {
            eval(app, "location.reload();");
        }
    }

    loop {
        tokio::select! {
            Some(message) = to_send.recv() => {
                let Ok(text) = serde_json::to_string(&message) else { continue };
                if sink.send(Message::text(text)).await.is_err() {
                    break;
                }
            }
            message = stream.next() => match message {
                Some(Ok(Message::Text(text))) => handle(app, &mut calls, &text),
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            () = calls.finished() => {}
        }
    }

    // The connection's over: its calls stop, and nothing more goes through it...
    drop(calls);
    let mut state = connection(app);
    if state.session.as_ref().is_some_and(|current| current.generation == session.generation) {
        state.session = None;
    }
}

fn handle<R: Runtime>(app: &AppHandle<R>, calls: &mut Calls<Bridge<R>>, text: &str) {
    match serde_json::from_str::<ToPhone>(text) {
        Ok(ToPhone::Call { id, function, parameters }) => calls.start(id, function, parameters),
        Ok(ToPhone::Telemetry { entry }) => {
            let mut state = connection(app);
            if state.entries.len() == KEEP_ENTRIES {
                state.entries.pop_front();
            }
            state.entries.push_back(entry.clone());
            state.unsent.push(entry);
            if !state.flushing {
                state.flushing = true;
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(FLUSH_EVERY).await;
                    let unsent = {
                        let mut state = connection(&app);
                        state.flushing = false;
                        std::mem::take(&mut state.unsent)
                    };
                    let json = serde_json::to_string(&unsent).unwrap_or_else(|_| "[]".to_owned());
                    eval(&app, &format!("window.__laranative && window.__laranative.load({json});"));
                });
            }
        }
        Ok(ToPhone::PageEvent { event, payload }) => {
            let mut state = connection(app);
            state.media_events.retain(|pending| pending.event != event || pending.uploaded.as_ref() != Some(&payload));
            drop(state);
            // Native screens that reload on it do, now the app's listeners have run...
            let handle = app.clone();
            let name = event.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) =
                    handle.native_bridge().call("View.Event", serde_json::json!({ "event": name })).await
                {
                    tracing::debug!(%error, "native screens didn't hear of the event");
                }
            });
            let detail = serde_json::json!({ "event": event, "payload": payload });
            eval(app, &format!("document.dispatchEvent(new CustomEvent('native-event', {{ detail: {detail} }}));"));
        }
        Err(error) => tracing::warn!(%error, "the dev server sent a message that couldn't be read"),
    }
}

/// Send an event from the device to the connected dev server: a tap on one of its app's screens,
/// a photo taken, the network back. Captures survive a rebuild.
fn forward_native_event<R: Runtime>(app: &AppHandle<R>, event: String, payload: serde_json::Value) {
    let (session, media) = {
        let mut state = connection(app);
        if state.link.is_none() {
            return;
        }
        let media = if matches!(event.as_str(), PHOTO_TAKEN | VIDEO_RECORDED | MEDIA_SELECTED | RECORDED) {
            if state.media_events.len() >= 32 {
                state.media_events.pop_front();
            }
            state.next_media += 1;
            let id = state.next_media;
            state.media_events.push_back(MediaEvent {
                id,
                event: event.clone(),
                payload: payload.clone(),
                uploaded: None,
            });
            Some(id)
        } else {
            None
        };
        // (Captures wait for the next socket, while there's none.)
        let Some(session) = state.session.clone() else { return };
        (session, media)
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(id) = media {
            send_media_event(&app, &session, id).await;
        } else {
            let mut payload = payload;
            if !session.has_ended()
                && files::send_local(&session.link, &files::made_here(&app), &[], &mut payload).await
            {
                session.send(ToHost::Event { event, payload });
            }
        }
    });
}

/// Send the capture `id` through `session`, if it's still the open socket.
async fn send_media_event<R: Runtime>(app: &AppHandle<R>, session: &Session, id: u64) {
    let pending = connection(app).media_events.iter().find(|pending| pending.id == id).cloned();
    let Some(MediaEvent { event, mut payload, .. }) = pending else { return };
    if session.has_ended() {
        return;
    }
    // The app can move the uploaded file as it handles the event. On retry, send a fresh copy.
    if !files::send_local(&session.link, &files::made_here(app), &[], &mut payload).await {
        return;
    }
    {
        let mut state = connection(app);
        if !state.session.as_ref().is_some_and(|current| current.generation == session.generation) {
            return;
        }
        let Some(pending) = state.media_events.iter_mut().find(|pending| pending.id == id) else { return };
        pending.uploaded = Some(payload.clone());
    }
    session.send(ToHost::Event { event, payload });
}

/// The phone, as the dev server's calls run on it.
struct Bridge<R: Runtime>(AppHandle<R>);

impl<R: Runtime> calls::Device for Bridge<R> {
    fn call(
        &self,
        function: &str,
        parameters: serde_json::Value,
    ) -> BoxFuture<'_, Result<serde_json::Value, tauri_plugin_laranative::Error>> {
        let function = function.to_owned();
        Box::pin(async move { self.0.native_bridge().call(&function, parameters).await })
    }

    fn cache_dir(&self) -> PathBuf {
        files::cache_dir(&self.0)
    }

    fn made_here(&self) -> Vec<PathBuf> {
        files::made_here(&self.0)
    }
}

/// Connect when a connect link opens the app, such as from the phone's own camera: an App Link to
/// `https://laranative.com/connect#…`, or `laranative-dev://connect?…`. LaraNative Dev's home
/// screen shows how it goes, or the laptop's app opens in place of what's showing.
#[cfg(mobile)]
fn open_connect_links<R: Runtime>(app: &AppHandle<R>) {
    use app::connection::Shell as _;
    use tauri_plugin_deep_link::DeepLinkExt;

    let shell = PhoneShell(app.clone());
    if let Ok(Some(urls)) = app.deep_link().get_current()
        && let Some(url) = urls.into_iter().next()
    {
        shell.connect(url.to_string());
    }
    // A link that opens the app while it runs comes on Android's main thread, in `onNewIntent`.
    // Connecting goes home in the webview, which waits for the main thread: done there, it would
    // wait for itself, and the app would stop answering. So it's done off it...
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        if let Some(url) = event.urls().into_iter().next() {
            let shell = PhoneShell(handle.clone());
            let url = url.to_string();
            tauri::async_runtime::spawn(async move { shell.connect(url) });
        }
    });
}

/// Put the inspector over a page from the laptop, with what the app has done so far, and tell the
/// page where to send its console.
fn show_inspector<R: Runtime>(webview: &tauri::Webview<R>) {
    let (entries, console) = {
        let state = connection(webview.app_handle());
        let entries: Vec<Entry> = state.entries.iter().cloned().collect();
        // The page sends its console with the webview's session, never seeing the token...
        let console =
            state.token.as_ref().map(|_| serde_json::json!({ "device": state.device.as_deref().unwrap_or("A phone") }));
        (entries, console)
    };
    let entries = serde_json::to_string(&entries).unwrap_or_else(|_| "[]".to_owned());
    let mut script = format!("{INSPECTOR}\nwindow.__laranative.load({entries});");
    if let Some(console) = console {
        script.push_str(&format!("\nwindow.__laranativeConsole && window.__laranativeConsole.configure({console});"));
    }
    if let Err(error) = webview.eval(&script) {
        tracing::warn!(%error, "showing the inspector failed");
    }
}

/// A banner over the page while the dev server is away, saying why: the app rebuilding after a
/// change, or the compiler's errors, which `laranative dev` reports at its status address.
fn reconnecting_banner(link: &ConnectLink) -> String {
    let host = serde_json::to_string(&link.url.host_str().unwrap_or("the laptop")).unwrap_or_default();
    let status = serde_json::to_string(laranative_dev_protocol::STATUS_PATH).unwrap_or_default();
    RECONNECTING_BANNER.replace("__HOST__", &host).replace("__STATUS__", &status)
}

const RECONNECTING_BANNER: &str = include_str!("reconnecting.js");

async fn device_name<R: Runtime>(app: &AppHandle<R>) -> String {
    let info = app.native_bridge().call("Device.GetInfo", serde_json::json!({})).await.unwrap_or_default();
    named(&info).unwrap_or_else(|| "A phone".to_owned())
}

/// The name in an answer to `Device.GetInfo`, which is by itself on Android and in `info` on iOS.
fn named(info: &serde_json::Value) -> Option<String> {
    let name = info.get("info").unwrap_or(info).get("name")?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn eval<R: Runtime>(app: &AppHandle<R>, script: &str) {
    if let Some(window) = app.get_webview_window("main")
        && let Err(error) = window.eval(script)
    {
        tracing::warn!(%error, "running a script in the page failed");
    }
}

fn connection<R: Runtime>(app: &AppHandle<R>) -> std::sync::MutexGuard<'_, Connection> {
    app.state::<Mutex<Connection>>().inner().lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn init_logging() {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    // Android's logcat, without colour codes, which it shows as text...
    #[cfg(target_os = "android")]
    let output = paranoid_android::layer(env!("CARGO_PKG_NAME")).with_ansi(false);
    // ...iOS's unified log, which Xcode and Console.app show...
    #[cfg(target_os = "ios")]
    let output = tracing_oslog::OsLogger::new(env!("CARGO_PKG_NAME"), "default");
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let output = tracing_subscriber::fmt::layer();

    let _ = tracing_subscriber::registry().with(filter).with(output).try_init();
    std::panic::set_hook(Box::new(|panic| tracing::error!("{panic}")));
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_phone_goes_by_its_name() {
        let named = |info| super::named(&info);
        assert_eq!(named(serde_json::json!({ "name": "Pixel 9", "platform": "android" })).unwrap(), "Pixel 9");
        assert_eq!(named(serde_json::json!({ "info": { "name": "iPhone", "platform": "ios" } })).unwrap(), "iPhone");
        assert_eq!(named(serde_json::json!({ "name": " " })), None);
        assert_eq!(named(serde_json::Value::Null), None);
    }

    /// The connect screen's capability is only read in phone builds, which the desktop checks don't
    /// make: it mustn't grant a plugin LaraNative Dev no longer has, or no phone build would work.
    #[test]
    fn the_connect_screen_is_granted_only_plugins_the_app_has() {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).expect("the capability is JSON");
        for permission in capability["permissions"].as_array().expect("it has permissions") {
            let name = permission.as_str().unwrap_or_default();
            let plugin = name.split(':').next().unwrap_or_default();
            assert!(
                ["core", "deep-link", "laranative"].contains(&plugin),
                "capabilities/default.json grants `{name}`, of a plugin LaraNative Dev doesn't have"
            );
        }
    }
}
