//! An application in another language, as a [`Framework`]: a library with LaraNative's
//! application interface (`abi/laranative.h`, `docs/abi.md`), loaded into this process. Requests
//! go to it in memory, with no server and no open port. Laravel Go's is built with
//! `laranative.com/go/phone`.
//!
//! ```ignore
//! let native = NativeApp::start(LibraryApp::new("libapp.so"), options).await?;
//! ```
//!
//! An app's `native/src/lib.rs` names the one `laranative-build` built: [`built_library!`].

use std::collections::HashMap;
use std::ffi::{CStr, CString, OsString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use bytes::Bytes;
use http::{Request, Response, StatusCode};
use serde_json::{Value, json};

use crate::Error;
use crate::backend::{Backend, BodyStream, BoxFuture, Framework, ListenerError, LocalBoxFuture, Mode, Setup};

/// The version of the interface this shell implements: `LARANATIVE_ABI_VERSION`.
pub const ABI_VERSION: u32 = 1;

/// The versions of the interface this shell runs libraries of.
pub const ABI_VERSIONS: std::ops::RangeInclusive<u32> = 1..=ABI_VERSION;

/// An application in a library with LaraNative's application interface.
pub struct LibraryApp {
    library: Source,
}

enum Source {
    /// A shared library to load, by its path.
    Path(OsString),
    /// One linked into the app, as on iOS.
    Linked(Exports),
}

impl LibraryApp {
    /// The application in `library`: a path, or on Android the library's file name, such as
    /// `libapp.so`, which the app's own libraries are searched for.
    pub fn new(library: impl Into<OsString>) -> Self {
        Self { library: Source::Path(library.into()) }
    }

    /// The application `laranative-build` built, which it names as `LARANATIVE_APP_LIBRARY` at
    /// compile time: `LibraryApp::built(env!("LARANATIVE_APP_LIBRARY"))`. The dev server names a
    /// newer build in the same variable when it runs the app, as it rebuilds the library itself
    /// when the application's code changes.
    pub fn built(library: &str) -> Self {
        Self::new(std::env::var_os("LARANATIVE_APP_LIBRARY").unwrap_or_else(|| library.into()))
    }

    /// The application linked into the app, as a static library is on iOS: [`linked_exports!`].
    pub const fn linked(exports: Exports) -> Self {
        Self { library: Source::Linked(exports) }
    }
}

/// The application `laranative-build` built for this app: the library it names as
/// `LARANATIVE_APP_LIBRARY`, or on iOS the archive it linked in.
///
/// ```ignore
/// laranative_runtime::app! {
///     name: "Hello",
///     framework: laranative_runtime::built_library!(),
/// }
/// ```
#[macro_export]
macro_rules! built_library {
    () => {{
        #[cfg(target_os = "ios")]
        let app = $crate::library::LibraryApp::linked($crate::linked_exports!());
        #[cfg(not(target_os = "ios"))]
        let app = $crate::library::LibraryApp::built(env!("LARANATIVE_APP_LIBRARY"));
        app
    }};
}

/// The interface's functions, from the library linked into this app (on iOS, the static archive
/// `laranative-build` links): `LibraryApp::linked(linked_exports!())`.
#[macro_export]
macro_rules! linked_exports {
    () => {{
        use ::std::ffi::{c_char, c_int, c_void};
        unsafe extern "C" {
            fn laranative_abi_version() -> u32;
            fn laranative_start(setup: *const c_char) -> *mut c_char;
            fn laranative_handle(request: *const c_char, length: usize, response_length: *mut usize) -> *mut c_char;
            fn laranative_handle_stream(
                request: *const c_char,
                length: usize,
                id: u64,
                stream: $crate::library::StreamFn,
            );
            fn laranative_stream_cancel(id: u64);
            fn laranative_event(name: *const c_char, payload: *const c_char) -> *mut c_char;
            fn laranative_connect(call: $crate::library::CallFn, context: *mut c_void);
            fn laranative_answer(id: u64, result: *const c_char, outcome: c_int);
            fn laranative_work_queue();
            fn laranative_free(pointer: *mut c_void);
        }
        $crate::library::Exports {
            abi_version: laranative_abi_version,
            start: laranative_start,
            handle: laranative_handle,
            handle_stream: laranative_handle_stream,
            stream_cancel: laranative_stream_cancel,
            event: laranative_event,
            connect: laranative_connect,
            answer: laranative_answer,
            work_queue: laranative_work_queue,
            free: laranative_free,
        }
    }};
}

/// The shell's function the application's native calls go to (`laranative_call_fn`).
pub type CallFn = extern "C" fn(*mut c_void, u64, *const c_char, *const c_char);
/// The shell's function a streamed response goes to (`laranative_stream_fn`).
pub type StreamFn = extern "C" fn(u64, c_int, *const c_char, usize);

/// The library's functions: `abi/laranative.h`.
#[derive(Clone, Copy)]
#[allow(missing_docs, clippy::struct_field_names)]
pub struct Exports {
    pub abi_version: unsafe extern "C" fn() -> u32,
    pub start: unsafe extern "C" fn(*const c_char) -> *mut c_char,
    pub handle: unsafe extern "C" fn(*const c_char, usize, *mut usize) -> *mut c_char,
    pub handle_stream: unsafe extern "C" fn(*const c_char, usize, u64, StreamFn),
    pub stream_cancel: unsafe extern "C" fn(u64),
    pub event: unsafe extern "C" fn(*const c_char, *const c_char) -> *mut c_char,
    pub connect: unsafe extern "C" fn(CallFn, *mut c_void),
    pub answer: unsafe extern "C" fn(u64, *const c_char, c_int),
    pub work_queue: unsafe extern "C" fn(),
    pub free: unsafe extern "C" fn(*mut c_void),
}

impl Exports {
    /// The functions in `library`, once its version is one this shell runs.
    ///
    /// # Safety
    ///
    /// `library`'s functions with these names must have these types: it says it implements
    /// LaraNative's application interface by having them.
    unsafe fn load(library: &libloading::Library, path: &str) -> Result<Self, Error> {
        fn get<T: Copy>(library: &libloading::Library, path: &str, name: &str) -> Result<T, Error> {
            let symbol = format!("{name}\0");
            // SAFETY: the caller promises the function has this type.
            unsafe { library.get::<T>(symbol.as_bytes()) }.map(|function| *function).map_err(|_| {
                Error::Startup(format!(
                    "`{path}` isn't a LaraNative application: it has no `{name}` (abi/laranative.h)"
                ))
            })
        }

        let abi_version: unsafe extern "C" fn() -> u32 = get(library, path, "laranative_abi_version")?;
        // SAFETY: the function takes nothing.
        check_version(unsafe { abi_version() }, path)?;
        Ok(Self {
            abi_version,
            start: get(library, path, "laranative_start")?,
            handle: get(library, path, "laranative_handle")?,
            handle_stream: get(library, path, "laranative_handle_stream")?,
            stream_cancel: get(library, path, "laranative_stream_cancel")?,
            event: get(library, path, "laranative_event")?,
            connect: get(library, path, "laranative_connect")?,
            answer: get(library, path, "laranative_answer")?,
            work_queue: get(library, path, "laranative_work_queue")?,
            free: get(library, path, "laranative_free")?,
        })
    }

    /// The string the library returned, if any, freed.
    fn take(self, pointer: *mut c_char) -> Option<String> {
        if pointer.is_null() {
            return None;
        }
        // SAFETY: the library returns NUL-terminated strings it allocated, for us to free.
        let text = unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned();
        unsafe { (self.free)(pointer.cast()) };
        Some(text)
    }
}

/// Whether this shell runs a library of interface `version`, and if not, what to update.
fn check_version(version: u32, path: &str) -> Result<(), Error> {
    if ABI_VERSIONS.contains(&version) {
        return Ok(());
    }
    let update = if version > ABI_VERSION {
        "update laranative-runtime, which runs"
    } else {
        "rebuild it with a newer LaraNative (laranative.com/go for Laravel Go): this shell runs"
    };
    Err(Error::Startup(format!(
        "`{path}` implements version {version} of LaraNative's application interface: {update} versions {}-{}",
        ABI_VERSIONS.start(),
        ABI_VERSIONS.end()
    )))
}

/// An application in a library, started.
struct LibraryBackend {
    functions: Exports,
    runtime: tokio::runtime::Handle,
    /// A loaded library, kept loaded for as long as the application and any in-flight calls run.
    library: Option<Arc<libloading::Library>>,
}

impl Framework for LibraryApp {
    fn start(self, setup: Setup) -> LocalBoxFuture<'static, Result<Arc<dyn Backend>, Error>> {
        Box::pin(async move {
            // On this computer, for LaraNative Dev, it has the project's own `.env` and database;
            // its logs go to the terminal and the dev console as it prints them...
            let mode = if matches!(setup.mode, Mode::Phone) { "phone" } else { "dev" };
            let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
                Error::Startup("an application in a library needs a Tokio runtime to start in".to_owned())
            })?;

            let (functions, library, path) = match self.library {
                Source::Linked(exports) => {
                    // SAFETY: the function takes nothing.
                    check_version(unsafe { (exports.abi_version)() }, "the linked application")?;
                    (exports, None, "the linked application".to_owned())
                }
                Source::Path(file) => {
                    let path = file.to_string_lossy().into_owned();
                    // SAFETY: loading runs the library's initialisers, as Go's runtime and the
                    // application's own.
                    let library = unsafe { libloading::Library::new(&file) }
                        .map_err(|error| Error::Startup(format!("couldn't load the application `{path}`: {error}")))?;
                    // SAFETY: a library with these functions implements the interface.
                    let functions = unsafe { Exports::load(&library, &path) }?;
                    (functions, Some(Arc::new(library)), path)
                }
            };
            tracing::debug!(%path, "starting the application in its library");

            let setup = json!({ "base_path": setup.base_path, "origin": setup.origin, "env": setup.env, "mode": mode });
            let setup = CString::new(setup.to_string()).map_err(|error| Error::Startup(error.to_string()))?;
            // SAFETY: a NUL-terminated string, which the library only reads.
            let failed = unsafe { (functions.start)(setup.as_ptr()) };
            if let Some(message) = functions.take(failed) {
                return Err(Error::Boot(message));
            }

            Ok(Arc::new(LibraryBackend { functions, runtime, library }) as Arc<dyn Backend>)
        })
    }
}

