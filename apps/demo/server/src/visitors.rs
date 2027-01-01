//! Who's looking at the demo: each has a token from their own code, and a copy of the app.
//!
//! Nothing about them is kept or logged. Their network is only counted, in memory, so that one
//! can't take every place, and is forgotten within minutes of them leaving.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::future::join_all;
use laranative_dev_protocol::{SESSION_COOKIE, SESSION_PATH};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{Child, Command};
use tokio::sync::{OnceCell, Semaphore, watch};

use crate::directory::Directory;

/// How long the app may take to start, or to stop. It's usually well under a second.
const START_WITHIN: Duration = Duration::from_secs(10);
const STOP_WITHIN: Duration = Duration::from_secs(5);
/// How many ports to try for it. Something else can take one before the app does, which happens
/// when many phones come at once.
const PORTS_TO_TRY: usize = 5;
/// How often a visitor's app can be started before it counts as another visit: a phone can leave
/// while it starts.
const START_ATTEMPTS: usize = 3;
/// How long a phone has to say it's still there, when another comes with the same code.
const STILL_THERE_WITHIN: Duration = Duration::from_secs(2);
const SWEEP_EVERY: Duration = Duration::from_secs(5);
/// How many of a visitor's requests their app gets at once. The rest wait.
const REQUESTS_AT_ONCE: usize = 8;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// How many at once.
    pub(crate) visitors: usize,
    /// How many at once from one network: a classroom's phones may share an address.
    pub(crate) from_one_network: usize,
    /// How many may start from one network within [`Limits::counted_for`].
    pub(crate) starts: usize,
    pub(crate) counted_for: Duration,
    /// How long a phone can be away, asleep or out of signal, and come back to the same app.
    pub(crate) away: Duration,
    /// How long a visit lasts.
    pub(crate) visit: Duration,
    /// How much a visit can ask of the app: requests, and messages from the phone.
    pub(crate) asks: usize,
}

impl Limits {
    /// With room for `visitors`, of which one network can take half.
    pub(crate) fn for_visitors(visitors: usize) -> Self {
        Self {
            visitors,
            from_one_network: visitors.div_ceil(2).min(20),
            starts: 40,
            counted_for: Duration::from_secs(10 * 60),
            away: Duration::from_secs(90),
            visit: Duration::from_secs(30 * 60),
            asks: 2000,
        }
    }
}

/// Why there's no app for a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// It isn't one the website makes.
    NotACode,
    /// Every place is taken: worth trying again.
    Full,
    /// The visit is over, or this network has had many.
    Over,
    /// Another phone is using the code, and an app has one phone.
    Taken,
    /// The app didn't start.
    Broken,
}

pub(crate) struct Visitors {
    program: PathBuf,
    origin: String,
    limits: Limits,
    directory: Directory,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// By token.
    here: HashMap<String, Arc<Visitor>>,
    /// Tokens whose visit is over, so a phone left open doesn't start another.
    over: HashMap<String, Instant>,
    /// When visits started, by network.
    starts: HashMap<IpAddr, Vec<Instant>>,
    /// The server's stopping.
    closed: bool,
}

impl State {
    fn has_room(&self, network: IpAddr, limits: &Limits) -> bool {
        let alongside = self.here.values().filter(|visitor| visitor.network == network).count();
        !self.closed && self.here.len() < limits.visitors && alongside < limits.from_one_network
    }
}

pub(crate) struct Visitor {
    network: IpAddr,
    /// What their phone's webview sends as its session.
    session: String,
    since: Instant,
    used: Mutex<Used>,
    phone: watch::Sender<Phone>,
    /// Asks the phone whether it's still there, a number for each time...
    pub(crate) asked: watch::Sender<u64>,
    /// ...and the last it answered.
    pub(crate) answered: watch::Sender<u64>,
    /// Held by each request the app is answering.
    pub(crate) requests: Semaphore,
    attempts: AtomicUsize,
    app: OnceCell<App>,
}

struct Used {
    last: Instant,
    asks: usize,
}

/// An app has one phone, for as long as it answers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phone {
    None,
    Connected(u64),
    /// The visit has ended, and nobody can connect again.
    Ended,
}

/// How a visitor's doing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Standing {
    Here,
    /// They've been away for long enough to let their app go. Their code still works: it starts
    /// another, as new.
    Away,
    /// They've had their visit.
    Done,
}

