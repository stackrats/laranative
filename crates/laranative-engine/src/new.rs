//! Creates a Laravel Rust app with LaraNative installed: the official skeleton, set up to run
//! on SQLite so it needs no database server, with its phone app in `native/`.

use std::path::Path;

use base64::Engine;

use crate::Error;
use crate::doctor::MIN_RUST;
use crate::events::{Event, Reporter};
use crate::install::{self, Installed, Options};
use crate::process;
use crate::project::{Language, Project};
use crate::toolchain::Version;
use crate::vue::Frontend;

/// Where the official Laravel Rust skeleton lives.
pub const SKELETON: &str = "https://github.com/laravel/rust.git";

/// The skeleton's releases that LaraNative's crates are built for: Laravel Rust 0.7. Another
/// series's skeleton depends on a Laravel Rust the crates aren't, and two of it don't build.
const SKELETON_SERIES: (u64, u64) = (0, 7);

/// The newest of the skeleton's release tags, among `refs` (`git ls-remote --tags`'s lines), in
/// [`SKELETON_SERIES`]: `v0.7.0`.
fn skeleton_release(refs: &str) -> Option<String> {
    refs.lines()
        .filter_map(|line| line.split_whitespace().nth(1)?.strip_prefix("refs/tags/"))
        .filter_map(|tag| {
            let mut parts = tag.strip_prefix('v')?.split('.').map(str::parse::<u64>);
            let version = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
            ((version.0, version.1) == SKELETON_SERIES && parts.next().is_none()).then(|| (version, tag.to_owned()))
        })
        .max()
        .map(|(_, tag)| tag)
}

/// Create the app in `dir`, which mustn't exist yet, and install LaraNative into it; with
/// `starter`, the starter kit too (`crate::starter`), which is on native screens.
///
/// # Errors
///
/// Returns an error when `dir` exists, the skeleton can't be cloned, or installing fails.
pub fn create(
    dir: &Path,
    options: &Options,
    frontend: Frontend,
    starter: bool,
    reporter: &dyn Reporter,
) -> Result<Installed, Error> {
    if dir.exists() {
        return Err(Error::Exists(dir.to_owned()));
    }
    check_starter(frontend, starter)?;
    // Git runs in the parent directory, so a relative path would be relative to the wrong one...
    let dir = &std::path::absolute(dir).map_err(|source| Error::Write { path: dir.to_owned(), source })?;
    let package = package_name(dir);

    reporter.report(Event::Step { title: "Downloading the Laravel Rust skeleton".to_owned() });
    let parent = dir.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(|source| Error::Write { path: parent.to_owned(), source })?;
    // Its newest release that LaraNative's crates are built for, or what's newest if it has none...
    let refs = process::output("git", &["ls-remote", "--tags", "--refs", SKELETON], parent).unwrap_or_default();
    let mut clone = vec!["clone", "--depth", "1"];
    let release = skeleton_release(&refs);
    if let Some(release) = &release {
        clone.extend(["--branch", release.as_str()]);
    }
    let target = dir.to_string_lossy();
    clone.extend([SKELETON, target.as_ref()]);
    process::run("git", &clone, parent, &[], reporter)?;
    let git = dir.join(".git");
    std::fs::remove_dir_all(&git).map_err(|source| Error::Write { path: git, source })?;

    reporter.report(Event::Step { title: format!("Setting up {package}") });
    rename_package(dir, &package)?;
    write_env(dir, &options.name)?;
    reporter.report(Event::Created { path: dir.join(".env") });
    pin_rust(dir, reporter)?;
    choose_frontend(dir, Language::Rust, frontend, reporter)?;

    let project = Project::find(dir)?;
    let installed = install::install(&project, options, reporter)?;
    if starter {
        crate::starter::add(dir, Language::Rust, reporter)?;
    }
    Ok(installed)
}

/// The starter kit is on native screens: it doesn't go with a web frontend.
fn check_starter(frontend: Frontend, starter: bool) -> Result<(), Error> {
    if starter && frontend != Frontend::Native {
        return Err(Error::Toolchain(
            "the starter kit is on native screens: leave out --vue and --react with --starter".to_owned(),
        ));
    }
    Ok(())
}