impl Backend for LibraryBackend {
    fn handle(&self, request: Request<Bytes>) -> BoxFuture<'_, Response<Bytes>> {
        let functions = self.functions;
        let library = self.library.clone();
        Box::pin(async move {
            let raw = encode(request);
            // The handler may take a while, as a database query does: off the async threads...
            let answered = tokio::task::spawn_blocking(move || {
                let _library = library;
                let mut length = 0_usize;
                // SAFETY: `raw` is `raw.len()` bytes; the library returns `length` bytes it allocated.
                let pointer = unsafe { (functions.handle)(raw.as_ptr().cast(), raw.len(), &raw mut length) };
                if pointer.is_null() {
                    return Vec::new();
                }
                let response = unsafe { std::slice::from_raw_parts(pointer.cast::<u8>(), length) }.to_vec();
                unsafe { (functions.free)(pointer.cast()) };
                response
            })
            .await
            .unwrap_or_default();
            decode(&answered)
                .unwrap_or_else(|| plain(StatusCode::BAD_GATEWAY, "The application's response couldn't be read."))
        })
    }

    fn handle_streaming(&self, request: Request<Bytes>) -> BoxFuture<'_, Response<BodyStream>> {
        use futures_util::StreamExt as _;

        let (handle_stream, cancel) = (self.functions.handle_stream, self.functions.stream_cancel);
        let stream_library = self.library.clone();
        let cancel_library = self.library.clone();
        Box::pin(async move {
            let id = NEXT_STREAM.fetch_add(1, Ordering::Relaxed);
            let (head, headed) = tokio::sync::oneshot::channel();
            let (body, parts) = tokio::sync::mpsc::unbounded_channel();
            streams().insert(id, Stream { head: Some(head), body });

            let raw = encode(request);
            // The handler runs until the response ends, which for server-sent events may be never:
            // on a thread of its own...
            tokio::task::spawn_blocking(move || {
                let _library = stream_library;
                // SAFETY: `raw` is `raw.len()` bytes; `stream_from_library` has the type the
                // library expects, and lives for the process.
                unsafe { handle_stream(raw.as_ptr().cast(), raw.len(), id, stream_from_library) };
                streams().remove(&id);
            });

            let Ok(head) = headed.await else {
                return Response::from_parts(
                    plain(StatusCode::BAD_GATEWAY, "The application's response couldn't be read.").into_parts().0,
                    futures_util::stream::empty().boxed(),
                );
            };
            // ...which ends when the webview stops reading, as well as when the app ends it.
            let guard = CancelOnDrop { id, cancel, _library: cancel_library };
            let body = futures_util::stream::unfold((parts, guard), |(mut parts, guard)| async move {
                parts.recv().await.map(|part| (part, (parts, guard)))
            });
            head.map(|()| body.boxed())
        })
    }

    fn work_queue(&self) -> BoxFuture<'_, ()> {
        let work_queue = self.functions.work_queue;
        let library = self.library.clone();
        Box::pin(async move {
            // SAFETY: the library's function takes nothing, and returns once the queue is done.
            let _ = tokio::task::spawn_blocking(move || {
                let _library = library;
                unsafe { work_queue() };
            })
            .await;
        })
    }

    fn dispatch_event(&self, name: String, payload: Value) -> BoxFuture<'_, Result<(), ListenerError>> {
        let functions = self.functions;
        let library = self.library.clone();
        Box::pin(async move {
            let failed = tokio::task::spawn_blocking(move || {
                let _library = library;
                let name = CString::new(name).unwrap_or_default();
                let payload = CString::new(payload.to_string()).unwrap_or_default();
                // SAFETY: NUL-terminated strings, which the library only reads.
                functions.take(unsafe { (functions.event)(name.as_ptr(), payload.as_ptr()) })
            })
            .await
            .map_err(|error| ListenerError(error.to_string()))?;
            failed.map_or(Ok(()), |message| Err(ListenerError(message)))
        })
    }

    fn connect(&self, phone: Arc<dyn laranative::Bridge>) {
        // The library may call for as long as the process runs, so its context does too...
        let calls = Box::leak(Box::new(Calls {
            phone,
            runtime: self.runtime.clone(),
            answer: self.functions.answer,
            library: self.library.clone(),
        }));
        // SAFETY: `calls_from_library` has the type the library expects; `calls` lives for the process.
        unsafe { (self.functions.connect)(calls_from_library, std::ptr::from_mut(calls).cast()) };
    }
}

