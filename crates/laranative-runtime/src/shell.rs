//! The phone app's shell, in this crate rather than in each app. An app's `native/src/lib.rs` is
//! [`app!`](crate::app!), which calls this, so what LaraNative improves reaches an app with the
//! crate's next version, with nothing in the app to rewrite.
//!
//! ```ignore
//! laranative_runtime::app! {
//!     name: "Notes",
//!     framework: app::configure(),
//! }
//! ```

use std::path::PathBuf;
use std::sync::Arc;

use tauri::Manager;

use crate::backend::Framework;
use crate::{Bundle, NativeApp, Options};

/// The scheme the webview loads the application from, as `http://laravel.localhost`.
pub const SCHEME: &str = "laravel";

/// A LaraNative phone app: its name, the files it carries, and where it opens.
#[derive(Debug, Clone, Copy)]
#[must_use]
pub struct Shell {
    name: &'static str,
    package: &'static str,
    bundle: Option<Bundle>,
    start: Option<&'static str>,
    native_only: bool,
    settings: &'static str,
    #[cfg_attr(not(feature = "updates"), allow(dead_code))]
    updates: Option<&'static str>,
}

impl Shell {
    /// The app called `name`, whose Cargo package (for its log's tag) is `package`.
    pub const fn new(name: &'static str, package: &'static str) -> Self {
        Self { name, package, bundle: None, start: None, native_only: false, settings: "[]", updates: None }
    }

    /// The app's own settings, which `laranative-build` builds in from its `.env`: its `NATIVE_*`
    /// keys, and its languages. They're JSON pairs, given to the app's Laravel over its defaults as
    /// it starts.
    pub const fn settings(mut self, settings: &'static str) -> Self {
        self.settings = settings;
        self
    }

    /// Where the app looks for updates over the air, which `laranative-build` builds in from its
    /// `native/updates.json`: JSON. It's for the runtime's `updates` feature, and nothing without.
    pub const fn updates(mut self, updates: Option<&'static str>) -> Self {
        self.updates = updates;
        self
    }

    /// The web files, views and language files the app carries, which it installs into its data
    /// directory.
    pub const fn bundle(mut self, bundle: Bundle) -> Self {
        self.bundle = Some(bundle);
        self
    }

    /// Open on the app's native screens at `path` on phones, rather than on a page.
    pub const fn start_on_screen(mut self, path: &'static str) -> Self {
        self.start = Some(path);
        self
    }

    /// No webview: native screens only (`--native-only`), on Android and iOS. The views still go
    /// with the app, for the screens' templates, and the web files the screens show, such as
    /// images.
    pub const fn native_only(mut self) -> Self {
        self.native_only = true;
        self
    }

    /// How the app runs Laravel: from `data_dir`, at the webview's origin, with its name.
    pub fn options(&self, data_dir: PathBuf) -> Options {
        let mut options = Options::new(data_dir, crate::tauri::origin(SCHEME))
            .env("APP_NAME", self.name)
            .env("APP_DEBUG", cfg!(debug_assertions).to_string());
        for (key, value) in serde_json::from_str::<Vec<(String, String)>>(self.settings).unwrap_or_default() {
            options = options.env(key, value);
        }
        #[cfg(feature = "updates")]
        if let Some(updates) = self.updates.and_then(crate::updates::Updates::from_build) {
            options = options.updates(updates);
        }
        match self.bundle {
            Some(bundle) => options.bundle(bundle),
            None => options,
        }
    }

    /// Run the app, starting its application with `framework`, as Tauri's `context` describes it.
    ///
    /// # Panics
    ///
    /// When Tauri can't run the app: a phone app has nowhere to report it but its log.
    pub fn run<F: Framework>(self, framework: impl Fn() -> F + Send + 'static, context: tauri::Context<tauri::Wry>) {
        init_logging(self.package);

        let builder = tauri::Builder::default();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let builder =
            if self.native_only { crate::tauri::init_native(builder) } else { crate::tauri::init(builder, SCHEME) };
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let builder = crate::tauri::init(builder, SCHEME);

        builder
            .setup(move |app| {
                let origin = crate::tauri::origin(SCHEME);
                let started = std::time::Instant::now();
                let options = self.options(app.path().app_data_dir()?);
                let native = Arc::new(tauri::async_runtime::block_on(NativeApp::start(framework(), options))?);
                tracing::info!(
                    elapsed = ?started.elapsed(),
                    base_path = %native.base_path().display(),
                    %origin,
                    "the app is running in-process"
                );
                app.manage(Arc::clone(&native));
                crate::tauri::connect(app.handle(), &native);

                #[cfg(any(target_os = "android", target_os = "ios"))]
                if let Some(path) = self.start {
                    crate::tauri::launch_native(app, "main", &native, path)?;
                    return Ok(());
                }
                let window = crate::tauri::window(app, "main", &native)?;
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                let window = window.title(self.name).inner_size(420.0, 820.0);
                let _window = window.build()?;

                // Smoke tests drive the page with a script, as `LARANATIVE_EVAL="..." cargo run`...
                #[cfg(debug_assertions)]
                if let Ok(script) = std::env::var("LARANATIVE_EVAL") {
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                        if let Err(error) = _window.eval(&script) {
                            tracing::error!(%error, "evaluating LARANATIVE_EVAL failed");
                        }
                    });
                }
                Ok(())
            })
            .run(context)
            .expect("error while running the application");
    }
}

