//! The dev server's native calls, each run for the connection it came on.
//!
//! A call is bound to its connection as it arrives: the dev server it came from, which its files
//! move to and from, and that dev server's secure storage. Connecting to another dev server, or
//! again to the same one, can't hand it someone else's. When its connection ends, the calls still
//! running for it stop, and an answer that comes after that is dropped: the laptop has already
//! given up on it, and the next connection never asked.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::future::BoxFuture;
use laranative_dev_protocol::{CallError, ConnectLink, ToHost};
use serde_json::Value;
use tauri_plugin_laranative::Error;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::files;

/// What a call runs on: the phone's native functions, and the folders its files are in.
pub(crate) trait Device: Send + Sync + 'static {
    /// Run the native function `function`.
    fn call(&self, function: &str, parameters: Value) -> BoxFuture<'_, Result<Value, Error>>;

    /// Where files from the dev server are downloaded to.
    fn cache_dir(&self) -> PathBuf;

    /// The folders native code makes files in: see [`files::made_here`].
    fn made_here(&self) -> Vec<PathBuf>;
}

/// One connection to a dev server, a WebSocket from opening to closing, as it was when it opened.
pub(crate) struct Session {
    /// Which connection this is: each socket, reconnecting to the same dev server too, is a new one.
    pub(crate) generation: u64,
    /// The dev server, which files move to and from.
    pub(crate) link: ConnectLink,
    /// The dev server's origin, as the owner said yes to it (not its address through USB): its
    /// app's secure storage is kept apart under it.
    pub(crate) storage: String,
    outgoing: mpsc::UnboundedSender<ToHost>,
    ended: AtomicBool,
}

impl Session {
    pub(crate) fn new(
        generation: u64,
        link: ConnectLink,
        storage: String,
        outgoing: mpsc::UnboundedSender<ToHost>,
    ) -> Arc<Self> {
        Arc::new(Self { generation, link, storage, outgoing, ended: AtomicBool::new(false) })
    }

    /// Send `message` to the dev server, unless the connection has ended: whether it went.
    pub(crate) fn send(&self, message: ToHost) -> bool {
        !self.has_ended() && self.outgoing.send(message).is_ok()
    }

    pub(crate) fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    /// The connection is over: nothing more goes to the dev server through it.
    pub(crate) fn end(&self) {
        self.ended.store(true, Ordering::Release);
    }
}

/// The calls running for one connection. Dropping it ends the connection, and stops them.
pub(crate) struct Calls<D: Device> {
    device: Arc<D>,
    session: Arc<Session>,
    running: JoinSet<()>,
}

impl<D: Device> Calls<D> {
    pub(crate) fn new(device: Arc<D>, session: Arc<Session>) -> Self {
        Self { device, session, running: JoinSet::new() }
    }

    /// Run the dev server's call `id`, and answer it on this connection.
    pub(crate) fn start(&mut self, id: u64, function: String, parameters: Value) {
        let (device, session) = (Arc::clone(&self.device), Arc::clone(&self.session));
        self.running.spawn(async move {
            let (value, error) = match run(&*device, &session, &function, parameters).await {
                Ok(value) => (Some(value), None),
                Err(error) => (None, Some(error)),
            };
            // An answer after the connection ended goes nowhere...
            session.send(ToHost::Result { id, value, error });
        });
    }

    /// Wait for one of the calls to finish, so finished ones aren't kept; while none are running,
    /// never.
    pub(crate) async fn finished(&mut self) {
        if self.running.join_next().await.is_none() {
            std::future::pending::<()>().await;
        }
    }
}

impl<D: Device> Drop for Calls<D> {
    fn drop(&mut self) {
        self.session.end();
        self.running.abort_all();
    }
}