/// A visitor's copy of the app.
struct App {
    address: SocketAddr,
    /// `None` once it's been stopped.
    running: Mutex<Option<Running>>,
}

/// Dropping it kills the process and deletes its directory.
struct Running {
    process: Child,
    dir: TempDir,
}

impl Running {
    /// The same, and wait for both.
    async fn stop(mut self) {
        let _ = self.process.start_kill();
        let _ = tokio::time::timeout(STOP_WITHIN, self.process.wait()).await;
        if let Err(error) = self.dir.close() {
            eprintln!("A visitor's directory wasn't deleted: {error}");
        }
    }
}

/// Held while a visitor's phone is connected.
pub(crate) struct Connected {
    visitor: Arc<Visitor>,
    id: u64,
}

impl Connected {
    pub(crate) fn visitor(&self) -> &Visitor {
        &self.visitor
    }

    /// Wait until the visit has ended, or another phone has taken this one's place.
    pub(crate) async fn is_over(&self) {
        let mut phone = self.visitor.phone.subscribe();
        let _ = phone.wait_for(|phone| *phone != Phone::Connected(self.id)).await;
    }
}

impl Drop for Connected {
    fn drop(&mut self) {
        lock(&self.visitor.used).last = Instant::now();
        self.visitor.phone.send_if_modified(|phone| {
            let ours = *phone == Phone::Connected(self.id);
            if ours {
                *phone = Phone::None;
            }
            ours
        });
    }
}

impl Visitor {
    fn new(token: &str, network: IpAddr) -> Self {
        let now = Instant::now();
        Self {
            network,
            session: laranative_dev_protocol::session(token),
            since: now,
            used: Mutex::new(Used { last: now, asks: 0 }),
            phone: watch::Sender::new(Phone::None),
            asked: watch::Sender::new(0),
            answered: watch::Sender::new(0),
            requests: Semaphore::new(REQUESTS_AT_ONCE),
            attempts: AtomicUsize::new(0),
            app: OnceCell::new(),
        }
    }

    /// Connect a phone, unless another is connected and answers: two people may scan the code on
    /// one screen. One that doesn't answer lost its connection, and may be the one coming back.
    pub(crate) async fn connect(self: &Arc<Self>) -> Result<Connected, Refusal> {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let before = *self.phone.borrow();
        if matches!(before, Phone::Connected(_)) && self.answers().await {
            return Err(Refusal::Taken);
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut result = Ok(());
        self.phone.send_if_modified(|phone| {
            result = match *phone {
                Phone::Ended => Err(Refusal::Over),
                // Another came while this one waited for an answer...
                Phone::Connected(_) if *phone != before => Err(Refusal::Taken),
                _ => Ok(()),
            };
            if result.is_ok() {
                *phone = Phone::Connected(id);
            }
            result.is_ok()
        });
        result.map(|()| Connected { visitor: Arc::clone(self), id })
    }

    async fn answers(&self) -> bool {
        let mut question = 0;
        self.asked.send_modify(|asked| {
            *asked += 1;
            question = *asked;
        });
        let mut answered = self.answered.subscribe();
        let answer = answered.wait_for(|answered| *answered >= question);
        matches!(tokio::time::timeout(STILL_THERE_WITHIN, answer).await, Ok(Ok(_)))
    }

    /// Count something they ask of the app: `false` when they've asked enough.
    pub(crate) fn asks(&self, limits: &Limits) -> bool {
        let mut used = lock(&self.used);
        used.asks += 1;
        used.last = Instant::now();
        used.asks <= limits.asks
    }

    /// Where their app answers, on this computer.
    pub(crate) fn app(&self) -> Option<SocketAddr> {
        if self.has_ended() { None } else { self.app.get().map(|app| app.address) }
    }

    fn has_ended(&self) -> bool {
        *self.phone.borrow() == Phone::Ended
    }

    /// Let their phone go, stop their app and delete what it kept.
    async fn end(&self) {
        self.phone.send_replace(Phone::Ended);
        let running = self.app.get().and_then(|app| lock(&app.running).take());
        if let Some(running) = running {
            running.stop().await;
        }
    }

    fn standing(&self, limits: &Limits) -> Standing {
        let used = lock(&self.used);
        if self.since.elapsed() > limits.visit || used.asks > limits.asks {
            return Standing::Done;
        }
        let stopped = self.app.get().is_some_and(|app| {
            !lock(&app.running).as_mut().is_some_and(|running| matches!(running.process.try_wait(), Ok(None)))
        });
        if stopped || (*self.phone.borrow() == Phone::None && used.last.elapsed() > limits.away) {
            return Standing::Away;
        }
        Standing::Here
    }
}

impl Visitors {
    pub(crate) fn limits(&self) -> &Limits {
        &self.limits
    }

