//! Serves the app for LaraNative Dev on a phone, and restarts it when the app's files change:
//! Rust, migrations or `.env` restart it (Cargo rebuilds first), and the frontend is rebuilt
//! before a restart. A Laravel Go app's Go is rebuilt by Go alone, while the app keeps serving
//! (`go_app`). The phone reconnects and reloads after each restart.
//!
//! `laranative dev` owns the port phones connect to, on this computer's network address and its
//! loopback, and runs the app behind it on a private one, so what doesn't need the app stays up
//! while it restarts. Only this computer, at `localhost`, and phones with the connect code's token
//! get the app's pages and Vite's modules (see `host`). It keeps:
//!
//! - the dev console, at `http://localhost:<port>/_laranative`: what the app does, kept across
//!   restarts, its builds and their errors, and the phones and emulators to run it on, preview,
//!   and inspect with Chrome's DevTools, and on a Mac the iOS simulators, to preview;
//! - LaraNative Dev's APK, for phones that don't have it yet;
//! - requests made while the app rebuilds, which wait for it rather than fail.

mod devices;
mod devtools;
mod feed;
mod go_app;
mod host;
mod mirror;
mod simulators;

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use base64::Engine;
use laranative_dev_protocol::{ConnectLink, EntryKind};
use notify::{EventKind, RecursiveMode, Watcher};
use url::Url;

use crate::events::{Event, Reporter};
use crate::project::Project;
use crate::{Error, android, frontend, toolchain};
use devices::Devices;
use feed::Feed;
use go_app::GoDev;
use host::Host;

/// Changes closer together than this are one change: an editor saving several files, or
/// writing one in steps.
const SETTLE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone)]
pub struct Options {
    /// The port the app is served on, which the phone connects to.
    pub port: u16,
    /// LaraNative Dev's APK, which the dev server offers phones that don't have it yet: see
    /// [`find_dev_app`].
    pub dev_app: Option<PathBuf>,
    /// Serve the frontend with Vite's dev server, so saved changes show on the phone straight
    /// away, rather than building it and restarting the app.
    pub hot: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { port: 8000, dev_app: None, hot: true }
    }
}

/// Where LaraNative Dev's APK is downloaded to, for the dev server to offer phones.
pub const DEV_APP_HOME: &str = ".laranative/dev-client/LaraNative-Dev.apk";

/// LaraNative Dev's APK, for the dev server to offer phones: `LARANATIVE_DEV_APK` if it's set,
/// otherwise `~/.laranative/dev-client/LaraNative-Dev.apk`, otherwise the one built in a
/// LaraNative `checkout`.
pub fn find_dev_app(checkout: Option<&Path>) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join(DEV_APP_HOME));
    let built = checkout.map(|checkout| {
        checkout.join("apps/dev-app/native/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk")
    });
    std::env::var_os("LARANATIVE_DEV_APK")
        .map(PathBuf::from)
        .into_iter()
        .chain(home)
        .chain(built)
        .find(|apk| apk.is_file())
}

/// What changed, and so what a restart needs first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    Rust,
    /// A Laravel Go app's Go, which Go rebuilds without Cargo.
    Go,
    Frontend,
}