async fn run<D: Device>(
    device: &D,
    session: &Session,
    function: &str,
    mut parameters: Value,
) -> Result<Value, CallError> {
    // The demo opens without the questions a dev server gets, so it may do less...
    if app::demo::is(&session.link) && !app::demo::may_call(function) {
        return Err(CallError {
            code: "NOT_IN_THE_DEMO".to_owned(),
            message: format!("LaraNative Dev doesn't let the demo call {function}."),
        });
    }
    // Each dev server's secure storage is its own: another's app, or LaraNative Dev's own, can't
    // read what this one's keeps...
    if function.starts_with("SecureStorage.") {
        keep_apart(&session.storage, &mut parameters);
    }
    // Files the call names are the laptop's: native code gets downloaded copies, and the laptop
    // gets uploaded copies of those the result names, as long as native code made them, rather than
    // the call naming them...
    let cache = device.cache_dir();
    files::fetch_offered(&session.link, &cache, &mut parameters).await;
    // ...and a file the dev server copies or moves stays among those: it can't touch LaraNative
    // Dev's own data, such as the servers it's approved...
    if function == "File.Copy" || function == "File.Move" {
        let folders = files::movable(&cache, device.made_here());
        let within = ["from", "to"].iter().all(|key| {
            parameters.get(*key).and_then(Value::as_str).is_some_and(|path| files::is_within(path, &folders))
        });
        if !within {
            return Err(CallError {
                code: "FILE_REFUSED".to_owned(),
                message: "In LaraNative Dev, a dev server copies and moves only the files native code made, and its \
                          own."
                    .to_owned(),
            });
        }
    }
    let given = laranative_dev_protocol::strings(&parameters);
    match device.call(function, parameters).await {
        Ok(mut value) => {
            // Its connection ended while it ran: its files go to no dev server...
            if session.has_ended() {
                return Ok(value);
            }
            let _ = files::send_local(&session.link, &device.made_here(), &given, &mut value).await;
            Ok(value)
        }
        Err(Error::Native { code, mut message }) => {
            // A plugin of the app's own, which LaraNative Dev doesn't have...
            if code == "FUNCTION_NOT_FOUND" {
                message.push_str(
                    " LaraNative Dev has LaraNative's own plugins, not the app's: `laranative run android` (or `run \
                     ios`) builds the app with its own.",
                );
            }
            Err(CallError { code, message })
        }
        Err(error) => Err(CallError { code: "BRIDGE".to_owned(), message: error.to_string() }),
    }
}