    pub(crate) fn new(program: PathBuf, origin: String, limits: Limits, directory: Directory) -> Self {
        Self { program, origin, limits, directory, state: Mutex::default() }
    }

    /// The visitor with `token`, and their app, started if this is the first of them.
    pub(crate) async fn enter(&self, token: &str, from: IpAddr) -> Result<Arc<Visitor>, Refusal> {
        let visitor = self.admit(token, network(from))?;
        if !visitor.asks(&self.limits) {
            return Err(Refusal::Over);
        }
        let start = async || {
            // Whoever was starting it gave up, and this one was waiting for them...
            if visitor.has_ended() || visitor.attempts.fetch_add(1, Ordering::Relaxed) >= START_ATTEMPTS {
                return Err(io::Error::other("it had its chances"));
            }
            self.start(token).await
        };
        if let Err(error) = visitor.app.get_or_try_init(start).await {
            eprintln!("A copy of the app didn't start: {error}");
            self.forget(token, &visitor);
            visitor.end().await;
            return Err(Refusal::Broken);
        }
        if visitor.has_ended() {
            // While it was starting, so whoever ended it had nothing to stop...
            visitor.end().await;
            return Err(Refusal::Over);
        }
        Ok(visitor)
    }

    fn admit(&self, token: &str, network: IpAddr) -> Result<Arc<Visitor>, Refusal> {
        if !is_code(token) {
            return Err(Refusal::NotACode);
        }
        let mut state = lock(&self.state);
        if let Some(visitor) = state.here.get(token) {
            return Ok(Arc::clone(visitor));
        }
        if let Some(over) = state.over.get_mut(token) {
            // A phone left open keeps asking, so it's over for as long as it does...
            *over = Instant::now();
            return Err(Refusal::Over);
        }
        if !state.has_room(network, &self.limits) {
            return Err(Refusal::Full);
        }
        let starts = state.starts.entry(network).or_default();
        starts.retain(|at| at.elapsed() < self.limits.counted_for);
        if starts.len() >= self.limits.starts {
            return Err(Refusal::Over);
        }
        starts.push(Instant::now());
        let visitor = Arc::new(Visitor::new(token, network));
        state.here.insert(token.to_owned(), Arc::clone(&visitor));
        Ok(visitor)
    }

    /// Free `visitor`'s place, unless their code has started another since.
    fn forget(&self, token: &str, visitor: &Arc<Visitor>) {
        let mut state = lock(&self.state);
        if state.here.get(token).is_some_and(|here| Arc::ptr_eq(here, visitor)) {
            state.here.remove(token);
        }
    }

    /// Whoever sent these credentials, if they're here: only a phone connecting starts an app.
    pub(crate) fn find(&self, token_header: Option<&str>, cookies: &[&str]) -> Option<Arc<Visitor>> {
        let state = lock(&self.state);
        if let Some(visitor) = token_header.and_then(|token| state.here.get(token.trim())) {
            return Some(Arc::clone(visitor));
        }
        cookies
            .iter()
            .flat_map(|header| header.split(';'))
            .filter_map(|cookie| cookie.trim().split_once('='))
            .filter(|(name, _)| *name == SESSION_COOKIE)
            .find_map(|(_, session)| state.here.values().find(|visitor| visitor.session == session))
            .map(Arc::clone)
    }

    /// What the phone shows while it isn't connected, as `laranative dev` would say it.
    pub(crate) fn status(&self, token: &str, from: IpAddr) -> (&'static str, &'static str) {
        let state = lock(&self.state);
        if state.over.contains_key(token) {
            ("failed", "error: This demo has finished. There's a new code at laranative.com.")
        } else if state.here.contains_key(token) || state.has_room(network(from), &self.limits) {
            ("running", "")
        } else {
            ("building", "The demo is full just now. Waiting for a place.")
        }
    }

    pub(crate) async fn sweep_forever(&self) {
        loop {
            tokio::time::sleep(SWEEP_EVERY).await;
            self.sweep().await;
        }
    }

