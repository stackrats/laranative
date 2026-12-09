//! Native device features for a Laravel Rust application running inside a native app.
//!
//! The app's shell installs a [`Bridge`] when it starts. Outside a native app, such as when the
//! same application runs as a web server, every call returns [`Error::Unavailable`], so code can
//! fall back gracefully:
//!
//! ```no_run
//! # async fn store() -> laravel::Result<()> {
//! if laranative::is_available() {
//!     laranative::dialog::toast("Note saved").await?;
//! }
//! # Ok(())
//! # }
//! ```
//!
//! Each feature is a bridge function on the phone, called by name, such as `Dialog.Toast`, with its
//! parameters as JSON: the same on Android and iOS, and from Laravel Go.
//!
//! Native results that arrive later, such as which button of an alert was tapped, are dispatched
//! as a [`NativeEvent`] to the application's listeners.

#[cfg(feature = "laravel-rust")]
pub mod account;
pub mod audio;
pub mod background;
pub mod biometrics;
pub mod browser;
pub mod calendar;
pub mod camera;
pub mod clipboard;
#[cfg(feature = "laravel-rust")]
pub mod console;
pub mod contacts;
pub mod device;
pub mod dialog;
pub mod file;
pub mod geolocation;
pub mod haptics;
pub mod links;
pub mod microphone;
pub mod network;
pub mod notifications;
pub mod photos;
pub mod purchases;
pub mod push;
pub mod review;
pub mod scanner;
pub mod secure_storage;
pub mod share;
#[cfg(feature = "sync")]
pub mod sync;
pub mod system;
#[cfg(feature = "laravel-rust")]
pub mod tables;
#[cfg(feature = "laravel-rust")]
pub mod testing;
pub mod view;

use std::future::Future;
use std::pin::Pin;
use std::sync::OnceLock;

/// Where the phone reaches the app's server: a route of its own, and the token it's asked with, as
/// `Authorization: Bearer`. [`account::Account::remote`] makes one for the signed-in account.
#[cfg(feature = "laravel-rust")]
#[derive(Clone)]
pub struct Remote {
    pub(crate) url: String,
    pub(crate) bearer: Option<String>,
}

/// The token stays out of logs.
#[cfg(feature = "laravel-rust")]
impl std::fmt::Debug for Remote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Remote").field("url", &self.url).field("bearer", &self.bearer.as_ref().map(|_| "…")).finish()
    }
}

#[cfg(feature = "laravel-rust")]
impl Remote {
    /// The server's route, such as `https://example.com/api/sync/notes`.
    pub fn new(url: impl Into<String>) -> Self {
        Self { url: url.into(), bearer: None }
    }

    /// A token, sent as `Authorization: Bearer`, for the server's check of who's asking.
    #[must_use]
    pub fn bearer(mut self, token: impl Into<String>) -> Self {
        self.bearer = Some(token.into());
        self
    }

    /// A request to the route, with the token.
    pub(crate) fn post(&self) -> laravel::http::client::PendingRequest {
        let call = laravel::http::client::post(&self.url).timeout(std::time::Duration::from_secs(20));
        match &self.bearer {
            Some(token) => call.header("authorization", format!("Bearer {token}")),
            None => call,
        }
    }
}

use serde_json::Value;

/// Why a native call failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("native features aren't available: the application isn't running in a native app")]
    Unavailable,
    #[error("native function `{function}` failed ({code}): {message}")]
    Native { function: String, code: String, message: String },
    #[error("native function `{function}` returned an unexpected result: {details}")]
    UnexpectedResult { function: String, details: String },
}

/// A native call's future, as a [`Bridge`] returns it.
pub type Call = Pin<Box<dyn Future<Output = Result<Value, Error>> + Send>>;

/// Runs bridge functions on the device. The app's shell provides it.
pub trait Bridge: Send + Sync + 'static {
    /// Run the bridge function `function`, such as `Dialog.Toast`, with `parameters`.
    fn call(&self, function: &str, parameters: Value) -> Call;

    /// Whether the device can take calls now. A dev server's phone may come and go.
    fn is_connected(&self) -> bool {
        true
    }
}

static BRIDGE: OnceLock<Box<dyn Bridge>> = OnceLock::new();

/// Install the bridge for this process. Returns `false` if one was already installed.
pub fn install(bridge: impl Bridge) -> bool {
    BRIDGE.set(Box::new(bridge)).is_ok()
}

/// Another phone is on the other end of the bridge, such as when a different one connects to the
/// dev server: what's remembered about the last one, such as [`device::info`], is forgotten.
pub fn phone_changed() {
    device::forget();
}

/// Whether the application is running in a native app that can run bridge functions.
pub fn is_available() -> bool {
    BRIDGE.get().is_some_and(|bridge| bridge.is_connected())
}

/// Run a bridge function by name, such as `Dialog.Toast`, and return its result.
///
/// # Errors
///
/// Returns [`Error::Unavailable`] outside a native app, and [`Error::Native`] when the function
/// fails or doesn't exist on this device.
pub async fn call(function: &str, parameters: Value) -> Result<Value, Error> {
    match BRIDGE.get() {
        Some(bridge) if bridge.is_connected() => bridge.call(function, parameters).await,
        _ => Err(Error::Unavailable),
    }
}

/// Something that happened on the device, such as `LaraNative\Dialog\ButtonPressed`.
///
/// Listen for it like any other event:
///
/// ```ignore
/// #[listener]
/// pub async fn on_native_event(event: Event<laranative::NativeEvent>) -> laravel::Result<()> {
///     if event.is(laranative::dialog::BUTTON_PRESSED) { /* ... */ }
///     Ok(())
/// }
/// ```
#[derive(Debug, Clone)]
#[cfg_attr(feature = "laravel-rust", derive(laravel::event::Event))]
pub struct NativeEvent {
    /// The event's name, such as `LaraNative\Camera\PhotoTaken`.
    pub name: String,
    pub payload: Value,
}

impl NativeEvent {
    pub fn is(&self, name: &str) -> bool {
        self.name == name
    }

    /// A string in the payload, such as the `id` a call was given.
    pub fn string(&self, key: &str) -> Option<&str> {
        self.payload.get(key).and_then(Value::as_str)
    }

    /// An integer in the payload, such as an alert button's `index`.
    pub fn integer(&self, key: &str) -> Option<i64> {
        self.payload.get(key).and_then(Value::as_i64)
    }
}

/// LaraNative's service provider, for Laravel Rust apps: it reads LaraNative's settings from the
/// app's `.env`, such as the apps a website lets open its links ([`links::Associations`]), and
/// adds the [`laranative:*` commands](console) to the app's console.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(laranative::ServiceProvider);
/// })
/// ```
#[cfg(feature = "laravel-rust")]
pub struct ServiceProvider;

#[cfg(feature = "laravel-rust")]
impl laravel::foundation::ServiceProvider for ServiceProvider {
    fn config(&self, config: &mut laravel::config::Config, env: &laravel::config::Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut laravel::container::Registrar) {
        console::register(app.commands());
    }
}