/// Put a secure storage call's key under the connected dev server's `storage` origin, so it's
/// apart from every other dev server's, and from LaraNative Dev's own.
fn keep_apart(storage: &str, parameters: &mut Value) {
    if let Some(key) = parameters.get_mut("key")
        && let Some(name) = key.as_str()
    {
        *key = Value::String(format!("laranative-dev {storage} {name}"));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Mutex;
    use std::time::Duration;

    use tokio::sync::{Notify, oneshot};

    use super::*;
    use crate::files::tests::Scratch;

    /// A phone whose native functions run on their own, as the real ones do, and answer
    /// `{ "path": … }`: the path of a file native code made, if it was given one. Held, they wait to
    /// be let go.
    struct FakePhone {
        folder: PathBuf,
        made: Option<PathBuf>,
        held: bool,
        calls: Mutex<Vec<(String, Value)>>,
        go: Arc<Notify>,
        finished: Arc<AtomicBool>,
    }

    impl FakePhone {
        fn new(folder: &Path, held: bool) -> Self {
            Self {
                folder: folder.to_owned(),
                made: None,
                held,
                calls: Mutex::new(Vec::new()),
                go: Arc::new(Notify::new()),
                finished: Arc::new(AtomicBool::new(false)),
            }
        }

        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }

        fn has_finished(&self) -> bool {
            self.finished.load(Ordering::Acquire)
        }
    }

    impl Device for FakePhone {
        fn call(&self, function: &str, parameters: Value) -> BoxFuture<'_, Result<Value, Error>> {
            self.calls.lock().unwrap().push((function.to_owned(), parameters));
            let path = self.made.as_ref().map_or(Value::Null, |path| Value::String(path.display().to_string()));
            let (held, go, finished) = (self.held, Arc::clone(&self.go), Arc::clone(&self.finished));
            // The native side: it carries on whatever becomes of the call that's waiting for it...
            let (answer, answered) = oneshot::channel();
            tokio::spawn(async move {
                if held {
                    go.notified().await;
                }
                finished.store(true, Ordering::Release);
                let _ = answer.send(serde_json::json!({ "path": path }));
            });
            Box::pin(async move { answered.await.map_err(|_| Error::Bridge("the native side went away".to_owned())) })
        }

        fn cache_dir(&self) -> PathBuf {
            self.folder.join("cache")
        }

        fn made_here(&self) -> Vec<PathBuf> {
            let made = self.folder.join("cache/laranative");
            std::fs::create_dir_all(&made).unwrap();
            vec![made.canonicalize().unwrap()]
        }
    }

    fn session(generation: u64, address: &str) -> (Arc<Session>, mpsc::UnboundedReceiver<ToHost>) {
        let (outgoing, received) = mpsc::unbounded_channel();
        let link = ConnectLink::new(address.parse().unwrap(), "token");
        let storage = link.url.origin().ascii_serialization();
        (Session::new(generation, link, storage, outgoing), received)
    }

    async fn eventually(condition: impl Fn() -> bool) {
        for _ in 0..200 {
            if condition() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the condition never held");
    }

    #[test]
    fn each_dev_servers_secure_storage_is_its_own() {
        let mut parameters = serde_json::json!({ "key": "laranative.account", "value": "token" });
        keep_apart("http://192.168.1.20:8000", &mut parameters);
        assert_eq!(parameters["key"], "laranative-dev http://192.168.1.20:8000 laranative.account");
        assert_eq!(parameters["value"], "token");

        let mut other = serde_json::json!({ "key": "laranative.account" });
        keep_apart("http://203.0.113.9:8000", &mut other);
        assert_ne!(other["key"], parameters["key"]);
        // A call without a key is left to fail as it would...
        let mut keyless = serde_json::json!({ "value": "x" });
        keep_apart("http://192.168.1.20:8000", &mut keyless);
        assert_eq!(keyless, serde_json::json!({ "value": "x" }));
    }

    #[tokio::test]
    async fn a_call_keeps_the_connection_it_came_on() {
        let folder = Scratch::new("calls-kept");
        let phone = Arc::new(FakePhone::new(folder.path(), false));
        let (first, mut first_answers) = session(1, "http://192.168.1.20:8000");
        let mut first_calls = Calls::new(Arc::clone(&phone), first);
        // Another dev server connects while the first's calls are still arriving...
        let (second, mut second_answers) = session(2, "http://192.168.1.30:8000");
        let mut second_calls = Calls::new(Arc::clone(&phone), second);

        first_calls.start(7, "SecureStorage.Get".to_owned(), serde_json::json!({ "key": "account" }));
        second_calls.start(7, "SecureStorage.Get".to_owned(), serde_json::json!({ "key": "account" }));
        let first_answer = tokio::time::timeout(Duration::from_secs(5), first_answers.recv()).await.unwrap();
        let second_answer = tokio::time::timeout(Duration::from_secs(5), second_answers.recv()).await.unwrap();
        assert!(matches!(first_answer, Some(ToHost::Result { id: 7, error: None, .. })), "{first_answer:?}");
        assert!(matches!(second_answer, Some(ToHost::Result { id: 7, error: None, .. })), "{second_answer:?}");

        // Each ran with its own dev server's storage, and answered on its own connection...
        let keys: Vec<Value> = phone.calls().into_iter().map(|(_, parameters)| parameters["key"].clone()).collect();
        assert!(keys.contains(&"laranative-dev http://192.168.1.20:8000 account".into()), "{keys:?}");
        assert!(keys.contains(&"laranative-dev http://192.168.1.30:8000 account".into()), "{keys:?}");
        assert!(first_answers.try_recv().is_err() && second_answers.try_recv().is_err());
    }

    #[tokio::test]
    async fn the_demo_only_makes_the_calls_it_may() {
        let folder = Scratch::new("calls-demo");
        let phone = Arc::new(FakePhone::new(folder.path(), false));
        let mut link = app::demo::link();
        link.url = link.preview_url();
        let (outgoing, mut answers) = mpsc::unbounded_channel();
        let mut calls = Calls::new(Arc::clone(&phone), Session::new(1, link, "demo".to_owned(), outgoing));

        calls.start(1, "Clipboard.ReadText".to_owned(), serde_json::json!({}));
        let answer = tokio::time::timeout(Duration::from_secs(5), answers.recv()).await.unwrap();
        let Some(ToHost::Result { id: 1, value: None, error: Some(error) }) = answer else { panic!("{answer:?}") };
        assert_eq!(error.code, "NOT_IN_THE_DEMO");
        assert!(phone.calls().is_empty(), "the phone never heard of it");

        calls.start(2, "Haptics.Notification".to_owned(), serde_json::json!({}));
        let answer = tokio::time::timeout(Duration::from_secs(5), answers.recv()).await.unwrap();
        assert!(matches!(answer, Some(ToHost::Result { id: 2, error: None, .. })), "{answer:?}");
    }

    #[tokio::test]
    async fn a_call_answered_after_its_connection_changed_is_dropped() {
        let folder = Scratch::new("calls-changed");
        let phone = Arc::new(FakePhone::new(folder.path(), true));
        let (first, mut first_answers) = session(1, "http://192.168.1.20:8000");
        let mut calls = Calls::new(Arc::clone(&phone), Arc::clone(&first));
        calls.start(1, "SecureStorage.Set".to_owned(), serde_json::json!({ "key": "account", "value": "secret" }));
        eventually(|| !phone.calls().is_empty()).await;

        // The connection changes while the native function runs: the first ends, and the next
        // one, to another dev server, starts...
        drop(calls);
        assert!(first.has_ended());
        let (second, mut second_answers) = session(2, "http://203.0.113.9:8000");
        let next = Calls::new(Arc::clone(&phone), second);
        // ...then the native side answers...
        phone.go.notify_one();
        eventually(|| phone.has_finished()).await;
        tokio::time::sleep(Duration::from_millis(50)).await;

        // ...and its answer goes to neither: not the connection that ended, and not the new one,
        // whose dev server never asked...
        assert!(first_answers.try_recv().is_err());
        assert!(second_answers.try_recv().is_err());
        assert!(!first.send(ToHost::PreviewReady), "nothing goes through a connection that ended");
        // ...and it ran with the first dev server's storage throughout...
        let (function, parameters) = phone.calls().remove(0);
        assert_eq!(function, "SecureStorage.Set");
        assert_eq!(parameters["key"], "laranative-dev http://192.168.1.20:8000 account");
        drop(next);
    }

    #[tokio::test]
    async fn a_call_that_finishes_after_its_connection_ended_sends_no_files() {
        let folder = Scratch::new("calls-files");
        let mut phone = FakePhone::new(folder.path(), true);
        let photo = phone.made_here()[0].join("photo.jpg");
        std::fs::write(&photo, "jpeg").unwrap();
        phone.made = Some(photo);
        let phone = Arc::new(phone);

        // The dev server that asked: it would take the photo, if it were sent...
        let laptop = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = laptop.local_addr().unwrap();
        let (first, mut answers) = session(1, &format!("http://{address}"));
        let mut calls = Calls::new(Arc::clone(&phone), Arc::clone(&first));
        calls.start(3, "Camera.GetPhoto".to_owned(), serde_json::json!({}));
        eventually(|| !phone.calls().is_empty()).await;

        // The connection ends while the call is still on its way back, before it's stopped...
        first.end();
        phone.go.notify_one();
        eventually(|| phone.has_finished()).await;
        let uploaded = tokio::time::timeout(Duration::from_millis(300), laptop.accept()).await;
        assert!(uploaded.is_err(), "the photo went to a dev server whose connection had ended");
        assert!(answers.try_recv().is_err());
        drop(calls);
    }
}