    /// Let go of whoever has left, and of what's been counted for long enough.
    async fn sweep(&self) {
        let limits = &self.limits;
        let (gone, left) = {
            let mut state = lock(&self.state);
            let gone: Vec<(String, Arc<Visitor>, Standing)> = state
                .here
                .iter()
                .map(|(token, visitor)| (token.clone(), Arc::clone(visitor), visitor.standing(limits)))
                .filter(|(_, _, standing)| *standing != Standing::Here)
                .collect();
            for (token, _, standing) in &gone {
                state.here.remove(token);
                if *standing == Standing::Done {
                    state.over.insert(token.clone(), Instant::now());
                }
            }
            state.over.retain(|_, at| at.elapsed() < limits.visit);
            state.starts.retain(|_, starts| {
                starts.retain(|at| at.elapsed() < limits.counted_for);
                !starts.is_empty()
            });
            (gone, state.here.len())
        };
        if !gone.is_empty() {
            eprintln!("{} left, {left} here", gone.len());
        }
        join_all(gone.iter().map(|(_, visitor, _)| visitor.end())).await;
    }

    /// End every visit, and let nobody in after.
    pub(crate) async fn close(&self) {
        let here = {
            let mut state = lock(&self.state);
            state.closed = true;
            std::mem::take(&mut state.here)
        };
        join_all(here.values().map(|visitor| visitor.end())).await;
        // Any that were still starting...
        if let Err(error) = self.directory.empty() {
            eprintln!("The visitors' directories weren't deleted: {error}");
        }
    }

    /// Start a copy of the app, and wait until it answers.
    async fn start(&self, token: &str) -> io::Result<App> {
        for _ in 0..PORTS_TO_TRY {
            if let Some(app) = self.start_on_a_free_port(token).await? {
                return Ok(app);
            }
        }
        Err(io::Error::other("it stopped each time"))
    }