/// Where an application's native calls go: the phone, through the shell.
struct Calls {
    phone: Arc<dyn laranative::Bridge>,
    runtime: tokio::runtime::Handle,
    answer: unsafe extern "C" fn(u64, *const c_char, c_int),
    /// Keeps the library loaded for as long as callbacks can answer it.
    library: Option<Arc<libloading::Library>>,
}

/// A native call from the application, which waits for its answer.
extern "C" fn calls_from_library(context: *mut c_void, id: u64, function: *const c_char, parameters: *const c_char) {
    // SAFETY: the context is the `Calls` `connect` passed, which lives for the process.
    let Some(calls) = (unsafe { context.cast::<Calls>().as_ref() }) else {
        return;
    };
    if function.is_null() || parameters.is_null() {
        return;
    }
    // SAFETY: the library passes NUL-terminated strings, valid for this call.
    let function = unsafe { CStr::from_ptr(function) }.to_string_lossy().into_owned();
    let parameters = unsafe { CStr::from_ptr(parameters) }.to_string_lossy();
    let parameters = serde_json::from_str(&parameters).unwrap_or(Value::Null);

    let (phone, answer, library) = (Arc::clone(&calls.phone), calls.answer, calls.library.clone());
    calls.runtime.spawn(async move {
        let _library = library;
        let (result, outcome) = match phone.call(&function, parameters).await {
            Ok(value) => (value, 0),
            Err(laranative::Error::Unavailable) => (Value::Null, 2),
            Err(laranative::Error::Native { function, code, message }) => {
                (json!({ "function": function, "code": code, "message": message }), 1)
            }
            Err(error) => (json!({ "function": function, "code": "BRIDGE", "message": error.to_string() }), 1),
        };
        let result = CString::new(result.to_string()).unwrap_or_default();
        // SAFETY: a NUL-terminated string, which the library copies.
        unsafe { answer(id, result.as_ptr(), outcome) };
    });
}

