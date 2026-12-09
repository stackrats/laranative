//! The application itself, behind one boundary: its language and framework.
//!
//! LaraNative's shell is the same for every application: the webview and its browser (cookies,
//! redirects, Inertia), native screens, the bridge to the phone's features, crash logs, and the dev
//! server with its console. What differs is how the application starts, answers a request, and
//! hears of something that happened on the phone. A [`Framework`] starts an application, and the
//! [`Backend`] it starts does the rest.
//!
//! Laravel Rust is the first: an `ApplicationBuilder` is a [`Framework`] (the `laravel-rust`
//! feature, on by default). Another language plugs in here with no change to the shell: see
//! `docs/backends.md` for Laravel Go, whose applications are `net/http` handlers.

use std::any::Any;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use bytes::Bytes;
use http::{Request, Response};
use serde_json::Value;

use crate::Error;

/// A future a [`Backend`] returns.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A future a [`Framework`] returns, which stays on the thread that starts the app.
pub type LocalBoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// A response body as it comes, such as server-sent events, which may never end.
pub type BodyStream = futures_util::stream::BoxStream<'static, Bytes>;

/// An application, started: what the webview's requests and the phone's events go to.
///
/// (`Any`, so a framework's own API can reach its application: Laravel Rust's
/// `NativeApp::application`.)
pub trait Backend: Any + Send + Sync + 'static {
    /// Answer `request`, as the application's HTTP handler would.
    ///
    /// It arrives as a browser on the application's origin sends it: with the path alone as its
    /// URI, the application's `Host`, its cookies, and `Sec-Fetch-Site`. Redirects, cookies and
    /// native screens in the response are the shell's to handle.
    fn handle(&self, request: Request<Bytes>) -> BoxFuture<'_, Response<Bytes>>;

    /// Answer `request` as [`handle`](Backend::handle) does, with the body as it comes: for
    /// responses that stream, such as server-sent events. A backend that can't stream answers
    /// whole.
    fn handle_streaming(&self, request: Request<Bytes>) -> BoxFuture<'_, Response<BodyStream>> {
        use futures_util::StreamExt as _;

        Box::pin(async move {
            let (parts, body) = self.handle(request).await.into_parts();
            Response::from_parts(parts, futures_util::stream::once(async move { body }).boxed())
        })
    }

    /// Something happened on the phone, such as a photo taken (`name` is the event's, such as
    /// `LaraNative\Camera\PhotoTaken`): run the application's listeners for it, and
    /// finish when they have, so the page can reload after them.
    fn dispatch_event(&self, name: String, payload: Value) -> BoxFuture<'_, Result<(), ListenerError>>;

    /// Send the application's native calls, such as `Dialog.Toast`, to `phone`: the phone's own
    /// features, or the connected phone's over the dev server.
    fn connect(&self, phone: Arc<dyn laranative::Bridge>);

    /// Run the jobs waiting in the application's queue, returning once it's empty: the phone's
    /// time in the background may end soon after. An application whose queue runs elsewhere
    /// needn't.
    fn work_queue(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// How to start an application: Laravel Rust's `ApplicationBuilder`, or another language's.
pub trait Framework: 'static {
    /// Start the application, as `setup` says: ready for requests, its database migrated, and its
    /// queued jobs running beside its requests (a phone has no other process for a worker).
    fn start(self, setup: Setup) -> LocalBoxFuture<'static, Result<Arc<dyn Backend>, Error>>;
}

/// Where and how a [`Framework`] starts its application.
#[non_exhaustive]
pub struct Setup {
    /// The application's directory, with its `public`, `resources` and `storage`.
    pub base_path: PathBuf,
    /// The URL its pages are loaded from, such as `http://laravel.localhost` on a phone, or the
    /// computer's address on the network in dev mode.
    pub origin: String,
    /// Where it's running.
    pub mode: Mode,
    /// Variables the app sets, over the framework's defaults.
    pub env: Vec<(String, String)>,
}

/// Where an application runs.
#[non_exhaustive]
pub enum Mode {
    /// Inside the app, on the phone: on its own, with no outside services. The framework sets
    /// what that takes, such as SQLite in `storage/app` and a key of its own kept in `storage`.
    Phone,
    /// On this computer, for LaraNative Dev: with the project's own configuration, and its logs
    /// going to the dev console too.
    #[cfg(feature = "dev")]
    Dev {
        /// Where the application's logs go for the dev console, as a `tracing` layer.
        logs: crate::dev::LogLayer,
    },
}

/// A native event's listener failed.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ListenerError(pub String);
