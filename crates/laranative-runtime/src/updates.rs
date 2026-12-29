//! Updates over the air: new web files, views and language files for an app that's already
//! installed, downloaded while it runs and installed when it next starts.
//!
//! An app's code is compiled into it, so what an update brings is what the app reads from its data
//! directory: `public/`, with the frontend's build, `resources/views/` and `lang/`. They're
//! installed before Laravel starts, as the app's own are, because a release build of Laravel reads
//! Vite's manifest, its templates and its translations once and keeps them.
//!
//! A new update is on trial until the app shows something with it: a page that's drawn, or a
//! native screen. One that doesn't, or takes the app down, is left for good, and the next start
//! has what the app had before it. So the worst an update can do is one bad start, or two when the
//! app is closed before it can say why. A new build from the stores leaves every update behind.
//!
//! Everything is kept in the app's data directory, beside `laravel/`:
//!
//! ```text
//! updates/state.json        which update is installed, on trial, or was left
//! updates/<id>/             an update's files, as they go in the app, and its signed manifest
//! updates/<id>.partial/     ...while they're downloaded
//! ```

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use laranative_catalog::updates::{File, Invalid, MAX_MANIFEST_BYTES, Manifest, Phone, check_url, is_loopback, sha256};
use serde::{Deserialize, Serialize};

use crate::bundle::{self, Bundle, FOLDERS};

/// How many times an update may start the app without anything being shown, before it's left: one
/// may be the app closed straight away.
const TRIES: u32 = 2;

/// How long after the app starts it first looks for an update: its first page goes first.
const FIRST_CHECK: Duration = Duration::from_secs(5);
/// How often it looks again while it runs, and after it couldn't.
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(5 * 60);

/// How many updates that didn't work are remembered.
const REMEMBERED: usize = 20;

/// Where the app looks for updates, and the key they're signed with.
#[derive(Debug, Clone)]
pub struct Updates(Phone);

impl Updates {
    /// Updates for build `build` of the app `app`, such as `com.example.notes`, from the web
    /// server's folder `url`, signed with the key whose public half is `key`, in base64.
    pub fn new(app: impl Into<String>, build: u32, url: impl Into<String>, key: impl Into<String>) -> Self {
        Self(Phone { app: app.into(), build, url: url.into(), key: key.into() })
    }

    /// The app's own, as `laranative_build` builds them in; `None` when it has none.
    #[cfg(feature = "tauri")]
    pub(crate) fn from_build(json: &str) -> Option<Self> {
        serde_json::from_str(json).ok().map(Self)
    }
}

/// What the phone knows of its updates, kept between starts.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// The build these updates are for: its number, and its own files' fingerprint.
    app: String,
    /// The update the app runs, once it has worked. Without one, the app's own files.
    current: Option<String>,
    /// The newest update, which the app starts with next, or is trying.
    next: Option<Next>,
    /// Updates that didn't work, which aren't tried again.
    left: Vec<String>,
    /// When the newest update seen was published: an older one is never gone back to.
    newest: u64,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Next {
    id: String,
    /// How many times the app has started with it.
    starts: u32,
}

impl State {
    /// Forget the update `id`: the app may download it again.
    fn forget(&mut self, id: &str) {
        if self.next.as_ref().is_some_and(|next| next.id == id) {
            self.next = None;
        }
        if self.current.as_deref() == Some(id) {
            self.current = None;
        }
    }

    /// Leave the update `id` for good: it didn't work.
    fn leave(&mut self, id: &str) {
        self.forget(id);
        self.left.push(id.to_owned());
        let extra = self.left.len().saturating_sub(REMEMBERED);
        self.left.drain(..extra);
    }

    fn keeps(&self, id: &str) -> bool {
        self.current.as_deref() == Some(id) || self.next.as_ref().is_some_and(|next| next.id == id)
    }
}

/// One process can run the app twice, as Android does for its time in the background, and what
/// they keep is the same: each reads and writes it whole, one at a time.
static KEPT: Mutex<()> = Mutex::new(());

/// Whether this process has started the app before. Laravel keeps Vite's manifest for as long as
/// the process runs, so another one can't be installed under it.
static STARTED: AtomicBool = AtomicBool::new(false);

/// One look for an update at a time, as they'd download the same files to the same place.
static CHECKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The app's updates, on the phone.
pub(crate) struct Store {
    dir: PathBuf,
    base_path: PathBuf,
    phone: Phone,
    bundle: Option<Bundle>,
}

