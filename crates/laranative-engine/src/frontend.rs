//! Builds the app's frontend, and serves it with hot reload while developing. The phone app
//! embeds `public/` when it's compiled, so the frontend has to be built first.

use std::io::{BufRead, BufReader, Read};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use url::Url;

use crate::Error;
use crate::events::{Event, Reporter};
use crate::process;
use crate::project::Project;

/// Install the frontend's packages if they aren't yet, then build it.
///
/// # Errors
///
/// Returns an error when npm can't run or fails.
pub fn build(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    if !project.dir.join("package.json").is_file() {
        reporter.report(Event::Info {
            message: "The app has no package.json, so there's no frontend to build.".to_owned(),
        });
        return Ok(());
    }

    let npm = process::script("npm");
    if !project.dir.join("node_modules").is_dir() {
        reporter.report(Event::Step { title: "Installing the frontend's packages".to_owned() });
        process::run(&npm, &["install", "--no-audit", "--no-fund"], &project.dir, &[], reporter)?;
    }

    reporter.report(Event::Step { title: "Building the frontend".to_owned() });
    // (Blank, over the app's `.env`: see `ASSET_URL`.)
    process::run(&npm, &["run", "build"], &project.dir, &[(ASSET_URL, "".into())], reporter)
}

/// Where a website keeps its built frontend, such as a CDN. Laravel's Vite plugin builds it into
/// what the frontend loads as it goes, such as a page's own script, and its images. The phone app
/// carries its frontend, and loads it from itself.
const ASSET_URL: &str = "ASSET_URL";

/// Build the frontend unless its last build is newer than everything it's built from: the files
/// under `resources/`, and the frontend's settings at the app's root. `laranative run` builds
/// often, and a build rewrites `public/build` even when nothing changed, which the phone app
/// embeds, so its library would be linked again for nothing.
///
/// # Errors
///
/// Returns an error when npm can't run or fails.
pub fn build_if_changed(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    // (One built with a CDN's address may be somebody's own `npm run build`, for the website.)
    if is_built(&project.dir) && !has_asset_url(project) {
        reporter
            .report(Event::Info { message: "The frontend is as built: nothing it's built from changed.".to_owned() });
        return Ok(());
    }
    build(project, reporter)
}

fn has_asset_url(project: &Project) -> bool {
    let env = std::fs::read_to_string(project.dir.join(".env")).unwrap_or_default();
    std::env::var(ASSET_URL)
        .ok()
        .or_else(|| crate::config::parse_env(&env).remove(ASSET_URL))
        .is_some_and(|url| !url.trim().is_empty())
}

/// Whether `dir`'s frontend build is newer than everything it's built from.
fn is_built(dir: &Path) -> bool {
    let Some(built) = modified(&dir.join("public/build/manifest.json")) else { return false };
    let settings = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        ["package.json", "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "bun.lock", "bun.lockb", "components.json"]
            .contains(&name.as_str())
            || ["vite.config.", "tsconfig", "tailwind.config.", "postcss.config.", ".env"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
    });
    settings.filter_map(|entry| modified(&entry.path())).all(|time| time < built)
        && newest_under(&dir.join("resources")).is_none_or(|time| time < built)
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok()
}

fn newest_under(dir: &Path) -> Option<std::time::SystemTime> {
    let mut newest = modified(dir);
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let time = if path.is_dir() { newest_under(&path) } else { modified(&path) };
        newest = newest.max(time);
    }
    newest
}

/// Install the frontend's packages if they aren't yet.
///
/// # Errors
///
/// Returns an error when npm can't run or fails.
pub fn install(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    if project.dir.join("package.json").is_file() && !project.dir.join("node_modules").is_dir() {
        reporter.report(Event::Step { title: "Installing the frontend's packages".to_owned() });
        process::run(&process::script("npm"), &["install", "--no-audit", "--no-fund"], &project.dir, &[], reporter)?;
    }
    Ok(())
}

/// Vite's dev server, serving the frontend with hot reload, on this computer only.
///
/// Laravel's Vite plugin writes where it serves to `public/hot`, and while that file exists the
/// app's pages load their scripts and styles from there rather than from the built ones. Vite
/// serves any file in the app it's asked for, so it listens on this computer's loopback, where
/// the network can't reach it, and `public/hot` says [`HOT`] once it's up: pages load its modules
/// from wherever they came from, which is `laranative dev`'s port, and `laranative dev` passes them
/// to Vite for this computer and for phones with the connect code's token.
pub struct Vite {
    child: Option<Child>,
    hot: PathBuf,
    /// Where it serves, as Laravel's plugin wrote it: `http://127.0.0.1:5173`.
    pub url: String,
}