/// A streamed response from the application, as it comes: its head, once, then its body's parts.
struct Stream {
    head: Option<tokio::sync::oneshot::Sender<Response<()>>>,
    body: tokio::sync::mpsc::UnboundedSender<Bytes>,
}

static NEXT_STREAM: AtomicU64 = AtomicU64::new(1);

fn streams() -> std::sync::MutexGuard<'static, HashMap<u64, Stream>> {
    static STREAMS: OnceLock<Mutex<HashMap<u64, Stream>>> = OnceLock::new();
    STREAMS.get_or_init(Mutex::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A part of a streamed response, from the application: its head (`kind` 0), a part of its body (1), or
/// its end (2).
extern "C" fn stream_from_library(id: u64, kind: c_int, data: *const c_char, length: usize) {
    let bytes = if data.is_null() || length == 0 {
        Bytes::new()
    } else {
        // SAFETY: the library passes `length` bytes at `data`, valid for this call.
        Bytes::copy_from_slice(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) })
    };
    let mut streams = streams();
    match kind {
        0 => {
            let head = decode(&bytes).map(|response| response.map(|_| ()));
            if let (Some(stream), Some(head)) = (streams.get_mut(&id), head)
                && let Some(sender) = stream.head.take()
            {
                let _ = sender.send(head);
            }
        }
        1 => {
            if let Some(stream) = streams.get(&id) {
                let _ = stream.body.send(bytes);
            }
        }
        _ => {
            streams.remove(&id);
        }
    }
}

