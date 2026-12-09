//! LaraNative's native bridge: runs the phone's features for Rust, by name, and streams their
//! events back, on Android and iOS.
//!
//! The native side keeps one registry of bridge functions by name, such as `Dialog.Toast`: those
//! every app has, in this crate's Kotlin and Swift, and those of the plugins the app includes, which
//! register theirs through the same interface (`NativePlugin`). Every call goes through it, and
//! each function answers when it's done. A name belongs to whoever registered it first: LaraNative's
//! own, then each plugin's in order of the plugins' names, the same on both platforms. A plugin, LaraNative's own such as
//! the scanner or anyone else's, is a crate of its own, `laranative-plugin-<name>`, with an Android
//! library and a Swift package, which the app's `native/Cargo.toml` depends on. On Android, Tauri's
//! build includes its library and the bridge finds it with `ServiceLoader`; on iOS, the app's build
//! script (`laranative_build`) links its Swift package, with the list the bridge registers as the
//! app starts. None waits for a WebView. Desktops have no bridge functions yet: calls return
//! [`Error::Unsupported`].

use serde_json::Value;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Runtime};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("native bridge functions aren't available on this platform")]
    Unsupported,
    #[error("{message}")]
    Native { code: String, message: String },
    #[error("the native bridge failed: {0}")]
    Bridge(String),
}

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_laranative);

/// The bridge to the platform's native functions. The app manages it once the plugin is set up.
pub struct NativeBridge<R: Runtime> {
    #[cfg(mobile)]
    handle: tauri::plugin::PluginHandle<R>,
    #[cfg(desktop)]
    _runtime: std::marker::PhantomData<fn() -> R>,
}

#[cfg(mobile)]
impl<R: Runtime> NativeBridge<R> {
    /// Run the bridge function `function` with `parameters`, and return its result.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Native`] when the function doesn't exist, fails, or needs a plugin the app
    /// doesn't include.
    pub async fn call(&self, function: &str, parameters: Value) -> Result<Value, Error> {
        // Native screens' answers to taps: `View.Show` runs `viewShow`, and so on...
        if let Some(command) = function.strip_prefix(laranative_catalog::SCREEN_COMMANDS) {
            return self
                .handle
                .run_mobile_plugin_async::<Value>(&format!("view{command}"), parameters)
                .await
                .map_err(invoke_error);
        }

        // ...and every other function from the registry, by name: those every app has, and its
        // plugins'. Each answers when it's done, such as a picker once the owner has picked.
        #[derive(serde::Serialize)]
        struct Call<'a> {
            name: &'a str,
            parameters: Value,
        }

        let parameters = if parameters.is_null() { serde_json::json!({}) } else { parameters };
        self.handle
            .run_mobile_plugin_async("call", Call { name: function, parameters })
            .await
            .map_err(|error| not_installed(function, invoke_error(error)))
    }

    /// Whether the app may reach devices on the local network, such as a dev server on the same
    /// Wi-Fi. Where the phone requires it, this shows the system's prompt first ("Nearby devices"
    /// on Android, which the app declares as `android.permission.ACCESS_LOCAL_NETWORK`; iOS asks
    /// by itself on the first connection, with the app's `NSLocalNetworkUsageDescription`).
    ///
    /// # Errors
    ///
    /// Returns an error when the native side can't be reached.
    pub async fn local_network_access(&self) -> Result<bool, Error> {
        #[derive(serde::Deserialize)]
        struct Access {
            granted: bool,
        }

        self.handle
            .run_mobile_plugin_async::<Access>("localNetworkAccess", serde_json::json!({}))
            .await
            .map(|access| access.granted)
            .map_err(invoke_error)
    }

    /// Call `on_event` with each event's name and payload, such as an alert's button presses.
    ///
    /// # Errors
    ///
    /// Returns an error when the native side can't be reached.
    pub fn listen(&self, on_event: impl Fn(String, Value) + Send + Sync + 'static) -> Result<(), Error> {
        use tauri::ipc::{Channel, InvokeResponseBody};

        #[derive(serde::Deserialize)]
        struct Event {
            event: String,
            #[serde(default)]
            payload: Value,
        }

        let channel = Channel::new(move |body: InvokeResponseBody| {
            let event: Result<Event, _> = match body {
                InvokeResponseBody::Json(json) => serde_json::from_str(&json),
                InvokeResponseBody::Raw(bytes) => serde_json::from_slice(&bytes),
            };
            match event {
                Ok(event) => on_event(event.event, event.payload),
                Err(error) => tracing::error!(%error, "a native event couldn't be read"),
            }
            Ok(())
        });

        #[derive(serde::Serialize)]
        struct Listen {
            channel: Channel,
        }

        // Plugins' events come this way too: each sends its own, as the bridge's functions do.
        self.handle.run_mobile_plugin::<()>("listen", Listen { channel }).map_err(invoke_error)
    }
}

/// The code an error has when the registry has no such function, and the one it becomes when the
/// function is a plugin's the app doesn't include.
#[cfg(mobile)]
const FUNCTION_NOT_FOUND: &str = "FUNCTION_NOT_FOUND";
#[cfg(mobile)]
const NOT_INSTALLED: &str = "NOT_INSTALLED";