/// Serve the app until `stop` is set, restarting it when its files change.
///
/// # Errors
///
/// Returns an error when LaraNative isn't installed, the port is taken, the frontend can't be
/// built at first, or the files can't be watched. An app that fails to build or stops is
/// reported, and started again on the next change.
pub fn run(project: &Project, options: &Options, stop: &AtomicBool, reporter: &dyn Reporter) -> Result<(), Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| Error::Serve(format!("couldn't start the dev server: {error}")))?;
    // This computer's network address, for phones, and its loopback, for the console and this
    // computer's browser: not every address it has, such as a VPN's or a container network's...
    let ip = laranative_dev_protocol::lan_ip().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let mut listeners = Vec::new();
    for address in [ip, IpAddr::V4(Ipv4Addr::LOCALHOST)] {
        if listeners
            .iter()
            .any(|listener: &tokio::net::TcpListener| listener.local_addr().is_ok_and(|bound| bound.ip() == address))
        {
            continue;
        }
        let listener = runtime.block_on(tokio::net::TcpListener::bind((address, options.port))).map_err(|error| {
            Error::Serve(format!("can't listen on {address}:{}: {error}. Pass --port to use another", options.port))
        })?;
        listeners.push(listener);
    }
    let app = private_address()?;
    // Phones plugged in reach the dev server through `adb reverse`, on a port of its own, which
    // only this computer can reach and which the console doesn't answer...
    let usb = runtime
        .block_on(tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))
        .map_err(|error| Error::Serve(format!("couldn't listen for phones on USB: {error}")))?;
    let usb_port = usb.local_addr().map_err(|error| Error::Serve(error.to_string()))?.port();

    let url = Url::parse(&format!("http://{ip}:{}", options.port)).map_err(|error| Error::Serve(error.to_string()))?;
    let mut link = ConnectLink::new(url, token(&project.dir)?);
    // (A Laravel Go app has no Cargo.toml of its own.)
    let manifest = crate::project::read_manifest(&project.manifest()).ok();
    if let Some(entry) = manifest
        .as_ref()
        .and_then(|manifest| manifest.get("package"))
        .and_then(|package| package.get("metadata"))
        .and_then(|metadata| metadata.get("laranative"))
        .and_then(|config| config.get("dev-entry"))
        .and_then(toml_edit::Item::as_str)
    {
        link = link.with_entry(entry).map_err(Error::Serve)?;
    }

    let feed = Arc::new(Feed::default());
    let (adb, emulator) = toolchain::android_tools();
    let devices = Arc::new(
        Devices::new(adb, emulator, android::identifier(project).ok(), Arc::clone(&feed))
            .with_usb(options.port, usb_port)
            .with_simulators(toolchain::simctl()),
    );
    let host = Host::new(link.clone(), app, options.dev_app.clone(), Arc::clone(&devices), feed);
    host.set_public(&project.dir.join("public"));
    let console = runtime.block_on(host::console(&host)).map_err(|error| Error::Serve(error.to_string()))?;
    let (shutdown, stopping) = tokio::sync::oneshot::channel::<()>();
    runtime.spawn(Arc::clone(&host).serve(console, listeners, Some(usb), async {
        let _ = stopping.await;
    }));
    runtime.spawn(Arc::clone(&host).follow_app());
    runtime.spawn(Arc::clone(&devices).watch());

    save_qr(project, &link);
    reporter.report(Event::Serving {
        app: link.entry_url().to_string(),
        link: link.to_string(),
        console: format!("http://localhost:{}{}", options.port, host::PATH),
        dev_app: host.dev_app_url(),
    });

    let result = supervise(project, options, &host, stop, reporter);

    runtime.block_on(devices.forget_forwards());
    let _ = shutdown.send(());
    // Open consoles keep their event streams open, so they're cut rather than waited for...
    runtime.shutdown_timeout(Duration::from_millis(500));
    result
}