/// Cancels the application's stream when the webview stops reading it.
struct CancelOnDrop {
    id: u64,
    cancel: unsafe extern "C" fn(u64),
    /// Keeps the library loaded until after `cancel` returns in `Drop`.
    _library: Option<Arc<libloading::Library>>,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        // SAFETY: the library's function takes the stream's id; a stream that ended is ignored.
        unsafe { (self.cancel)(self.id) };
    }
}

/// `request`, as HTTP/1.1, with its body.
fn encode(request: Request<Bytes>) -> Vec<u8> {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path_and_query().map_or("/", |path| path.as_str());
    let mut raw = format!("{} {path} HTTP/1.1\r\n", parts.method).into_bytes();
    for (name, value) in &parts.headers {
        if name == http::header::CONTENT_LENGTH || name == http::header::TRANSFER_ENCODING {
            continue;
        }
        raw.extend_from_slice(name.as_str().as_bytes());
        raw.extend_from_slice(b": ");
        raw.extend_from_slice(value.as_bytes());
        raw.extend_from_slice(b"\r\n");
    }
    raw.extend_from_slice(format!("content-length: {}\r\n\r\n", body.len()).as_bytes());
    raw.extend_from_slice(&body);
    raw
}

/// An HTTP/1.1 response, with its body.
fn decode(raw: &[u8]) -> Option<Response<Bytes>> {
    let mut headers = [httparse::EMPTY_HEADER; 128];
    let mut parsed = httparse::Response::new(&mut headers);
    let httparse::Status::Complete(offset) = parsed.parse(raw).ok()? else {
        return None;
    };
    let mut response = Response::builder().status(parsed.code?);
    for header in parsed.headers.iter() {
        response = response.header(header.name, header.value);
    }
    response.body(Bytes::copy_from_slice(&raw[offset..])).ok()
}

fn plain(status: StatusCode, message: &'static str) -> Response<Bytes> {
    let mut response = Response::new(Bytes::from_static(message.as_bytes()));
    *response.status_mut() = status;
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_responses_cross_as_http() {
        let request = Request::post("/notes?draft=1")
            .header(http::header::HOST, "laravel.localhost")
            .header(http::header::COOKIE, "session=abc")
            .body(Bytes::from_static(b"title=Falls"))
            .unwrap();
        assert_eq!(
            String::from_utf8(encode(request)).unwrap(),
            "POST /notes?draft=1 HTTP/1.1\r\nhost: laravel.localhost\r\ncookie: session=abc\r\ncontent-length: 11\r\n\r\ntitle=Falls"
        );

        let response = decode(
            b"HTTP/1.1 302 Found\r\nLocation: /notes\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\nContent-Length: 2\r\n\r\nok",
        )
        .unwrap();
        assert_eq!(response.status(), StatusCode::FOUND);
        assert_eq!(response.headers()[http::header::LOCATION], "/notes");
        assert_eq!(response.headers().get_all(http::header::SET_COOKIE).iter().count(), 2);
        assert_eq!(response.body(), "ok");
    }
}