/// `error`, or, when the registry hasn't got `function` and it's one of LaraNative's own plugins',
/// how to add the plugin.
#[cfg(mobile)]
fn not_installed(function: &str, error: Error) -> Error {
    match error {
        Error::Native { code, .. }
            if code == FUNCTION_NOT_FOUND
                && let Some(plugin) =
                    laranative_catalog::feature_of(function).filter(|feature| feature.module().is_some()) =>
        {
            Error::Native {
                code: NOT_INSTALLED.to_owned(),
                message: format!(
                    "`{function}` needs the {} plugin: run `laranative plugin add {}`{}",
                    plugin.name,
                    plugin.name,
                    // ...which LaraNative Dev has, but for those whose work is the app's own.
                    if plugin.module().is_some_and(|module| !module.dev) {
                        ", and try it in a build of the app: LaraNative Dev hasn't got it"
                    } else {
                        ""
                    }
                ),
            }
        }
        error => error,
    }
}

#[cfg(desktop)]
impl<R: Runtime> NativeBridge<R> {
    /// Desktops have no bridge functions yet.
    ///
    /// # Errors
    ///
    /// Always [`Error::Unsupported`].
    #[allow(clippy::unused_async)]
    pub async fn call(&self, _function: &str, _parameters: Value) -> Result<Value, Error> {
        Err(Error::Unsupported)
    }

    /// Desktops don't restrict an app's local network traffic.
    ///
    /// # Errors
    ///
    /// Never.
    #[allow(clippy::unused_async)]
    pub async fn local_network_access(&self) -> Result<bool, Error> {
        Ok(true)
    }

    /// Desktops have no native events yet.
    ///
    /// # Errors
    ///
    /// Always [`Error::Unsupported`].
    pub fn listen(&self, _on_event: impl Fn(String, Value) + Send + Sync + 'static) -> Result<(), Error> {
        Err(Error::Unsupported)
    }
}

#[cfg(mobile)]
fn invoke_error(error: tauri::plugin::mobile::PluginInvokeError) -> Error {
    match error {
        tauri::plugin::mobile::PluginInvokeError::InvokeRejected(response) => Error::Native {
            code: response.code.unwrap_or_else(|| "UNKNOWN_ERROR".to_owned()),
            message: response.message.unwrap_or_default(),
        },
        error => Error::Bridge(error.to_string()),
    }
}

/// Extensions to reach the [`NativeBridge`] from the app, a window, or a webview.
pub trait NativeBridgeExt<R: Runtime> {
    fn native_bridge(&self) -> &NativeBridge<R>;
}

impl<R: Runtime, T: Manager<R>> NativeBridgeExt<R> for T {
    fn native_bridge(&self) -> &NativeBridge<R> {
        self.state::<NativeBridge<R>>().inner()
    }
}

/// Internal page used to initialize mobile plugins that require a platform webview.
pub const BOOTSTRAP_PATH: &str = "/_laranative/bootstrap";

/// Initialize the plugin, with a WebView or without one, and the plugins the app includes.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("laranative")
        .setup(move |app: &tauri::AppHandle<R>, api| {
            #[cfg(target_os = "android")]
            let handle = api.register_android_plugin("com.laranative.bridge", "LaraNativePlugin")?;
            #[cfg(target_os = "ios")]
            let handle = api.register_ios_plugin(init_plugin_laranative)?;
            // (Android's plugins register as its bridge starts, found by `ServiceLoader`.)
            #[cfg(target_os = "ios")]
            ios_plugins::register();
            #[cfg(mobile)]
            let bridge = NativeBridge { handle };
            #[cfg(desktop)]
            let bridge = {
                let _ = api;
                NativeBridge::<R> { _runtime: std::marker::PhantomData }
            };

            app.manage(bridge);
            Ok(())
        })
        .on_page_load(|webview, payload| {
            // The status bar's icons suit the system's theme, not the page under them: a dark page
            // on a phone in light mode would hide them. So each page that loads sets them, by its
            // `color-scheme` or `theme-color` meta tag...
            // ...and a page that holds a native screen shows it, while any other ends the screens.
            #[cfg(mobile)]
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                let handle = webview.native_bridge().handle.clone();
                let bootstrap = payload.url().path() == BOOTSTRAP_PATH;
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = handle.run_mobile_plugin_async::<Value>("viewPage", serde_json::json!({})).await
                    {
                        tracing::warn!("couldn't show the page's native screen: {error}");
                    }
                    if !bootstrap
                        && let Err(error) =
                            handle.run_mobile_plugin_async::<Value>("matchSystemBars", serde_json::json!({})).await
                    {
                        tracing::debug!("couldn't match the system bars to the page: {error}");
                    }
                });
            }
            #[cfg(desktop)]
            let _ = (webview, payload);
        })
        .build()
}

/// The plugins the app's build links on iOS, which the bridge's Swift registers as the app starts,
/// in order of their names.
#[cfg(target_os = "ios")]
mod ios_plugins {
    use std::ffi::{c_char, c_void};

    /// A plugin's entry, which its Swift package exports: it makes the plugin, and hands it over.
    type Entry = Option<unsafe extern "C" fn() -> *mut c_void>;

    unsafe extern "C" {
        /// The app's plugins' entries, then none: `laranative_build` writes the list into the app.
        fn laranative_plugin_entries() -> *const Entry;
        /// Their names, in the same order, then none.
        fn laranative_plugin_names() -> *const *const c_char;
        /// The bridge's Swift: makes and registers the plugin of each entry, under its name.
        fn laranative_bridge_add_plugins(entries: *const Entry, names: *const *const c_char);
    }

    pub(crate) fn register() {
        // SAFETY: all are C functions, two in the app's build and one in the bridge's Swift, and
        // both lists end with an empty entry, where the Swift stops.
        unsafe { laranative_bridge_add_plugins(laranative_plugin_entries(), laranative_plugin_names()) }
    }
}