    /// The same, or nothing if it stopped instead, as it does when its port was taken first.
    async fn start_on_a_free_port(&self, token: &str) -> io::Result<Option<App>> {
        let dir = self.directory.for_visitor()?;
        std::fs::create_dir_all(dir.path().join("storage/app"))?;
        // A port that's free now, on this computer only...
        let address = {
            let free = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            free.local_addr()?
        };
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(io::Error::other)?;

        let mut process = Command::new(&self.program)
            .arg(crate::APP)
            .current_dir(dir.path())
            // None of the server's own settings...
            .env_clear()
            .envs([
                ("HOME", dir.path().to_string_lossy().as_ref()),
                ("APP_ENV", "production"),
                ("APP_DEBUG", "false"),
                ("APP_KEY", &format!("base64:{}", STANDARD.encode(key))),
                ("LOG_CHANNEL", "stderr"),
                ("LOG_LEVEL", "error"),
                ("OTEL_SDK_DISABLED", "true"),
                ("DB_CONNECTION", "sqlite"),
                ("DATABASE_URL", &format!("sqlite://{}?mode=rwc", dir.path().join("app.sqlite").display())),
                // In a database, a session has the phone's address and browser...
                ("SESSION_DRIVER", "memory"),
                ("CACHE_STORE", "memory"),
                ("QUEUE_CONNECTION", "sync"),
                ("TOKIO_WORKER_THREADS", "1"),
                ("LARANATIVE_DEV_LISTEN", &address.to_string()),
                ("LARANATIVE_DEV_URL", &self.origin),
                ("LARANATIVE_DEV_TOKEN", token),
            ])
            // It stops when this end of its stdin closes, however that happens. Nobody reads what
            // it prints...
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;

        let deadline = Instant::now() + START_WITHIN;
        while !is_theirs(address, token).await {
            if process.try_wait()?.is_some() {
                return Ok(None);
            }
            if Instant::now() > deadline {
                return Err(io::Error::other("it took too long"));
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        Ok(Some(App { address, running: Mutex::new(Some(Running { process, dir })) }))
    }
}

/// Whether the app that answers at `address` is the one started with `token`. Its port was only
/// likely to be free, so another visitor's could have taken it first.
async fn is_theirs(address: SocketAddr, token: &str) -> bool {
    let ask = async {
        let mut app = tokio::net::TcpStream::connect(address).await?;
        let request =
            format!("GET {SESSION_PATH}?token={token} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        app.write_all(request.as_bytes()).await?;
        let mut answer = [0; 12];
        app.read_exact(&mut answer).await?;
        io::Result::Ok(answer)
    };
    matches!(tokio::time::timeout(Duration::from_secs(1), ask).await, Ok(Ok(answer)) if &answer == b"HTTP/1.1 303")
}

/// Whether `token` could be one of the website's: 16 random bytes or more, as URL-safe base64.
fn is_code(token: &str) -> bool {
    (22..=64).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// The network an address is on, as far as limits go: an IPv6 one is a household's /56.
pub(crate) fn network(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => {
            let [a, b, c, d, ..] = address.segments();
            IpAddr::from([a, b, c, d & 0xff00, 0, 0, 0, 0])
        }
        address => address,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
    const SCHOOL: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2));

    /// Some with no app: `true` is a program that stops at once.
    fn visitors(limits: Limits) -> (Visitors, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let directory = Directory::open(dir.path().join("demo")).unwrap();
        (Visitors::new("true".into(), "http://127.0.0.1:1".into(), limits, directory), dir)
    }

    fn code(n: usize) -> String {
        format!("{n:0>32}")
    }

    #[tokio::test]
    async fn another_visitors_app_is_not_taken_for_theirs() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = async |answer: &str| {
            let (mut phone, _) = listener.accept().await.unwrap();
            let _ = phone.read(&mut [0; 512]).await.unwrap();
            phone.write_all(answer.as_bytes()).await.unwrap();
        };
        let token = code(1);
        let (theirs, ()) = tokio::join!(is_theirs(address, &token), app("HTTP/1.1 303 See Other\r\n\r\n"));
        assert!(theirs);
        let (theirs, ()) = tokio::join!(is_theirs(address, &token), app("HTTP/1.1 403 Forbidden\r\n\r\n"));
        assert!(!theirs);
        drop(listener);
        assert!(!is_theirs(address, &token).await);
    }

    #[test]
    fn one_network_leaves_room_for_the_others() {
        for (visitors, from_one_network) in [(1, 1), (5, 3), (20, 10), (50, 20)] {
            assert_eq!(Limits::for_visitors(visitors).from_one_network, from_one_network);
        }

        let (visitors, _dir) = visitors(Limits { from_one_network: 2, ..Limits::for_visitors(3) });
        assert!(visitors.admit(&code(1), SCHOOL).is_ok());
        assert!(visitors.admit(&code(2), SCHOOL).is_ok());
        assert_eq!(visitors.admit(&code(3), SCHOOL).err(), Some(Refusal::Full));
        assert_eq!(visitors.status(&code(3), SCHOOL).0, "building");
        // The same code is the same visitor, wherever the phone's network changes to...
        assert!(visitors.admit(&code(1), HOME).is_ok());
        assert!(visitors.admit(&code(3), HOME).is_ok());
        assert_eq!(visitors.admit(&code(4), HOME).err(), Some(Refusal::Full));
    }

    #[tokio::test]
    async fn a_network_starts_only_so_many() {
        let (visitors, _dir) = visitors(Limits { starts: 2, away: Duration::ZERO, ..Limits::for_visitors(50) });
        for n in 0..2 {
            assert!(visitors.admit(&code(n), HOME).is_ok());
            tokio::time::sleep(Duration::from_millis(2)).await;
            visitors.sweep().await;
        }
        assert_eq!(visitors.admit(&code(2), HOME).err(), Some(Refusal::Over));
        assert!(visitors.admit(&code(2), SCHOOL).is_ok());
    }

    #[tokio::test]
    async fn a_connected_phone_stays_and_one_away_can_come_back() {
        let (visitors, _dir) = visitors(Limits { away: Duration::ZERO, ..Limits::for_visitors(50) });
        let connected = visitors.admit(&code(1), HOME).unwrap().connect().await.ok().unwrap();
        tokio::time::sleep(Duration::from_millis(2)).await;
        visitors.sweep().await;
        assert!(visitors.find(Some(&code(1)), &[]).is_some());

        drop(connected);
        tokio::time::sleep(Duration::from_millis(2)).await;
        visitors.sweep().await;
        assert!(visitors.find(Some(&code(1)), &[]).is_none());
        assert!(visitors.admit(&code(1), HOME).is_ok());
    }

    #[tokio::test]
    async fn phones_that_come_together_get_one_place() {
        let (visitors, _dir) = visitors(Limits::for_visitors(50));
        let visitor = visitors.admit(&code(1), HOME).unwrap();
        let mut together = join_all((0..20).map(|_| visitor.connect())).await;
        // Whichever is first has it until it doesn't answer, and then one of the others does...
        together.retain(Result::is_ok);
        let mut connected = together.into_iter().map(|connected| connected.ok().unwrap());
        let (first, second) = (connected.next().unwrap(), connected.next().unwrap());
        assert_eq!(connected.count(), 0);
        first.is_over().await;
        // The first one leaving doesn't free the second's place...
        drop(first);
        assert!(tokio::time::timeout(Duration::from_millis(10), second.is_over()).await.is_err());
        assert!(*visitor.phone.borrow() == Phone::Connected(second.id));
    }

    #[tokio::test]
    async fn a_visit_ends_even_with_the_phone_connected() {
        let (long, _dir) = visitors(Limits { visit: Duration::from_millis(50), ..Limits::for_visitors(50) });
        let visitor = long.admit(&code(1), HOME).unwrap();
        let connected = visitor.connect().await.ok().unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        long.sweep().await;
        connected.is_over().await;
        drop(connected);
        assert_eq!(visitor.connect().await.err(), Some(Refusal::Over));
        assert_eq!(long.admit(&code(1), HOME).err(), Some(Refusal::Over));
        assert_eq!(long.status(&code(1), HOME).0, "failed");

        let (busy, _dir) = visitors(Limits { asks: 2, ..Limits::for_visitors(50) });
        let visitor = busy.admit(&code(1), HOME).unwrap();
        let asked = [(); 3].map(|()| visitor.asks(busy.limits()));
        assert_eq!(asked, [true, true, false]);
        busy.sweep().await;
        assert_eq!(busy.admit(&code(1), HOME).err(), Some(Refusal::Over));
    }

    #[tokio::test]
    async fn a_phone_left_open_does_not_start_another_visit() {
        let (visitors, _dir) = visitors(Limits { visit: Duration::from_millis(100), ..Limits::for_visitors(50) });
        assert!(visitors.admit(&code(1), HOME).is_ok());
        // It asks again every so often, for longer than a visit...
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(60)).await;
            visitors.sweep().await;
            visitors.admit(&code(1), HOME).err();
        }
        assert_eq!(visitors.admit(&code(1), HOME).err(), Some(Refusal::Over));
        assert_eq!(lock(&visitors.state).starts[&HOME].len(), 1);