/// Create a Laravel Go app in `dir` with Laravel's CLI (`laravel new --go`), and install
/// LaraNative into it; with `starter`, the starter kit too (`crate::starter`). Its `.env` leaves
/// the database out, so `laranative dev` keeps the app's data in SQLite in `storage/app`, as the
/// phone app does: set `DATABASE_URL` for another.
///
/// # Errors
///
/// Returns an error when `dir` exists, Laravel's CLI or Go isn't installed, the CLI fails, or
/// LaraNative can't be installed.
pub fn create_go(
    dir: &Path,
    options: &Options,
    frontend: Frontend,
    starter: bool,
    reporter: &dyn Reporter,
) -> Result<Installed, Error> {
    if dir.exists() {
        return Err(Error::Exists(dir.to_owned()));
    }
    check_starter(frontend, starter)?;
    let dir = &std::path::absolute(dir).map_err(|source| Error::Write { path: dir.to_owned(), source })?;
    let cli = laravel_cli().ok_or_else(|| {
        Error::Toolchain(
            "Laravel's CLI isn't installed, which makes Laravel Go apps: https://laravel.com/go (or set LARAVEL_CLI)"
                .to_owned(),
        )
    })?;
    let go = crate::toolchain::go()
        .ok_or_else(|| Error::Toolchain("Go isn't installed: https://go.dev/dl (or set GO)".to_owned()))?;

    let parent = dir.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(|source| Error::Write { path: parent.to_owned(), source })?;
    let name = dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    reporter.report(Event::Step { title: "Creating the Laravel Go app with Laravel's CLI".to_owned() });
    // Laravel's CLI runs `go`, which may not be on the PATH...
    let mut path = std::ffi::OsString::new();
    if let Some(bin) = go.parent().filter(|bin| !bin.as_os_str().is_empty()) {
        path.push(bin);
        path.push(if cfg!(windows) { ";" } else { ":" });
    }
    path.push(std::env::var_os("PATH").unwrap_or_default());
    process::run(&cli.to_string_lossy(), &["new", "--go", &name], parent, &[("PATH", path)], reporter)?;

    reporter.report(Event::Step { title: format!("Setting up {name}") });
    let env = dir.join(".env");
    if let Ok(text) = std::fs::read_to_string(&env) {
        std::fs::write(&env, go_env(&text, &options.name))
            .map_err(|source| Error::Write { path: env.clone(), source })?;
        reporter
            .report(Event::Updated { path: env, change: "the app's data is in SQLite while developing".to_owned() });
    }

    choose_frontend(dir, Language::Go, frontend, reporter)?;
    let project = Project::find(dir)?;
    let installed = install::install(&project, options, reporter)?;
    if starter {
        crate::starter::add(dir, Language::Go, reporter)?;
    }
    Ok(installed)
}

/// The skeleton's frontend as `frontend` asks: none, for native screens; Vue in place of its
/// React, with the packages already installed brought into line; or its React.
fn choose_frontend(dir: &Path, language: Language, frontend: Frontend, reporter: &dyn Reporter) -> Result<(), Error> {
    match frontend {
        Frontend::Native => crate::native::use_native(dir, language, reporter),
        Frontend::React => Ok(()),
        Frontend::Vue => {
            crate::vue::use_vue(dir, language, reporter)?;
            if dir.join("node_modules").is_dir() {
                process::run(&process::script("npm"), &["install", "--no-audit", "--no-fund"], dir, &[], reporter)?;
            } else if dir.join("package-lock.json").is_file() {
                update_lockfile(dir, reporter);
            }
            Ok(())
        }
    }
}

/// Bring the skeleton's `package-lock.json` into line with the packages Vue put in place of
/// React's: until it is, `npm ci` refuses it, which the app's CI and a deploy run. The app works
/// without this, as the first `npm install` does the same, so a computer without npm or offline
/// gets a warning.
fn update_lockfile(dir: &Path, reporter: &dyn Reporter) {
    let args = ["install", "--package-lock-only", "--no-audit", "--no-fund"];
    if let Err(error) = process::run(&process::script("npm"), &args, dir, &[], reporter) {
        reporter.report(Event::Warning {
            message: format!(
                "package-lock.json still has React's packages ({error}): run `npm install` before you commit it."
            ),
        });
    }
}

/// A new Laravel Go app's `.env`: its name, and no database, so `laranative dev` keeps its data
/// in SQLite.
fn go_env(text: &str, name: &str) -> String {
    let name = name.replace('"', "");
    let lines: Vec<String> = text
        .lines()
        .map(|line| match line.split_once('=').map(|(key, _)| key) {
            Some("APP_NAME") => format!("APP_NAME=\"{name}\""),
            Some("DATABASE_URL") => format!(
                "# LaraNative: without a DATABASE_URL, `laranative dev` keeps the app's data in SQLite in\n# storage/app, as the phone app does. Set one for another database.\n# {line}"
            ),
            _ => line.to_owned(),
        })
        .collect();
    lines.join("\n") + "\n"
}