/// Build and start the app, and again whenever its files change, until `stop` is set.
fn supervise(
    project: &Project,
    options: &Options,
    host: &Host,
    stop: &AtomicBool,
    reporter: &dyn Reporter,
) -> Result<(), Error> {
    // Vite serves the frontend and reloads the page itself, so frontend changes need no restart.
    // Without it, the frontend is built, and again before each restart it needs...
    let (vite_printed, vite_lines) = mpsc::channel::<String>();
    let mut vite = if options.hot { serve_frontend(project, host, &vite_printed, reporter)? } else { None };
    report_vite(&vite_lines, reporter);
    if vite.is_none() {
        host.building("Building the frontend");
        frontend::build(project, reporter)?;
    }

    let (sender, changes) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(sender).map_err(|error| Error::Watch(error.to_string()))?;
    for (path, mode) in watched(project) {
        watcher.watch(&path, mode).map_err(|error| Error::Watch(format!("{}: {error}", path.display())))?;
    }

    // The app's output arrives on reader threads; this loop reports it as it comes, and keeps the
    // latest, which is what to show when it doesn't build...
    let (printed, lines) = mpsc::channel::<String>();
    let mut output = VecDeque::new();
    host.building("Building and starting the app");
    let mut server = Some(start(project, host, &printed, reporter)?);
    // A Laravel Go app's Go is rebuilt without Cargo, with the `dev` binary Cargo last built, once
    // that build has come up...
    let mut go = GoDev::new(project);
    let mut cargo_started = true;

    while !stop.load(Ordering::Relaxed) {
        if cargo_started && host.is_running() {
            if let Some(go) = go.as_mut() {
                go.binary_built();
            }
            cargo_started = false;
        }
        let change = next_change(&changes, stop);
        report_lines(&lines, reporter, &mut output);
        report_vite(&vite_lines, reporter);
        // Vite writes its own address to `public/hot` again when it restarts...
        if let Some(vite) = vite.as_mut()
            && vite.keep_hot()
        {
            host.set_vite(vite_for(vite));
        }

        if let Some(paths) = change {
            let kinds: Vec<Change> = paths.iter().filter_map(|path| classify(project, path)).collect();
            if kinds.is_empty() || (vite.is_some() && kinds.iter().all(|kind| *kind == Change::Frontend)) {
                continue;
            }
            let paths: Vec<PathBuf> = paths.into_iter().filter(|path| classify(project, path).is_some()).collect();
            let reason = describe_change(project, &paths);
            let frontend = kinds.contains(&Change::Frontend) && vite.is_none();

            let go_only = kinds.contains(&Change::Go) && !kinds.contains(&Change::Rust);
            if let Some(go) = go.as_ref().filter(|_| go_only)
                && let Some(binary) = go.binary().map(Path::to_path_buf)
            {
                // The app keeps serving while Go builds, and restarts once it has...
                reporter.report(Event::Step { title: format!("{reason}: rebuilding the Go app") });
                let built = go.build(project);
                if let Some(mut running) = server.take() {
                    stop_server(&mut running);
                }
                report_lines(&lines, reporter, &mut VecDeque::new());
                output.clear();
                match built.and_then(|()| go.install()) {
                    Ok(library) => {
                        host.building(&reason);
                        if frontend {
                            build_frontend(project, host, reporter);
                        }
                        server = Some(run_built(project, host, &printed, &binary, library)?);
                    }
                    Err(error) => {
                        reporter.report(Event::Warning {
                            message: "The Go app didn't build. Fix it and save: it starts again on the next change."
                                .to_owned(),
                        });
                        host.failed(error);
                    }
                }
                continue;
            }

            reporter.report(Event::Step { title: format!("{reason}: restarting the app") });
            if let Some(mut running) = server.take() {
                stop_server(&mut running);
            }
            report_lines(&lines, reporter, &mut VecDeque::new());
            output.clear();
            host.building(&reason);
            if frontend {
                build_frontend(project, host, reporter);
            }
            if let Some(go) = go.as_mut()
                && kinds.contains(&Change::Rust)
            {
                go.binary_changed();
            }
            server = Some(start(project, host, &printed, reporter)?);
            cargo_started = true;
            continue;
        }

        if vite.as_mut().is_some_and(frontend::Vite::has_stopped) {
            // Dropping it removes its `public/hot`, so the app uses the built frontend again...
            vite = None;
            host.set_vite(None);
            report_vite(&vite_lines, reporter);
            let message = "Vite stopped, so the frontend is built now, and again when it changes.";
            reporter.report(Event::Warning { message: message.to_owned() });
            host.feed.record(EntryKind::Log {
                level: "WARN".to_owned(),
                target: "vite".to_owned(),
                message: message.to_owned(),
            });
            if let Err(error) = frontend::build(project, reporter) {
                reporter.report(Event::Warning { message: format!("The frontend didn't build: {error}") });
            }
        }

        if let Some(running) = server.as_mut()
            && running.try_wait().ok().flatten().is_some()
        {
            // Ctrl+C reaches the app too, and that's no failure...
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
            report_lines(&lines, reporter, &mut output);
            let printed: Vec<String> = output.drain(..).collect();
            host.failed(if printed.is_empty() {
                "The app stopped without saying why.".to_owned()
            } else {
                printed.join("\n")
            });
            reporter.report(Event::Warning {
                message: "The app stopped. Fix what it printed and save: it starts again on the next change."
                    .to_owned(),
            });
            server = None;
        }
    }

    if let Some(mut running) = server {
        stop_server(&mut running);
    }
    Ok(())
}