/// What the app starts with.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Start {
    /// The update it runs; `None` for the app's own files.
    pub(crate) running: Option<String>,
    /// Whether that update has yet to show it works.
    pub(crate) on_trial: bool,
}

/// What looking for an update found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Found {
    /// Nothing newer than what the app has.
    Nothing,
    /// An update, downloaded: the app has it when it next starts.
    Update,
    /// Word to go back to the files the app was built with, when it next starts.
    BuiltIn,
}

/// Why looking for an update failed. The app carries on as it is.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CheckError {
    #[error("updates can't come from {0}")]
    Address(String),
    #[error("couldn't reach the updates: {}", causes(.0))]
    Network(#[from] reqwest::Error),
    #[error("{url} answered {status}")]
    Status { url: String, status: u16 },
    #[error("the update can't be used: {0}")]
    Invalid(#[from] Invalid),
    #[error("the update is older than one already seen")]
    Older,
    #[error("`{0}` isn't what the update says it is")]
    Changed(String),
    #[error("couldn't keep the update: {0}")]
    Files(#[from] io::Error),
}

impl Store {
    pub(crate) fn new(data_dir: &Path, base_path: &Path, updates: &Updates, bundle: Option<Bundle>) -> Self {
        Self { dir: data_dir.join("updates"), base_path: base_path.to_owned(), phone: updates.0.clone(), bundle }
    }

    /// Install what the app starts with: the newest update, the one before it when that didn't
    /// work, or the app's own files. `in_background`, with none of the app's screens to show an
    /// update works, it stays with what's installed.
    ///
    /// Only the app's own files can fail it, as they could without updates: a phone with no room to
    /// write any of this down still opens the app.
    pub(crate) fn start(&self, in_background: bool) -> io::Result<Start> {
        let again = STARTED.swap(true, Ordering::SeqCst);
        self.start_once(in_background || again)
    }

    fn start_once(&self, as_installed: bool) -> io::Result<Start> {
        let _kept = lock();
        let built_in = self.bundle.as_ref().map(Bundle::fingerprint).unwrap_or_default();
        let app = format!("{}:{built_in}", self.phone.build);
        let mut state = self.read();
        if state.app != app {
            // Another build, whose routes the updates don't know: it starts with its own files...
            if let Err(error) = remove(&self.dir) {
                tracing::warn!(%error, "the last build's updates couldn't be removed");
            }
            state = State { app, ..State::default() };
            self.note(&state);
        } else if as_installed && let Some(installed) = bundle::installed(&self.base_path) {
            return Ok(Start { running: installed.strip_prefix(STAMP).map(str::to_owned), on_trial: false });
        }

        if !as_installed && let Some(next) = &mut state.next {
            let id = next.id.clone();
            if next.starts >= TRIES {
                tracing::error!(update = %short(&id), "the update never showed anything, so the app goes back");
                state.leave(&id);
                self.note(&state);
            } else {
                // Counted before anything's done with it, as it may be the last thing done, and not
                // tried when it can't be: it'd be tried for ever...
                next.starts += 1;
                if self.note(&state) && self.install_or_forget(&id, &mut state) {
                    return Ok(Start { running: Some(id), on_trial: true });
                }
            }
        }
        if let Some(id) = state.current.clone()
            && self.install_or_forget(&id, &mut state)
        {
            return Ok(Start { running: Some(id), on_trial: false });
        }
        if let Some(bundle) = &self.bundle {
            bundle.install(&self.base_path)?;
        }
        Ok(Start::default())
    }

    /// Install the update `id`, or forget it when its files aren't as they should be: it may be
    /// downloaded again, as nothing says it doesn't work.
    fn install_or_forget(&self, id: &str, state: &mut State) -> bool {
        match self.install(id) {
            Ok(()) => true,
            Err(error) => {
                tracing::error!(update = %short(id), %error, "the update couldn't be installed, so the app goes back");
                state.forget(id);
                self.note(state);
                false
            }
        }
    }

    /// Keep `state`, or say why it can't be, as the app starts. Returns whether it's kept.
    fn note(&self, state: &State) -> bool {
        let kept = self.write(state);
        if let Err(error) = &kept {
            tracing::error!(%error, "the app's updates couldn't be written down");
        }
        kept.is_ok()
    }

    fn install(&self, id: &str) -> Result<(), CheckError> {
        let stamp = format!("{STAMP}{id}");
        if bundle::installed(&self.base_path).is_some_and(|installed| installed == stamp) {
            return Ok(());
        }
        // Everything's checked again before anything's replaced: a phone that lost power can have
        // kept half a file...
        let dir = self.dir.join(id);
        let (signed, manifest) = Manifest::open(&std::fs::read(dir.join(MANIFEST))?, &self.phone)?;
        if signed != id {
            return Err(CheckError::Changed(MANIFEST.to_owned()));
        }
        for file in &manifest.files {
            if !holds(&dir.join(&file.path), file) {
                return Err(CheckError::Changed(file.path.clone()));
            }
        }

        bundle::begin(&self.base_path)?;
        for folder in FOLDERS {
            if manifest.replaces(folder) {
                bundle::clear(folder, &self.base_path)?;
            } else if let Some(bundle) = &self.bundle {
                // An update with none of a folder leaves the app's own there...
                bundle.extract(folder, &self.base_path)?;
            }
        }
        for file in &manifest.files {
            copy(&dir.join(&file.path), &self.base_path.join(&file.path))?;
        }
        bundle::finish(&self.base_path, &stamp)?;
        Ok(())
    }

    /// The update `id` works: the app keeps it, and goes back to it if a later one doesn't.
    fn keep(&self, id: &str) -> io::Result<()> {
        let _kept = lock();
        let mut state = self.read();
        // (A newer one may have come while it was tried: that's the next, and this one's passed.)
        if state.next.as_ref().is_some_and(|next| next.id == id) {
            state.current = Some(id.to_owned());
            state.next = None;
            self.write(&state)?;
            self.tidy(&state, false);
        }
        Ok(())
    }

    /// Count one start more, or fewer, of the update `id`, while it's on trial.
    fn count(&self, id: &str, change: i32) -> io::Result<()> {
        let _guard = lock();
        let mut state = self.read();
        let Some(next) = state.next.as_mut().filter(|next| next.id == id) else { return Ok(()) };
        next.starts = next.starts.saturating_add_signed(change);
        self.write(&state)
    }

    /// The update `id` doesn't work: the app goes back when it next starts.
    fn leave(&self, id: &str) -> io::Result<()> {
        let _kept = lock();
        let mut state = self.read();
        state.leave(id);
        self.write(&state)?;
        self.tidy(&state, false);
        Ok(())
    }

    /// Look for an update, and download it.
    pub(crate) async fn check(&self) -> Result<Found, CheckError> {
        let _checking = CHECKING.lock().await;
        check_url(&self.phone.url).map_err(CheckError::Address)?;
        let client = client(is_loopback(&self.phone.url))?;
        let url = self.phone.manifest_url();
        // A cache on the way mustn't keep an update from phones, or a way back from one...
        let response = client.get(&url).header(http::header::CACHE_CONTROL, "no-cache").send().await?;
        if matches!(response.status().as_u16(), 404 | 410) {
            return Ok(Found::Nothing);
        }
        let signed = read(response, &url, MAX_MANIFEST_BYTES as u64).await?;
        let (id, manifest) = Manifest::open(&signed, &self.phone)?;

        {
            let _kept = lock();
            let mut state = self.read();
            if manifest.created < state.newest {
                return Err(CheckError::Older);
            }
            let has_updates = state.current.is_some() || state.next.is_some();
            let nothing_new =
                if manifest.built_in { !has_updates } else { state.keeps(&id) || state.left.contains(&id) };
            if nothing_new || manifest.built_in {
                if manifest.built_in {
                    state.current = None;
                    state.next = None;
                }
                if !nothing_new || manifest.created > state.newest {
                    state.newest = manifest.created;
                    self.write(&state)?;
                }
                self.tidy(&state, true);
                return Ok(if nothing_new { Found::Nothing } else { Found::BuiltIn });
            }
        }

        self.download(&client, &id, &signed, &manifest).await?;
        let _kept = lock();
        let mut state = self.read();
        state.next = Some(Next { id, starts: 0 });
        state.newest = manifest.created;
        self.write(&state)?;
        self.tidy(&state, true);
        Ok(Found::Update)
    }

    /// Download the update `id`'s files, but for those the app already has.
    async fn download(
        &self,
        client: &reqwest::Client,
        id: &str,
        signed: &[u8],
        manifest: &Manifest,
    ) -> Result<(), CheckError> {
        let dir = self.dir.join(id);
        let partial = self.dir.join(format!("{id}{PARTIAL}"));
        for file in &manifest.files {
            let target = partial.join(&file.path);
            // What an interrupted download already brought...
            if holds(&target, file) {
                continue;
            }
            // ...or the app has, unchanged...
            let installed = self.base_path.join(&file.path);
            if holds(&installed, file) {
                copy(&installed, &target)?;
                continue;
            }
            // ...and the rest from the web server.
            let url = self.phone.file_url(file);
            let contents = read(client.get(&url).send().await?, &url, file.size).await?;
            if !file.holds(&contents) {
                return Err(CheckError::Changed(file.path.clone()));
            }
            write(&target, &contents)?;
        }
        write(&partial.join(MANIFEST), signed)?;
        remove(&dir)?;
        std::fs::rename(&partial, &dir)?;
        Ok(())
    }

    fn read(&self) -> State {
        std::fs::read(self.dir.join(STATE)).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    /// Written beside, then put in place: a phone that stops halfway keeps the last one.
    fn write(&self, state: &State) -> io::Result<()> {
        let path = self.dir.join(STATE);
        let beside = path.with_extension("new");
        write(&beside, &serde_json::to_vec(state)?)?;
        std::fs::rename(beside, path)
    }

    /// Take away what `state` has no more use for: with `partials`, downloads left halfway too,
    /// which only the one download there may be can say are.
    fn tidy(&self, state: &State, partials: bool) {
        for entry in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir()
                && !state.keeps(&name)
                && (partials || !name.ends_with(PARTIAL))
                && let Err(error) = remove(&entry.path())
            {
                tracing::warn!(%error, "an old update's files couldn't be removed");
            }
        }
    }
}

const STATE: &str = "state.json";
/// What an update's folder is called while it's downloaded, after its ID.
const PARTIAL: &str = ".partial";
/// An update's signed manifest, with its files.
const MANIFEST: &str = "manifest.json";
/// What the stamp of installed files says before an update's ID.
const STAMP: &str = "update:";

fn lock() -> MutexGuard<'static, ()> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Enough of an update's ID to know it by, in the log and to the app.
pub(crate) fn short(id: &str) -> &str {
    id.get(..12).unwrap_or(id)
}

fn holds(path: &Path, file: &File) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.len() == file.size)
        && std::fs::read(path).is_ok_and(|contents| sha256(&contents) == file.sha256)
}