/// Logging, to where the platform keeps it: Android's logcat and iOS's unified log, tagged with the
/// app's package; the terminal elsewhere. `RUST_LOG` overrides what's logged. Panics are logged too.
pub fn init_logging(package: &'static str) {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let default = if cfg!(debug_assertions) { "info,laranative_runtime=debug" } else { "info" };
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default));

    // Android's logcat, without colour codes, which it shows as text...
    #[cfg(target_os = "android")]
    let output = paranoid_android::layer(package).with_ansi(false);
    // ...iOS's unified log, which Xcode and Console.app show...
    #[cfg(target_os = "ios")]
    let output = tracing_oslog::OsLogger::new(package, "default");
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let output = {
        let _ = package;
        tracing_subscriber::fmt::layer()
    };

    let _ = tracing_subscriber::registry().with(filter).with(output).try_init();
    static PANIC_HOOK: std::sync::Once = std::sync::Once::new();
    PANIC_HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            tracing::error!("{panic}");
            previous(panic);
        }));
    });
}

/// The phone app, in an app's `native/src/lib.rs`: its name, and how its application starts.
///
/// ```ignore
/// laranative_runtime::app! {
///     name: "Notes",
///     framework: app::configure(),
/// }
/// ```
///
/// - `framework` is evaluated each time the application starts: Laravel Rust's
///   `app::configure()`, or `laranative_runtime::built_library!()` for an application in another
///   language (Laravel Go), as a library.
/// - `start: "/"` opens on the app's native screens at that path on phones, rather than a page.
/// - `native_only: true` builds Android and iOS with no webview when the crate's `native-only`
///   feature is on: the views, for screens written as templates, and `public`'s files, such as
///   images, without the frontend's build.
///
/// It defines `run`, the mobile entry point, and the background work's entry (`background!`).
#[macro_export]
macro_rules! app {
    (name: $name:expr, framework: $framework:expr $(, start: $start:expr)? $(, native_only: $native_only:tt)? $(,)?) => {
        $crate::__app_bundle!($($native_only)?);

        fn __laranative_shell() -> $crate::shell::Shell {
            let shell = $crate::shell::Shell::new($name, env!("CARGO_PKG_NAME"))
                .settings(match option_env!("LARANATIVE_PHONE_SETTINGS") {
                    Some(settings) => settings,
                    None => "[]",
                })
                .updates(option_env!("LARANATIVE_UPDATES"));
            $(let shell = shell.start_on_screen($start);)?
            $crate::__app_shell!(shell $(, $native_only)?)
        }

        $crate::background!(|data_dir| async move {
            $crate::shell::init_logging(env!("CARGO_PKG_NAME"));
            $crate::NativeApp::start($framework, __laranative_shell().options(data_dir).in_background()).await
        });

        #[cfg_attr(mobile, tauri::mobile_entry_point)]
        pub fn run() {
            __laranative_shell().run(|| $framework, tauri::generate_context!());
        }
    };
}

/// The web files, views and language files an app carries: `app!`'s. An Android or iOS build with
/// no webview carries the views its screens' templates are, and of the web files, those its screens
/// show, such as images: not the frontend's build.
#[doc(hidden)]
#[macro_export]
macro_rules! __app_bundle {
    () => {
        static __LARANATIVE_PUBLIC: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../public");
        $crate::__app_views!();
    };
    (true) => {
        #[cfg(not(all(any(target_os = "android", target_os = "ios"), feature = "native-only")))]
        static __LARANATIVE_PUBLIC: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../public");
        // (Of the web files, those its screens show: `public` without the frontend's build, which
        // `laranative_build` copies.)
        #[cfg(all(any(target_os = "android", target_os = "ios"), feature = "native-only"))]
        static __LARANATIVE_PUBLIC: include_dir::Dir = include_dir::include_dir!("$OUT_DIR/public");
        $crate::__app_views!();
    };
}

/// The views an app carries. A Laravel Go app embeds its own, and reads them from disk only in a
/// debug build, for edits to show (`laranative run --watch`): its release build carries them once,
/// in Go. (`laranative_build::go_app` sets `laranative_embedded_views`.)
#[doc(hidden)]
#[macro_export]
macro_rules! __app_views {
    () => {
        #[cfg(any(debug_assertions, not(laranative_embedded_views)))]
        static __LARANATIVE_VIEWS: include_dir::Dir =
            include_dir::include_dir!("$CARGO_MANIFEST_DIR/../resources/views");
        #[cfg(all(not(debug_assertions), laranative_embedded_views))]
        static __LARANATIVE_VIEWS: include_dir::Dir = include_dir::Dir::new("", &[]);
        $crate::__app_translations!();
    };
}

/// The language files an app carries: its `lang/`, once it has one, which
/// `laranative_build::rust_app` says with `laranative_lang`. A Laravel Go app has its own compiled
/// in.
#[doc(hidden)]
#[macro_export]
macro_rules! __app_translations {
    () => {
        #[cfg(laranative_lang)]
        static __LARANATIVE_LANG: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../lang");
        #[cfg(not(laranative_lang))]
        static __LARANATIVE_LANG: include_dir::Dir = include_dir::Dir::new("", &[]);
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __app_shell {
    ($shell:ident) => {
        $shell.bundle($crate::Bundle::new(&__LARANATIVE_PUBLIC, &__LARANATIVE_VIEWS).translations(&__LARANATIVE_LANG))
    };
    ($shell:ident, true) => {{
        let shell = $crate::__app_shell!($shell);
        #[cfg(all(any(target_os = "android", target_os = "ios"), feature = "native-only"))]
        let shell = shell.native_only();
        shell
    }};
}