/// Start Vite on this computer's loopback, for the dev server to pass on to this computer and to
/// phones with the token. `None` when the app has no Vite, or it didn't start, which is reported.
///
/// # Errors
///
/// Returns an error when another Vite is serving the app already: its `public/hot` would send
/// pages to it rather than through the dev server.
fn serve_frontend(
    project: &Project,
    host: &Host,
    printed: &mpsc::Sender<String>,
    reporter: &dyn Reporter,
) -> Result<Option<frontend::Vite>, Error> {
    if !project.dir.join("package.json").is_file() {
        return Ok(None);
    }
    frontend::install(project, reporter)?;

    host.building("Starting Vite for the frontend");
    reporter.report(Event::Step { title: "Starting Vite for the frontend".to_owned() });
    match frontend::Vite::start(project, host.link.url.as_str().trim_end_matches('/'), printed) {
        Ok(Some(vite)) => {
            host.set_vite(vite_for(&vite));
            let message = format!(
                "Hot reload is on: Vite serves the frontend on this computer only, at {}, and phones load it through the dev server, so saved changes show on the phone straight away.",
                vite.url
            );
            reporter.report(Event::Info { message: message.clone() });
            host.feed.record(EntryKind::Log { level: "INFO".to_owned(), target: "vite".to_owned(), message });
            Ok(Some(vite))
        }
        Ok(None) => Ok(None),
        Err(error) if project.dir.join("public/hot").exists() => Err(error),
        Err(error) => {
            let message = format!("Hot reload is off, so the frontend is built instead: {error}");
            reporter.report(Event::Warning { message: message.clone() });
            host.feed.record(EntryKind::Log { level: "WARN".to_owned(), target: "vite".to_owned(), message });
            Ok(None)
        }
    }
}

/// Where the dev server passes the frontend's modules and hot reload on to, while `vite` serves.
fn vite_for(vite: &frontend::Vite) -> Option<host::Vite> {
    vite.address().map(|address| host::Vite { address, origin: vite.url.trim_end_matches('/').to_owned() })
}

fn report_vite(lines: &mpsc::Receiver<String>, reporter: &dyn Reporter) {
    while let Ok(line) = lines.try_recv() {
        if !line.trim().is_empty() {
            reporter.report(Event::Output { line: format!("vite │ {line}") });
        }
    }
}

/// What changed, for people: `src/routes.rs changed`.
fn describe_change(project: &Project, paths: &[PathBuf]) -> String {
    let names: Vec<String> = paths
        .iter()
        .map(|path| path.strip_prefix(&project.dir).unwrap_or(path).to_string_lossy().into_owned())
        .collect();
    match names.as_slice() {
        [] => "Files changed".to_owned(),
        [one] => format!("{one} changed"),
        [first, rest @ ..] => format!("{first} and {} more changed", rest.len()),
    }
}

/// A free port on this computer only, for the app to listen on behind `laranative dev`.
fn private_address() -> Result<SocketAddr, Error> {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|listener| listener.local_addr())
        .map_err(|error| Error::Serve(format!("couldn't find a free port for the app: {error}")))
}