fn write(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, contents)
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to).map(|_| ())
}

fn remove(dir: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// What downloads updates, the same on every phone. It trusts the web's certificate authorities as
/// they're built in, rather than the system's, which on Android need the app's Java to ask. What
/// an update may be is the signature's to say, whoever sends it.
fn client(on_this_device: bool) -> reqwest::Result<reqwest::Client> {
    let roots =
        webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().filter_map(|root| reqwest::Certificate::from_der(root).ok());
    reqwest::Client::builder()
        .user_agent("LaraNative")
        .tls_certs_only(roots)
        // Never off HTTPS, by a redirect either...
        .https_only(!on_this_device)
        .redirect(reqwest::redirect::Policy::limited(5))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30))
        .build()
}

/// What `error` says, and what it's from: "error sending request" alone hides that a server's
/// certificate has expired.
fn causes(error: &reqwest::Error) -> String {
    let mut said = error.to_string();
    let mut cause = std::error::Error::source(error);
    while let Some(error) = cause {
        said = format!("{said}: {error}");
        cause = error.source();
    }
    said
}

/// The body of `response`, from `url`, up to `limit` bytes.
async fn read(mut response: reqwest::Response, url: &str, limit: u64) -> Result<Vec<u8>, CheckError> {
    if !response.status().is_success() {
        return Err(CheckError::Status { url: url.to_owned(), status: response.status().as_u16() });
    }
    let mut body = Vec::new();
    while let Some(piece) = response.chunk().await? {
        if (body.len() + piece.len()) as u64 > limit {
            return Err(CheckError::Changed(url.to_owned()));
        }
        body.extend_from_slice(&piece);
    }
    Ok(body)
}