        // ...and once it's stopped, its code would start one.
        tokio::time::sleep(Duration::from_millis(120)).await;
        visitors.sweep().await;
        assert!(visitors.admit(&code(1), HOME).is_ok());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_app_that_does_not_start_leaves_nothing_behind() {
        let (visitors, dir) = visitors(Limits::for_visitors(50));
        let token = code(1);
        // Those waiting for the first one's app don't each start another...
        let entered = join_all((0..5).map(|_| visitors.enter(&token, HOME))).await;
        assert!(entered.iter().all(|entered| entered.as_ref().err() == Some(&Refusal::Broken)));
        assert!(lock(&visitors.state).here.is_empty());
        assert_eq!(std::fs::read_dir(dir.path().join("demo/visitors")).unwrap().count(), 0);
        assert_eq!(lock(&visitors.state).starts[&HOME].len(), 1);

        // Nobody comes in once it's closed...
        visitors.close().await;
        assert_eq!(visitors.enter(&token, HOME).await.err(), Some(Refusal::Full));
    }

    #[test]
    fn a_session_is_its_visitors() {
        let (visitors, _dir) = visitors(Limits::for_visitors(50));
        let (one, other) = (visitors.admit(&code(1), HOME).unwrap(), visitors.admit(&code(2), HOME).unwrap());
        let cookie = |n| format!("theme=dark; {SESSION_COOKIE}={}", laranative_dev_protocol::session(&code(n)));
        assert!(Arc::ptr_eq(&visitors.find(None, &[&cookie(1)]).unwrap(), &one));
        assert!(Arc::ptr_eq(&visitors.find(None, &["a=b", &cookie(2)]).unwrap(), &other));
        assert!(visitors.find(None, &[&cookie(3)]).is_none());
        assert!(visitors.find(None, &[&format!("{SESSION_COOKIE}=")]).is_none());
    }

    #[test]
    fn an_ipv6_network_is_counted_as_one() {
        let of = |address: &str| network(address.parse().unwrap());
        assert_eq!(of("2001:db8:1:2::3"), of("2001:db8:1:20:ffff::4"));
        assert_ne!(of("2001:db8:1:2::3"), of("2001:db8:1:102::3"));
        assert_eq!(of("::ffff:192.0.2.1"), HOME);
    }
}