/// The token phones connect with, kept outside the app (see [`laranative_dev_protocol::dev_dir`]),
/// so a phone reconnects after `laranative dev` restarts.
fn token(app_dir: &Path) -> Result<String, Error> {
    let dir = laranative_dev_protocol::dev_dir(app_dir)
        .map_err(|source| Error::Write { path: app_dir.join(laranative_dev_protocol::LEGACY_DEV_DIR), source })?;
    let path = dir.join(laranative_dev_protocol::TOKEN_FILE);
    if let Ok(token) = std::fs::read_to_string(&path)
        && !token.trim().is_empty()
    {
        return Ok(token.trim().to_owned());
    }

    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| Error::Serve(format!("couldn't make a token: {error}")))?;
    let token: String = base64::engine::general_purpose::STANDARD_NO_PAD
        .encode(bytes)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    laranative_dev_protocol::write_private(&path, &token).map_err(|source| Error::Write { path, source })?;
    Ok(token)
}

/// The connect code as an image, for sharing or printing, beside the token: it holds it.
fn save_qr(project: &Project, link: &ConnectLink) {
    if let Ok(code) = qrcode::QrCode::new(link.to_string().as_bytes())
        && let Ok(dir) = laranative_dev_protocol::dev_dir(&project.dir)
    {
        let image = code.render::<qrcode::render::svg::Color<'_>>().min_dimensions(320, 320).build();
        let _ = laranative_dev_protocol::write_private(&dir.join(laranative_dev_protocol::QR_FILE), image);
    }
}