/// An update the app is running for the first time, until it shows it works or doesn't.
pub(crate) struct Trial {
    store: Arc<Store>,
    id: String,
    over: AtomicBool,
    /// Whether this start could be seen, once the app has said.
    seen: Mutex<Option<bool>>,
}

impl Trial {
    pub(crate) fn new(store: Arc<Store>, id: String) -> Self {
        Self { store, id, over: AtomicBool::new(false), seen: Mutex::new(None) }
    }

    /// Whether the app can be seen, as it starts and when that changes. iOS starts an app in the
    /// background now and then, with its webview out of sight: that's no try at an update, until
    /// someone opens the app. (Once it's been seen, it has been tried, wherever it goes after.)
    pub(crate) fn is_seen(&self, now: bool) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let change = match (*seen, now) {
            (None, false) => -1,
            (Some(false), true) => 1,
            _ => 0,
        };
        if *seen != Some(true) {
            *seen = Some(now);
        }
        if change != 0
            && !self.over.load(Ordering::Acquire)
            && let Err(error) = self.store.count(&self.id, change)
        {
            tracing::error!(%error, "couldn't count the update's start");
        }
    }

    /// The app showed something with it.
    pub(crate) fn works(&self) {
        if !self.over.swap(true, Ordering::AcqRel) {
            tracing::info!(update = %short(&self.id), "the update works");
            if let Err(error) = self.store.keep(&self.id) {
                tracing::error!(%error, "couldn't say the update works");
            }
        }
    }

    /// The app couldn't show anything with it, for `reason`. Returns whether that ends the trial.
    pub(crate) fn fails(&self, reason: &str) -> bool {
        let ends = !self.over.swap(true, Ordering::AcqRel);
        if ends {
            tracing::error!(update = %short(&self.id), %reason, "the update doesn't work: the app goes back when it next starts");
            if let Err(error) = self.store.leave(&self.id) {
                tracing::error!(%error, "couldn't leave the update");
            }
        }
        ends
    }
}

