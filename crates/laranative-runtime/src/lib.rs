//! Run a Laravel application inside a mobile or desktop app.
//!
//! The application runs in the app's own process. There is no server, no open port, and no
//! network: a webview's requests go straight into the application, and the responses come
//! straight back. Laravel Rust is the first framework it runs; others plug in through
//! [`backend`].
//!
//! ```no_run
//! # async fn example() -> Result<(), laranative_runtime::Error> {
//! use laranative_runtime::{NativeApp, Options};
//!
//! let native = NativeApp::start(
//!     laravel::Application::configure(),
//!     Options::new("/data/user/0/com.example/files", "http://laravel.localhost"),
//! )
//! .await?;
//!
//! let response = native.handle(http::Request::get("/").body(bytes::Bytes::new()).unwrap()).await;
//! # Ok(())
//! # }
//! ```

pub mod backend;
#[cfg(all(feature = "background", target_os = "android"))]
pub mod background;
mod browser;
mod bundle;
mod cookies;
mod crash;
#[cfg(feature = "dev")]
pub mod dev;
#[cfg(all(feature = "laravel-rust", target_os = "android"))]
mod https;
#[cfg(feature = "laravel-rust")]
mod laravel_rust;
#[cfg(feature = "library")]
pub mod library;
#[cfg(feature = "tauri")]
pub mod links;
mod screens;
#[cfg(feature = "tauri")]
pub mod shell;
#[cfg(feature = "tauri")]
pub mod tauri;
#[cfg(feature = "updates")]
pub mod updates;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use http::{HeaderValue, Request, Response, Uri};

use backend::{Backend, Framework, ListenerError, Mode, Setup};
use browser::Browser;
pub use bundle::Bundle;
use cookies::CookieJar;

/// Why a native application couldn't start.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("couldn't prepare the application's files in `{path}`: {source}")]
    Files { path: PathBuf, source: std::io::Error },
    #[error("the origin `{0}` isn't a valid URL with a host")]
    Origin(String),
    #[error("the application couldn't be built: {0}")]
    Startup(String),
    #[error("migrating the database failed:\n{0}")]
    Migrate(String),
    #[error("the application failed to boot: {0}")]
    Boot(String),
}

/// Where and how the application runs inside the app.
#[derive(Debug, Clone)]
pub struct Options {
    data_dir: PathBuf,
    origin: String,
    bundle: Option<Bundle>,
    env: Vec<(String, String)>,
    #[cfg(feature = "updates")]
    updates: Option<updates::Updates>,
    #[cfg_attr(not(feature = "updates"), allow(dead_code))]
    in_background: bool,
}

impl Options {
    /// Run the application from `data_dir`, a directory the app may write to, and serve it at
    /// `origin`, the URL the webview loads it from, such as `http://laravel.localhost`.
    pub fn new(data_dir: impl Into<PathBuf>, origin: impl Into<String>) -> Self {
        Self {
            data_dir: data_dir.into(),
            origin: origin.into().trim_end_matches('/').to_owned(),
            bundle: None,
            env: Vec::new(),
            #[cfg(feature = "updates")]
            updates: None,
            in_background: false,
        }
    }

    /// Install these files, such as the built frontend and the views, before the application starts.
    #[must_use]
    pub fn bundle(mut self, bundle: Bundle) -> Self {
        self.bundle = Some(bundle);
        self
    }

    /// Set an environment variable for the application, overriding the native defaults.
    #[must_use]
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Take updates over the air: web files and views newer than the [`bundle`](Options::bundle)'s,
    /// downloaded while the application runs and installed when it next starts.
    #[cfg(feature = "updates")]
    #[must_use]
    pub fn updates(mut self, updates: updates::Updates) -> Self {
        self.updates = Some(updates);
        self
    }

    /// The application starts with none of the app's screens, as for its time in the background on
    /// Android: it runs what's installed, and leaves trying an update to a start that can show it.
    #[must_use]
    pub fn in_background(mut self) -> Self {
        self.in_background = true;
        self
    }
}

/// Say how the app's library starts the application for its time in the background on Android,
/// with the app closed: the `background` plugin, which turns on the runtime's `background`
/// feature. The bridge plugin's WorkManager work calls it, with the app's data directory. Without
/// the feature, and off Android, it's nothing: iOS starts the whole app for its background time.
///
/// ```ignore
/// laranative_runtime::background!(|data_dir| async move {
///     NativeApp::start(app::configure(), options(data_dir)).await
/// });
/// ```
#[cfg(feature = "background")]
#[macro_export]
macro_rules! background {
    ($start:expr) => {
        #[cfg(target_os = "android")]
        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_laranative_bridge_BackgroundRust_run<'local>(
            env: $crate::background::jni::JNIEnv<'local>,
            class: $crate::background::jni::objects::JClass<'local>,
            data_dir: $crate::background::jni::objects::JString<'local>,
        ) -> $crate::background::jni::sys::jstring {
            $crate::background::run_from_java(env, class, data_dir, $start)
        }
    };
}

/// Without the `background` feature, the app has no background work: see the macro with it.
#[cfg(not(feature = "background"))]
#[macro_export]
macro_rules! background {
    ($start:expr) => {};
}

