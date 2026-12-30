//! The dev console `laranative dev` serves at `/_laranative`: a Laravel Rust app with Vue pages,
//! through Inertia, as `laranative new --vue` makes an app's pages.
//!
//! It shows what the app does (requests, native calls, the phone's console, logs), the QR codes
//! that connect a phone and install LaraNative Dev, and the phones and emulators `adb` sees, with
//! a live preview of their screens and Chrome's DevTools for their webviews; the iPhones
//! plugged in; and on a Mac, the iOS simulators booted there, with a preview of their screens, view
//! only.
//!
//! The dev server keeps the plumbing: the phone's WebSocket, the app behind it, `adb`, and the
//! DevTools protocol. The console asks it for the rest through [`DevServer`], which the dev server
//! implements. The dev server mounts the console's routes, which are all under `/_laranative`,
//! and answers this computer only.
//!
//! The console's views and built assets are part of the crate, so `laranative` needs no Node:
//! [`install`] puts them on disk, as a phone app's bundle is, in a directory of their own that only
//! this run made, and [`configure`] runs the console from there. `npm run build` here rebuilds
//! them, into `public/_laranative/build`.

mod assets;
mod http;
mod routes;
pub mod sample;
mod server;

use std::io;
use std::path::Path;
use std::sync::Arc;

use include_dir::{Dir, include_dir};
use laravel::Application;
use laravel::config::Env;
use laravel::crypt::{Cipher, Encrypter};
use laravel::foundation::ApplicationBuilder;
use laravel::inertia;

pub use server::{DevApp, DevServer, Overview, Server};

/// Where the console's routes are.
pub const PATH: &str = "/_laranative";

static VIEWS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/resources/views");
static BUILD: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/public/_laranative/build");

/// The console, for `server`, run from `base_path`: the crate's own directory, or where
/// [`install`] put its files.
pub fn configure(server: Arc<dyn DevServer>, base_path: &Path) -> ApplicationBuilder {
    let public = base_path.join("public");
    let env: Env = [
        ("APP_NAME", "LaraNative dev console".to_owned()),
        ("APP_ENV", "production".to_owned()),
        ("APP_DEBUG", "false".to_owned()),
        // A new key each run: the console keeps nothing, and its session is in memory...
        ("APP_KEY", Encrypter::generate_key(Cipher::default())),
        ("APP_URL", "http://localhost".to_owned()),
        ("APP_BASE_PATH", base_path.display().to_string()),
        ("SESSION_DRIVER", "memory".to_owned()),
        ("CACHE_STORE", "memory".to_owned()),
        ("QUEUE_CONNECTION", "sync".to_owned()),
        ("BROADCAST_CONNECTION", "discard".to_owned()),
        ("INERTIA_SSR", "false".to_owned()),
        ("OTEL_SDK_DISABLED", "true".to_owned()),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value))
    .collect();

    let views_public = public.clone();
    // Not the app's `.env`, which is in the directory `laranative dev` runs in...
    Application::configure()
        .replace_env(env)
        .with_services(move |app| {
            app.instance_as::<dyn DevServer>(server);
        })
        .with_views(move |views, config| {
            let debug = config.app.debug;
            views.minijinja(move |environment| assets::register(environment, &views_public, debug));
        })
        .with_routing(|routing, _| {
            routing.web(routes::web);
        })
        .with_middleware(move |middleware, _| {
            // The names the dev server lets through, which it checks first: this computer's...
            middleware.trust_hosts(["localhost", "127.0.0.1", "[::1]"]);
            middleware.web(|web| {
                web.append(inertia::middleware(http::middleware::HandleInertiaRequests::new(public)));
            });
        })
}

/// The console's views and built assets, on disk for it to run from: see [`install`]. They're
/// removed when this is dropped, so keep it as long as the console runs.
#[derive(Debug)]
pub struct Installed(tempfile::TempDir);

impl Installed {
    /// The console's base path, for [`configure`].
    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

/// Put the console's views and built assets in a new directory of `root`, and return it.
///
/// The directory is this run's alone: made afresh, with a name nobody can guess, that only this
/// user can open. Nothing already in `root` is used, so another account on the computer can't
/// put scripts there for the console to serve, as it could in a shared temporary directory where
/// the files were looked for by name. `root` should be one where nobody else can rename what this
/// user puts in it, such as the system's temporary directory, or one of this user's own.
///
/// # Errors
///
/// Fails when the files can't be written.
pub fn install(root: &Path) -> io::Result<Installed> {
    // (`tempfile` makes it with a random name, failing rather than using one that's there...)
    let mut builder = tempfile::Builder::new();
    builder.prefix("laranative-dev-console-");
    // ...for this user only. (Windows's temporary directory is each user's own already.)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir_in(root)?;
    for (files, target) in [(&VIEWS, "resources/views"), (&BUILD, "public/_laranative/build")] {
        let target = dir.path().join(target);
        std::fs::create_dir_all(&target)?;
        files.extract(&target)?;
    }
    Ok(Installed(dir))
}