/// Looks for updates while the app runs, and stops with it.
pub(crate) struct Watch(tokio::task::JoinHandle<()>);

impl Watch {
    pub(crate) fn start(store: Arc<Store>) -> Self {
        Self(tokio::spawn(async move {
            tokio::time::sleep(FIRST_CHECK).await;
            loop {
                let wait = match store.check().await {
                    Ok(found) => {
                        match found {
                            Found::Nothing => tracing::debug!("the app has its newest update"),
                            Found::Update => tracing::info!("downloaded an update, for when the app next starts"),
                            Found::BuiltIn => tracing::info!("the app goes back to its own files when it next starts"),
                        }
                        CHECK_EVERY
                    }
                    // Often only a phone that's offline...
                    Err(error @ CheckError::Network(_)) => {
                        tracing::debug!(%error, "couldn't look for an update");
                        RETRY_AFTER
                    }
                    Err(error) => {
                        tracing::warn!(%error, "couldn't take the update");
                        CHECK_EVERY
                    }
                };
                // By the clock, as a phone's timers stop while it sleeps...
                let checked = SystemTime::now();
                while checked.elapsed().unwrap_or(wait) < wait {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
            }
        }))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use bytes::Bytes;
    use http::{HeaderValue, Request, Response};

    use super::*;
    use crate::backend::{Backend, BoxFuture, ListenerError};
    use crate::browser::Browser;
    use crate::cookies::CookieJar;

    /// An application that answers with each of these in turn: a status and a content type.
    struct Answers(Mutex<VecDeque<(u16, &'static str)>>);

    impl Backend for Answers {
        fn handle(&self, _: Request<Bytes>) -> BoxFuture<'_, Response<Bytes>> {
            let (status, kind) = self.0.lock().unwrap().pop_front().unwrap();
            let response = Response::builder().status(status).header("content-type", kind);
            Box::pin(async move { response.body(Bytes::from_static(b"{\"title\":\"Quests\"}")).unwrap() })
        }

        fn dispatch_event(&self, _: String, _: serde_json::Value) -> BoxFuture<'_, Result<(), ListenerError>> {
            Box::pin(async { Ok(()) })
        }

        fn connect(&self, _: Arc<dyn laranative::Bridge>) {}
    }

    /// The state an app is left in that's trying the update `new`, having had `old`, once its
    /// application has answered `requests` with `answers`.
    async fn after(requests: &[(&str, &str)], answers: &[(u16, &'static str)]) -> State {
        let data = tempfile::tempdir().unwrap();
        let updates = Updates::new("com.example.app", 1, "https://example.com", "");
        let store = Arc::new(Store::new(data.path(), &data.path().join("laravel"), &updates, None));
        let next = Some(Next { id: "new".to_owned(), starts: 1 });
        store.write(&State { current: Some("old".to_owned()), next, ..State::default() }).unwrap();
        let browser = Browser::new(
            Arc::new(Answers(Mutex::new(answers.iter().copied().collect()))),
            "http://laravel.localhost".to_owned(),
            HeaderValue::from_static("laravel.localhost"),
            CookieJar::default(),
        )
        .on_trial(Some(Arc::new(Trial::new(Arc::clone(&store), "new".to_owned()))));
        for (header, value) in requests {
            browser.handle(Request::get("/").header(*header, *value).body(Bytes::new()).unwrap()).await;
        }
        store.read()
    }

    const SCREEN: (&str, &str) = (laranative::view::SCREEN_REQUEST_HEADER, "1");
    const PAGE: (&str, &str) = ("accept", "text/html");
    const ASSET: (&str, &str) = ("accept", "*/*");

    #[tokio::test]
    async fn a_native_screen_shows_an_update_works() {
        // Asked for by a screen, or by the webview, which shows it...
        for request in [SCREEN, PAGE] {
            let state = after(&[request], &[(200, laranative::view::CONTENT_TYPE)]).await;
            assert_eq!((state.current.as_deref(), &state.next), (Some("new"), &None));
        }
        // ...whatever happens after it, once it has.
        let state = after(&[SCREEN, SCREEN], &[(200, laranative::view::CONTENT_TYPE), (500, "text/html")]).await;
        assert_eq!((state.current.as_deref(), state.left.len()), (Some("new"), 0));
    }

    #[tokio::test]
    async fn an_answer_that_failed_leaves_the_update() {
        for request in [SCREEN, PAGE] {
            let state = after(&[request], &[(500, "text/html")]).await;
            assert_eq!((state.current.as_deref(), &state.next), (Some("old"), &None));
            assert_eq!(state.left, ["new"]);
        }
    }

    #[tokio::test]
    async fn a_page_or_a_part_of_one_says_nothing_yet() {
        for (request, answer) in [
            (PAGE, (200, "text/html")),
            (PAGE, (404, "text/html")),
            (SCREEN, (422, "application/json")),
            (ASSET, (500, "text/plain")),
        ] {
            let state = after(&[request], &[answer]).await;
            assert_eq!(state.current.as_deref(), Some("old"));
            assert_eq!(state.next.unwrap().starts, 1);
        }
    }

    #[test]
    fn a_start_nobody_could_see_isnt_a_try() {
        let data = tempfile::tempdir().unwrap();
        let updates = Updates::new("com.example.app", 1, "https://example.com", "");
        let store = Arc::new(Store::new(data.path(), &data.path().join("laravel"), &updates, None));
        let starts = |said: &[bool]| {
            let next = Some(Next { id: "new".to_owned(), starts: 1 });
            store.write(&State { next, ..State::default() }).unwrap();
            let trial = Trial::new(Arc::clone(&store), "new".to_owned());
            said.iter().for_each(|seen| trial.is_seen(*seen));
            store.read().next.unwrap().starts
        };
        // Started in the background, and left there...
        assert_eq!(starts(&[false]), 0);
        assert_eq!(starts(&[false, false]), 0);
        // ...or opened, there and then or later...
        assert_eq!(starts(&[true]), 1);
        assert_eq!(starts(&[false, true]), 1);
        // ...and after that, it's been tried.
        assert_eq!(starts(&[true, false]), 1);
        assert_eq!(starts(&[false, true, false, true]), 1);
    }

    #[test]
    fn a_phone_with_no_room_still_opens_the_app() {
        let data = tempfile::tempdir().unwrap();
        let updates = Updates::new("com.example.app", 1, "https://example.com", "");
        let store = Store::new(data.path(), &data.path().join("laravel"), &updates, None);
        // Nothing can be written where `updates/` would be...
        std::fs::write(data.path().join("updates"), "").unwrap();
        assert_eq!(store.start_once(false).unwrap(), Start::default());

        // ...or beside the state that's there, so an update that can't be counted isn't tried.
        std::fs::remove_file(data.path().join("updates")).unwrap();
        let next = Some(Next { id: "new".to_owned(), starts: 0 });
        store.write(&State { app: "1:".to_owned(), next, ..State::default() }).unwrap();
        std::fs::create_dir(data.path().join("updates/state.new")).unwrap();
        assert_eq!(store.start_once(false).unwrap(), Start::default());
        assert_eq!(store.read().next.unwrap().starts, 0);
    }

    #[test]
    fn only_so_many_updates_are_remembered() {
        let mut state = State::default();
        for number in 0..REMEMBERED + 5 {
            state.leave(&number.to_string());
        }
        assert_eq!(state.left.len(), REMEMBERED);
        assert_eq!(state.left[0], "5");
    }

    #[test]
    fn downloads_trust_the_webs_certificate_authorities() {
        client(false).unwrap();
        assert!(webpki_root_certs::TLS_SERVER_ROOT_CERTS.len() > 50);
    }
}