/// Laravel's own CLI, which makes Laravel Go apps: `LARAVEL_CLI`, `~/.laravel/bin/laravel`, or
/// `laravel` on the `PATH` when it's that CLI rather than the PHP installer of the same name.
pub fn laravel_cli() -> Option<std::path::PathBuf> {
    let is_cli = |program: &Path| {
        std::process::Command::new(program)
            .arg("--version")
            .output()
            .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).contains("Laravel CLI"))
    };
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from);
    std::env::var_os("LARAVEL_CLI")
        .map(std::path::PathBuf::from)
        .into_iter()
        .chain(home.map(|home| home.join(".laravel/bin").join(if cfg!(windows) { "laravel.exe" } else { "laravel" })))
        .chain(std::iter::once(std::path::PathBuf::from("laravel")))
        .find(|program| is_cli(program))
}

/// A Cargo package name from the directory's name: `My App` becomes `my-app`.
fn package_name(dir: &Path) -> String {
    let name = dir.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let name = name.trim_matches('-');
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("app-{name}")
    } else {
        name.to_owned()
    }
}

fn rename_package(dir: &Path, package: &str) -> Result<(), Error> {
    let manifest = dir.join("Cargo.toml");
    let mut doc = crate::project::read_manifest(&manifest)?;
    doc["package"]["name"] = toml_edit::value(package);
    std::fs::write(&manifest, doc.to_string()).map_err(|source| Error::Write { path: manifest, source })
}

/// `.env` from `.env.example`, with a new key, and both with the app's name, and SQLite instead of
/// Postgres, so the app runs on the laptop without a database server, as it does on the phone.
fn write_env(dir: &Path, name: &str) -> Result<(), Error> {
    let example = dir.join(".env.example");
    let text = std::fs::read_to_string(&example).map_err(|source| Error::Read { path: example.clone(), source })?;

    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|error| Error::Toolchain(format!("couldn't make an APP_KEY: {error}")))?;
    let key = format!("base64:{}", base64::engine::general_purpose::STANDARD.encode(key));
    let name = name.replace('"', "");

    let shared: Vec<String> = text
        .lines()
        .map(|line| match line.split_once('=').map(|(name, _)| name) {
            Some("APP_NAME") => format!("APP_NAME=\"{name}\""),
            Some("DB_CONNECTION") => "DB_CONNECTION=sqlite".to_owned(),
            Some("DATABASE_URL") => "DATABASE_URL=sqlite://storage/app/database.sqlite?mode=rwc".to_owned(),
            _ => line.to_owned(),
        })
        .collect();

    // The key is this copy's own...
    let env: Vec<String> = shared
        .iter()
        .map(|line| if line.starts_with("APP_KEY=") { format!("APP_KEY={key}") } else { line.clone() })
        .collect();

    for (path, lines) in [(example, shared), (dir.join(".env"), env)] {
        std::fs::write(&path, lines.join("\n") + "\n").map_err(|source| Error::Write { path, source })?;
    }
    Ok(())
}

/// The Rust that builds the app in `dir`: not the one rustup chose for `laranative` itself, which
/// it passes on as `RUSTUP_TOOLCHAIN` (as when it runs with `cargo run` from a checkout pinned to
/// 1.99), and which the app won't have once `laranative` is done.
fn app_rust(dir: &Path) -> Option<Version> {
    let output = std::process::Command::new("rustc")
        .arg("--version")
        .current_dir(dir)
        .env_remove("RUSTUP_TOOLCHAIN")
        .output()
        .ok()?;
    Version::find_in(&String::from_utf8_lossy(&output.stdout))
}