/// An application running in this process, ready to handle the webview's requests.
pub struct NativeApp {
    backend: Arc<dyn Backend>,
    browser: Browser,
    base_path: PathBuf,
    last_crash: Option<String>,
    /// The phone's features, once [`connect`](NativeApp::connect)ed.
    phone: OnceLock<Arc<dyn laranative::Bridge>>,
    #[cfg(feature = "updates")]
    updates: Option<Updating>,
}

/// The application's updates over the air, while it runs.
#[cfg(feature = "updates")]
struct Updating {
    store: Arc<updates::Store>,
    /// The update it's running for the first time.
    trial: Option<Arc<updates::Trial>>,
    _watch: Option<updates::Watch>,
}

impl NativeApp {
    /// Prepare the application's files, and start it with `framework`, such as Laravel Rust's
    /// `Application::configure()`: migrated, booted, and its queue running.
    ///
    /// # Errors
    ///
    /// Returns an error when the files can't be written, when the application can't be built or
    /// booted, or when a migration fails.
    pub async fn start(framework: impl Framework, options: Options) -> Result<Self, Error> {
        let host = options
            .origin
            .parse::<Uri>()
            .ok()
            .and_then(|uri| uri.authority().map(|authority| authority.as_str().to_owned()))
            .and_then(|host| HeaderValue::from_str(&host).ok())
            .ok_or_else(|| Error::Origin(options.origin.clone()))?;

        let base_path = options.data_dir.join("laravel");
        #[cfg(feature = "updates")]
        let mut options = options;
        #[cfg(feature = "updates")]
        let updates = match options.updates.take() {
            Some(updates) => {
                let store = updates::Store::new(&options.data_dir, &base_path, &updates, options.bundle.take());
                let start = store
                    .start(options.in_background)
                    .map_err(|source| Error::Files { path: base_path.clone(), source })?;
                // What the app runs, for it to show beside its version...
                let running = start.running.as_deref().map(updates::short).unwrap_or_default();
                tracing::info!(update = running, on_trial = start.on_trial, "the app starts with its updates");
                options.env.push(("NATIVE_UPDATE".to_owned(), running.to_owned()));
                Some((Arc::new(store), start))
            }
            None => None,
        };
        prepare_files(&base_path, options.bundle.as_ref())?;
        let logs = base_path.join("storage/logs");
        let last_crash = crash::report_last(&logs);
        crash::record_panics(&logs);

        let setup =
            Setup { base_path: base_path.clone(), origin: options.origin.clone(), mode: Mode::Phone, env: options.env };
        #[cfg(feature = "updates")]
        let updates = updates.map(|(store, start)| {
            let trial = start.running.filter(|_| start.on_trial);
            let trial = trial.map(|id| Arc::new(updates::Trial::new(Arc::clone(&store), id)));
            let watch = (!options.in_background).then(|| updates::Watch::start(Arc::clone(&store)));
            Updating { store, trial, _watch: watch }
        });
        let started = framework.start(setup).await;
        #[cfg(feature = "updates")]
        if let (Err(error), Some(trial)) = (&started, updates.as_ref().and_then(|updates| updates.trial.as_ref())) {
            trial.fails(&error.to_string());
        }
        let backend = started?;

        let cookies = CookieJar::persistent(base_path.join("storage/framework/cookies"));
        let browser = Browser::new(Arc::clone(&backend), options.origin, host, cookies);
        #[cfg(feature = "updates")]
        let browser = browser.on_trial(updates.as_ref().and_then(|updates| updates.trial.clone()));
        Ok(Self {
            browser,
            backend,
            base_path,
            last_crash,
            phone: OnceLock::new(),
            #[cfg(feature = "updates")]
            updates,
        })
    }

    /// Look for an update over the air now, rather than when the app next does (as it starts, then
    /// each hour), and download it. The app has it when it next starts.
    ///
    /// # Errors
    ///
    /// Returns an error when the updates can't be reached, or the newest isn't one the app can use.
    #[cfg(feature = "updates")]
    pub async fn check_for_updates(&self) -> Result<updates::Found, updates::CheckError> {
        match &self.updates {
            Some(updates) => updates.store.check().await,
            None => Ok(updates::Found::Nothing),
        }
    }

    /// Whether the app started with an update it hasn't run before, which its shell says the end of
    /// with [`end_trial`](NativeApp::end_trial).
    #[cfg(feature = "updates")]
    pub fn is_on_trial(&self) -> bool {
        self.updates.as_ref().is_some_and(|updates| updates.trial.is_some())
    }

    /// Whether the app can be seen, while it's trying an update: said by its shell as the app starts
    /// and when it changes. A start in the background, as iOS makes, doesn't count as a try.
    #[cfg(feature = "updates")]
    pub fn trial_is_seen(&self, seen: bool) {
        if let Some(trial) = self.updates.as_ref().and_then(|updates| updates.trial.as_ref()) {
            trial.is_seen(seen);
        }
    }