/// What `public/hot` says while `laranative dev` passes Vite on: the app's own address, so pages
/// load Vite's modules from wherever they came from. (Laravel's Vite helpers drop the `/`.)
pub const HOT: &str = "/";

impl Vite {
    /// Start Vite for the app on this computer's loopback, for pages served from `app_url`, sending
    /// what it prints to `printed`. Returns once it serves, or `None` when the app has no Vite.
    ///
    /// # Errors
    ///
    /// Returns an error when Vite fails or takes over a minute to start, or another Vite is
    /// already serving the app.
    pub fn start(project: &Project, app_url: &str, printed: &mpsc::Sender<String>) -> Result<Option<Self>, Error> {
        let hot = project.dir.join("public/hot");
        if let Ok(url) = std::fs::read_to_string(&hot) {
            let url = url.trim().to_owned();
            match url.parse::<Url>().ok().filter(is_serving) {
                Some(running) if running.host_str().is_some_and(|host| !is_loopback(host)) => {
                    return Err(Error::Serve(format!(
                        "Vite is already running for this app at {url}, where anyone on the network can read the app's files. Stop it (`npm run dev`?) and start `laranative dev` again: it runs its own, for this computer and your phone only"
                    )));
                }
                Some(_) => {
                    return Err(Error::Serve(format!(
                        "Vite is already running for this app at {url}. Stop it (`npm run dev`?) and start `laranative dev` again: it runs its own, which your phone can load the frontend from too"
                    )));
                }
                // A Vite that stopped without tidying up, or `laranative dev`'s own `/`...
                None => {
                    let _ = std::fs::remove_file(&hot);
                }
            }
        }

        let package: serde_json::Value = std::fs::read_to_string(project.dir.join("package.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let local_vite = project.dir.join("node_modules/.bin").join(if cfg!(windows) { "vite.cmd" } else { "vite" });
        let (program, args): (String, Vec<&str>) = if package["scripts"]["dev:vite"].is_string() {
            (process::script("npm"), vec!["run", "dev:vite", "--", "--host", "127.0.0.1"])
        } else if local_vite.is_file() {
            (local_vite.to_string_lossy().into_owned(), vec!["--host", "127.0.0.1"])
        } else {
            return Ok(None);
        };

        let mut command = Command::new(&program);
        command
            .args(&args)
            .current_dir(&project.dir)
            .env("APP_URL", app_url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Its own process group, so stopping it stops what npm started too...
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().map_err(|source| Error::Spawn { program: program.clone(), source })?;
        for stream in [
            child.stdout.take().map(|out| Box::new(out) as Box<dyn Read + Send>),
            child.stderr.take().map(|err| Box::new(err) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let printed = printed.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    if printed.send(line).is_err() {
                        break;
                    }
                }
            });
        }

        let mut vite = Self { child: Some(child), hot, url: String::new() };
        let started = Instant::now();
        loop {
            if vite.keep_hot() {
                return Ok(Some(vite));
            }
            if let Some(status) = vite.child.as_mut().and_then(|child| child.try_wait().ok().flatten()) {
                return Err(Error::Failed { command: format!("{program} {}", args.join(" ")), code: status.code() });
            }
            if started.elapsed() > Duration::from_secs(60) {
                return Err(Error::Serve("Vite didn't start within a minute".to_owned()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Where Vite serves, on this computer.
    pub fn address(&self) -> Option<std::net::SocketAddr> {
        let url = self.url.parse::<Url>().ok()?;
        let addresses = url.socket_addrs(|| None).ok()?;
        addresses
            .iter()
            .find(|address| std::net::TcpStream::connect_timeout(address, Duration::from_millis(500)).is_ok())
            .or(addresses.first())
            .copied()
    }

    /// Put [`HOT`] in `public/hot` again when Vite has written its own address there, as it does
    /// when it starts, and again when it restarts after its settings change: whether it had, with
    /// [`url`](Self::url) the address it wrote.
    pub fn keep_hot(&mut self) -> bool {
        let Ok(written) = std::fs::read_to_string(&self.hot) else { return false };
        let written = written.trim();
        if written.is_empty() || written == HOT {
            return false;
        }
        written.clone_into(&mut self.url);
        let _ = std::fs::write(&self.hot, HOT);
        true
    }

    /// Whether the Vite this started has stopped.
    pub fn has_stopped(&mut self) -> bool {
        self.child.as_mut().is_some_and(|child| child.try_wait().ok().flatten().is_some())
    }
}

impl Drop for Vite {
    /// Stop Vite, and remove its `public/hot` if it's left behind: the app would go on loading
    /// its frontend from a server that's gone.
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else { return };
        stop_tree(&mut child);
        if std::fs::read_to_string(&self.hot).is_ok_and(|url| url.trim() == HOT || url.trim() == self.url) {
            let _ = std::fs::remove_file(&self.hot);
        }
    }
}

/// Stop `child` and what it started: gently, then not.
fn stop_tree(child: &mut Child) {
    if child.try_wait().ok().flatten().is_some() {
        return;
    }
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let _ = Command::new("kill").args(["-TERM", "--", &group]).stderr(Stdio::null()).status();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = Command::new("kill").args(["-KILL", "--", &group]).stderr(Stdio::null()).status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill").args(["/PID", &child.id().to_string(), "/T", "/F"]).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Whether something answers at `url`'s host and port.
fn is_serving(url: &Url) -> bool {
    let Ok(addresses) = url.socket_addrs(|| None) else { return false };
    addresses.iter().any(|address| std::net::TcpStream::connect_timeout(address, Duration::from_millis(500)).is_ok())
}

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.trim_matches(['[', ']']).parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_frontend_is_built_until_what_it_is_built_from_changes() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        std::fs::create_dir_all(app.join("resources/js")).unwrap();
        std::fs::create_dir_all(app.join("public/build")).unwrap();
        std::fs::write(app.join("resources/js/app.ts"), "").unwrap();
        std::fs::write(app.join("package.json"), "{}").unwrap();
        assert!(!is_built(app), "never built");

        let later = |path: &std::path::Path, seconds: u64| {
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(seconds)).unwrap();
        };
        std::fs::write(app.join("public/build/manifest.json"), "{}").unwrap();
        later(&app.join("public/build/manifest.json"), 10);
        assert!(is_built(app));

        later(&app.join("resources/js/app.ts"), 20);
        assert!(!is_built(app), "a source changed");
        later(&app.join("public/build/manifest.json"), 30);
        std::fs::write(app.join("vite.config.ts"), "").unwrap();
        later(&app.join("vite.config.ts"), 40);
        assert!(!is_built(app), "its settings changed");
    }

    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_phones_frontend_is_built_for_the_phone_and_not_a_cdn() {
        let dir = tempfile::tempdir().unwrap();
        for (path, contents) in [
            (
                "Cargo.toml",
                "[package]\nname = \"demo\"\n[lib]\nname = \"app\"\n[dependencies]\nlaravel-rust = \"0.7\"\n",
            ),
            // What Vite's plugin would have, over `.env`'s...
            ("package.json", r#"{"scripts":{"build":"printf 'ASSET_URL=[%s]' \"${ASSET_URL-unset}\" > built"}}"#),
            (".env", "ASSET_URL=https://cdn.example.com\n"),
        ] {
            std::fs::write(dir.path().join(path), contents).unwrap();
        }
        std::fs::create_dir(dir.path().join("node_modules")).unwrap();
        let project = Project::find(dir.path()).unwrap();
        build(&project, &crate::events::ignore()).unwrap();
        assert_eq!(std::fs::read_to_string(dir.path().join("built")).unwrap(), "ASSET_URL=[]");
        assert!(has_asset_url(&project), "a build that's there may be the website's");
        std::fs::write(dir.path().join(".env"), "ASSET_URL=\n").unwrap();
        assert!(!has_asset_url(&project));
    }

    #[test]
    fn public_hot_sends_pages_to_where_they_came_from_whenever_vite_writes_it() {
        let dir = tempfile::tempdir().unwrap();
        let hot = dir.path().join("hot");
        let mut vite = Vite { child: None, hot: hot.clone(), url: String::new() };
        assert!(!vite.keep_hot(), "Vite hasn't written it yet");

        std::fs::write(&hot, "http://127.0.0.1:5173").unwrap();
        assert!(vite.keep_hot());
        assert_eq!(vite.url, "http://127.0.0.1:5173");
        assert_eq!(std::fs::read_to_string(&hot).unwrap(), HOT);
        assert!(!vite.keep_hot(), "nothing changed");

        // Vite restarted, after its settings changed, on another port...
        std::fs::write(&hot, "http://127.0.0.1:5174\n").unwrap();
        assert!(vite.keep_hot());
        assert_eq!(vite.url, "http://127.0.0.1:5174");
        assert_eq!(std::fs::read_to_string(&hot).unwrap(), HOT);
    }

    #[test]
    fn loopback_hosts_are_this_computer_only() {
        assert!(is_loopback("localhost"));
        assert!(is_loopback("127.0.0.1"));
        assert!(is_loopback("[::1]"));
        assert!(!is_loopback("preview.test"));
    }
}