/// Laravel Rust needs Rust 1.99. When the default toolchain is older but a newer one is
/// installed, pin the app to that one rather than leave it unbuildable.
fn pin_rust(dir: &Path, reporter: &dyn Reporter) -> Result<(), Error> {
    if app_rust(dir).is_some_and(|rust| rust >= MIN_RUST) {
        return Ok(());
    }

    let installed = std::process::Command::new("rustup").args(["toolchain", "list"]).output().ok();
    let newest = installed
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let name = line.split_whitespace().next()?;
            Version::find_in(name)
                .filter(|version| *version >= MIN_RUST && name.starts_with(char::is_numeric))
                .map(|version| (version, name.to_owned()))
        })
        .max();

    match newest {
        Some((_, toolchain)) => {
            let path = dir.join("rust-toolchain.toml");
            let channel = toolchain.split('-').next().unwrap_or(&toolchain);
            std::fs::write(&path, format!("[toolchain]\nchannel = \"{channel}\"\n"))
                .map_err(|source| Error::Write { path: path.clone(), source })?;
            reporter.report(Event::Created { path });
            reporter.report(Event::Info {
                message: format!("Your default Rust is older than {MIN_RUST}, so this app uses {channel}."),
            });
        }
        None => reporter.report(Event::Warning {
            message: format!(
                "Laravel Rust needs Rust {MIN_RUST} or later: run `rustup update stable` before building."
            ),
        }),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_new_laravel_go_app_keeps_its_data_in_sqlite_while_developing() {
        let env = go_env(
            "APP_NAME=Laravel\nAPP_KEY=base64:abc\nDATABASE_URL=postgres://postgres@127.0.0.1/laravel\n",
            "My \"Go\" App",
        );
        assert!(env.starts_with("APP_NAME=\"My Go App\"\nAPP_KEY=base64:abc\n"), "{env}");
        assert!(env.contains("\n# DATABASE_URL=postgres://postgres@127.0.0.1/laravel\n"), "{env}");
        assert!(!env.lines().any(|line| line.starts_with("DATABASE_URL=")), "{env}");
    }

    use super::*;

    #[test]
    fn the_skeleton_is_its_newest_release_for_laravel_rust_0_7() {
        let refs = "b5641f2\trefs/tags/v0.7.0\n53c0ea1\trefs/tags/v0.7.3\nd72b9ce\trefs/tags/v0.6.0\n\
                    46f2828\trefs/tags/v0.8.0\n1111111\trefs/tags/v0.7.10\n2222222\trefs/tags/v0.7.4-beta\n";
        assert_eq!(skeleton_release(refs).as_deref(), Some("v0.7.10"));
        assert_eq!(skeleton_release("46f2828\trefs/tags/v0.8.0\nd72b9ce\trefs/tags/v0.3.0\n"), None);
        assert_eq!(skeleton_release(""), None);
    }

    #[test]
    fn the_starter_kit_is_on_native_screens() {
        assert!(check_starter(Frontend::Native, true).is_ok());
        assert!(check_starter(Frontend::Vue, false).is_ok());
        for frontend in [Frontend::Vue, Frontend::React] {
            let error = check_starter(frontend, true).unwrap_err();
            assert!(error.to_string().contains("leave out --vue and --react"), "{error}");
        }
    }

    #[test]
    fn package_names_come_from_the_directory() {
        assert_eq!(package_name(Path::new("/tmp/My App")), "my-app");
        assert_eq!(package_name(Path::new("notes")), "notes");
        assert_eq!(package_name(Path::new("2fast")), "app-2fast");
    }

    #[test]
    fn the_env_runs_on_sqlite_with_a_fresh_key() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(".env.example"),
            "APP_NAME=Laravel\nAPP_KEY=\nDB_CONNECTION=postgres\nDATABASE_URL=postgres://postgres@127.0.0.1/laravel\nLOG_LEVEL=info\n",
        )
        .unwrap();

        write_env(dir.path(), "My \"App\"").unwrap();

        let env = std::fs::read_to_string(dir.path().join(".env")).unwrap();
        assert!(env.contains("APP_NAME=\"My App\"\n"), "{env}");
        assert!(env.contains("DB_CONNECTION=sqlite\n"), "{env}");
        assert!(env.contains("DATABASE_URL=sqlite://storage/app/database.sqlite?mode=rwc\n"), "{env}");
        assert!(env.contains("LOG_LEVEL=info\n"), "{env}");
        let key = env.lines().find_map(|line| line.strip_prefix("APP_KEY=base64:")).unwrap();
        assert_eq!(base64::engine::general_purpose::STANDARD.decode(key).unwrap().len(), 32);

        // Someone else who copies .env.example has the same app, and makes their own key.
        let example = std::fs::read_to_string(dir.path().join(".env.example")).unwrap();
        assert_eq!(example, env.replace(key, "").replace("base64:", ""));
    }
}