/// `text` as a QR code drawn with text characters, light on dark, for a terminal: phone cameras
/// read it as well as the usual way round. A terminal draws it crisply, so it's as small as reads:
/// the least error correction, a border of two modules rather than four, and two rows of modules to
/// each line of text.
pub fn terminal_qr(text: &str) -> Option<String> {
    const BORDER: usize = 2;

    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::L).ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let size = width + 2 * BORDER;
    // Light modules, and the border, are drawn; dark ones are the terminal's own background...
    let drawn = |x: usize, y: usize| {
        let inside = (BORDER..width + BORDER).contains(&x) && (BORDER..width + BORDER).contains(&y);
        !inside || colors[(y - BORDER) * width + (x - BORDER)] == qrcode::Color::Light
    };
    let mut out = String::new();
    for y in (0..size).step_by(2) {
        for x in 0..size {
            out.push(match (drawn(x, y), y + 1 < size && drawn(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        out.push('\n');
    }
    Some(out)
}

/// What to watch: the app's code, migrations, settings, the phone app's code, and the frontend.
fn watched(project: &Project) -> Vec<(PathBuf, RecursiveMode)> {
    let dir = &project.dir;
    let mut paths: Vec<(PathBuf, RecursiveMode)> = ["src", "database", "resources", "native/src"]
        .iter()
        .map(|path| dir.join(path))
        // ...and a Laravel Go app's Go, wherever it is...
        .chain(project.go_dirs())
        .map(|path| (path, RecursiveMode::Recursive))
        .chain(
            ["Cargo.toml", ".env", "native/Cargo.toml", "go.mod", "go.sum"]
                .iter()
                .map(|path| (dir.join(path), RecursiveMode::NonRecursive)),
        )
        .collect();
    paths.sort();
    paths.dedup();
    paths.retain(|(path, _)| path.exists());
    paths
}

/// What a changed file needs: the frontend's sources, its own build; a Laravel Go app's files, Go's
/// (they may be embedded in it); the phone app's Rust, and anything else, Cargo's. `None` for a
/// file that came and went, as an editor's temporary file does.
fn classify(project: &Project, path: &Path) -> Option<Change> {
    let code = path.extension().is_some_and(|extension| extension == "go" || extension == "rs");
    if !code && !path.exists() {
        return None;
    }
    let rust = path.starts_with(project.native_dir())
        || path.file_name().is_some_and(|name| name == "Cargo.toml" || name == "Cargo.lock");
    Some(if path.starts_with(project.dir.join("resources")) && !crate::project::is_go_code(path) {
        Change::Frontend
    } else if project.language == crate::project::Language::Go && !rust {
        Change::Go
    } else {
        Change::Rust
    })
}

/// Build the frontend before a restart, reporting when it doesn't build.
fn build_frontend(project: &Project, host: &Host, reporter: &dyn Reporter) {
    if let Err(error) = frontend::build(project, reporter) {
        reporter.report(Event::Warning { message: format!("The frontend didn't build: {error}") });
        host.failed(format!("The frontend didn't build: {error}"));
    }
}

/// Wait briefly for a change, then for the files to settle: the files that changed, or `None`.
fn next_change(changes: &mpsc::Receiver<notify::Result<notify::Event>>, stop: &AtomicBool) -> Option<Vec<PathBuf>> {
    match changes.recv_timeout(Duration::from_millis(250)) {
        Ok(Ok(event)) if is_edit(&event) => Some(settle(event.paths, changes, stop)),
        _ => None,
    }
}

/// Gather the changes that follow the first, to `paths`, until the files are quiet.
fn settle(
    mut paths: Vec<PathBuf>,
    changes: &mpsc::Receiver<notify::Result<notify::Event>>,
    stop: &AtomicBool,
) -> Vec<PathBuf> {
    while !stop.load(Ordering::Relaxed) {
        match changes.recv_timeout(SETTLE) {
            Ok(Ok(event)) if is_edit(&event) => {
                for path in event.paths {
                    if !paths.contains(&path) {
                        paths.push(path);
                    }
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    paths
}

fn is_edit(event: &notify::Event) -> bool {
    matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_))
}

/// Start `cargo run` for the phone app's `dev` binary on the app's private address, sending what
/// it prints to `printed`.
fn start(
    project: &Project,
    host: &Host,
    printed: &mpsc::Sender<String>,
    reporter: &dyn Reporter,
) -> Result<Child, Error> {
    reporter.report(Event::Step { title: "Building and starting the app".to_owned() });
    let mut cargo = Command::new("cargo");
    // (By its manifest: a Laravel Go app's phone app may be a workspace of its own.)
    cargo.args(["run", "--quiet", "--manifest-path"]).arg(project.native_dir().join("Cargo.toml")).args([
        "--bin",
        "dev",
        "--features",
        "dev",
    ]);
    spawn_app(cargo, project, host, printed)
}

/// Run the `dev` binary Cargo built, with the Laravel Go app's `library`, as [`start`] does.
fn run_built(
    project: &Project,
    host: &Host,
    printed: &mpsc::Sender<String>,
    binary: &Path,
    library: OsString,
) -> Result<Child, Error> {
    let mut command = Command::new(binary);
    command.env("LARANATIVE_APP_LIBRARY", library);
    spawn_app(command, project, host, printed)
}

fn spawn_app(
    mut command: Command,
    project: &Project,
    host: &Host,
    printed: &mpsc::Sender<String>,
) -> Result<Child, Error> {
    let env: [(&str, OsString); 3] = [
        ("LARANATIVE_DEV_LISTEN", host.app.to_string().into()),
        ("LARANATIVE_DEV_URL", host.link.url.as_str().trim_end_matches('/').into()),
        ("LARANATIVE_DEV_TOKEN", host.link.token.clone().into()),
    ];
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .current_dir(&project.dir)
        .envs(env)
        // The app exits when this pipe closes: when `laranative dev` stops, however it stops...
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Spawn { program, source })?;

    if let Some(stdout) = child.stdout.take() {
        read_lines(stdout, printed.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        read_lines(stderr, printed.clone());
    }
    Ok(child)
}

fn read_lines(stream: impl Read + Send + 'static, printed: mpsc::Sender<String>) {
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            if printed.send(line).is_err() {
                break;
            }
        }
    });
}

/// Report what the app printed, keeping the latest lines in `kept`.
fn report_lines(lines: &mpsc::Receiver<String>, reporter: &dyn Reporter, kept: &mut VecDeque<String>) {
    while let Ok(line) = lines.try_recv() {
        if kept.len() == 120 {
            kept.pop_front();
        }
        kept.push_back(line.clone());
        reporter.report(Event::Output { line });
    }
}

fn stop_server(server: &mut Child) {
    let _ = server.kill();
    let _ = server.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_code_is_small_and_reads_as_its_link() {
        let link = "laranative-dev://connect?url=http://192.168.1.20:8000&token=aFakeTokenForTheTests";
        let code = terminal_qr(link).unwrap();
        let lines: Vec<&str> = code.lines().collect();
        // 25 lines, as it was, with the usual border and error correction...
        assert!(lines.len() <= 21, "{} lines:\n{code}", lines.len());

        // Back to modules, two to each character...
        let size = lines[0].chars().count();
        let mut drawn = vec![false; size * size];
        for (row, line) in lines.iter().enumerate() {
            for (x, character) in line.chars().enumerate() {
                let (top, bottom) = match character {
                    '█' => (true, true),
                    '▀' => (true, false),
                    '▄' => (false, true),
                    _ => (false, false),
                };
                drawn[row * 2 * size + x] = top;
                if row * 2 + 1 < size {
                    drawn[(row * 2 + 1) * size + x] = bottom;
                }
            }
        }
        // ...and read as a camera reads light on dark: what's drawn is light, around it a page...
        let (scale, margin) = (4, 6);
        let side = (size + 2 * margin) * scale;
        let mut image = rqrr::PreparedImage::prepare_from_greyscale(side, side, |x, y| {
            let (x, y) = (x / scale, y / scale);
            let inside = (margin..size + margin).contains(&x) && (margin..size + margin).contains(&y);
            if !inside || drawn[(y - margin) * size + (x - margin)] { 255 } else { 0 }
        });
        let grids = image.detect_grids();
        assert_eq!(grids.len(), 1, "no QR code found in:\n{code}");
        assert_eq!(grids[0].decode().unwrap().1, link);
    }

    fn go_app(dir: &Path) -> Project {
        std::fs::write(dir.join("go.mod"), "module example.com/hello\n\ngo 1.27\n\nrequire go.laravel.com v0.2.0\n")
            .unwrap();
        for (path, text) in [
            ("routes/web.go", "package routes"),
            ("database/schema/schema.sql", "create table notes ();"),
            ("resources/js/app.ts", ""),
            ("native/src/lib.rs", ""),
            (".env", ""),
        ] {
            std::fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
            std::fs::write(dir.join(path), text).unwrap();
        }
        Project::find(dir).unwrap()
    }

    #[test]
    fn a_go_apps_changes_rebuild_go_and_its_shells_cargo() {
        let dir = tempfile::tempdir().unwrap();
        let project = go_app(dir.path());
        let dir = &project.dir;
        assert_eq!(classify(&project, &dir.join("routes/web.go")), Some(Change::Go));
        // Files Go embeds, and settings, are Go's to rebuild too...
        assert_eq!(classify(&project, &dir.join("database/schema/schema.sql")), Some(Change::Go));
        assert_eq!(classify(&project, &dir.join(".env")), Some(Change::Go));
        assert_eq!(classify(&project, &dir.join("go.mod")), Some(Change::Go));
        // ...a deleted Go file too, but not an editor's temporary file, gone once it's saved...
        assert_eq!(classify(&project, &dir.join("routes/old.go")), Some(Change::Go));
        assert_eq!(classify(&project, &dir.join("routes/sedX1b2c3")), None);
        assert_eq!(classify(&project, &dir.join("resources/js/app.ts")), Some(Change::Frontend));
        assert_eq!(classify(&project, &dir.join("native/src/lib.rs")), Some(Change::Rust));
    }
}