    /// The app's first page is up with the update it's trying, so it's kept; or can't be, for the
    /// reason given, so the app goes back to what it had when it next starts. (Native screens say
    /// so by themselves.) Returns whether this is what has it go back: only the first word counts.
    #[cfg(feature = "updates")]
    pub fn end_trial(&self, outcome: Result<(), &str>) -> bool {
        match (self.updates.as_ref().and_then(|updates| updates.trial.as_ref()), outcome) {
            (Some(trial), Ok(())) => {
                trial.works();
                false
            }
            (Some(trial), Err(reason)) => trial.fails(reason),
            (None, _) => false,
        }
    }

    /// Send the application's native calls, and what native screens show, to `phone`: the
    /// phone's features, through the app's shell. Only the first phone connected is used.
    pub fn connect(&self, phone: impl laranative::Bridge) {
        let phone: Arc<dyn laranative::Bridge> = Arc::new(phone);
        if self.phone.set(Arc::clone(&phone)).is_ok() {
            self.backend.connect(phone);
        }
    }

    /// Send a request from the webview to the application and return its response.
    ///
    /// The webview may send a full URL, such as `http://laravel.localhost/notes?page=2`, or just a
    /// path. This handler is the browser as far as the application is concerned: it keeps the
    /// cookies, and it tells the application which requests came from its own pages.
    pub async fn handle(&self, request: Request<Bytes>) -> Response<Bytes> {
        self.browser.handle(request).await
    }

    /// Send a request to the application, as [`handle`](NativeApp::handle) does, and give its
    /// body as it comes: for server-sent events and other responses that stream, which `handle`
    /// would wait for the end of. Redirects and native screens are the caller's.
    pub async fn stream(&self, request: Request<Bytes>) -> Response<backend::BodyStream> {
        self.browser.stream(request).await
    }

    /// The Laravel Rust application, to resolve its services or run work inside it; `None` when
    /// it's another framework's.
    #[cfg(feature = "laravel-rust")]
    pub fn application(&self) -> Option<&laravel::Application> {
        let backend: &dyn std::any::Any = self.backend.as_ref();
        backend.downcast_ref::<laravel_rust::LaravelRust>().map(|laravel| &laravel.application)
    }

    /// The phone's time in the background: run the application's listeners for
    /// [`laranative::background::RUN`], then its queued jobs, returning once both are done.
    ///
    /// # Errors
    ///
    /// Returns the first error a listener returns; the queued jobs run anyway.
    pub async fn run_in_background(&self) -> Result<(), ListenerError> {
        let listened = self.backend.dispatch_event(laranative::background::RUN.to_owned(), serde_json::json!({})).await;
        self.backend.work_queue().await;
        listened
    }

    /// Dispatch something that happened on the device to the application's listeners, and wait
    /// for them.
    ///
    /// # Errors
    ///
    /// Returns the first error a listener returns.
    pub async fn dispatch_native_event(&self, name: String, payload: serde_json::Value) -> Result<(), ListenerError> {
        self.backend.dispatch_event(name, payload).await
    }

    /// The directory the application runs from, with its `public`, `resources`, and `storage`.
    pub fn base_path(&self) -> &Path {
        &self.base_path
    }

    /// The URL the webview loads the application from.
    pub fn origin(&self) -> &str {
        self.browser.origin()
    }

    /// Whether `url` is on the application's origin, such as `http://laravel.localhost/notes`.
    ///
    /// Shells use this to keep the webview on the application: a link to anywhere else should
    /// open in the system browser instead.
    pub fn is_app_url(&self, url: &str) -> bool {
        self.browser.is_app_url(url)
    }

    /// What the app wrote down when it crashed, if it did since it last started: the panics, with
    /// when, where and their backtraces. It's in the log too; an app can show it or send it on.
    pub fn last_crash(&self) -> Option<&str> {
        self.last_crash.as_deref()
    }

    /// Act on a tap on a native screen: what [`laranative::view::ACTION`] says to do.
    pub async fn act_on_screen(&self, payload: serde_json::Value) {
        let Some(phone) = self.phone.get() else {
            tracing::error!("a native screen was tapped before the phone was connected");
            return;
        };
        screens::act(&self.browser, phone.as_ref(), payload, &|_| {}).await;
    }

    /// Run the phone function `function`, such as `View.Event`, for the shell.
    #[cfg(feature = "tauri")]
    pub(crate) async fn tell_phone(&self, function: &str, parameters: serde_json::Value) {
        let Some(phone) = self.phone.get() else {
            return;
        };
        if let Err(error) = phone.call(function, parameters).await {
            tracing::debug!(function, %error, "the phone didn't take the call");
        }
    }
}

fn prepare_files(base_path: &Path, bundle: Option<&Bundle>) -> Result<(), Error> {
    let files_error = |path: &Path| {
        let path = path.to_owned();
        move |source| Error::Files { path, source }
    };

    if let Some(bundle) = bundle {
        bundle.install(base_path).map_err(files_error(base_path))?;
    }

    for directory in ["storage/app", "storage/logs", "storage/framework", "public", "resources/views"] {
        let path = base_path.join(directory);
        std::fs::create_dir_all(&path).map_err(files_error(&path))?;
    }

    Ok(())
}
