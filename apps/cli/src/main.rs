//! `laranative`: LaraNative from the terminal. Every command is a call into
//! `laranative-engine`; this only reads arguments and shows the engine's events.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::{Parser, Subcommand};
use laranative_engine::doctor::{self, Status};
use laranative_engine::install::{self, Source};
use laranative_engine::project::Project;
use laranative_engine::quick::{self, Change, Delivered};
use laranative_engine::toolchain::Device;
use laranative_engine::vue::Frontend;
use laranative_engine::{Event, android, dev, frontend, new, plugins, signing};

#[derive(Parser)]
#[command(name = "laranative", version, about = "Native apps for Laravel Rust")]
struct Cli {
    /// Show everything the tools print, not only the steps.
    #[arg(long, short, global = true)]
    verbose: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check this machine has what LaraNative needs, and say how to fix what's missing.
    Doctor {
        /// Check the tools needed for a build without web pages (an app on native screens alone
        /// needs no Node.js either).
        #[arg(long)]
        native_only: bool,
    },
    /// Add LaraNative to the Laravel app in this directory: Laravel Rust or Laravel Go.
    Install {
        /// The app's name on the phone. Defaults to APP_NAME in .env.
        #[arg(long)]
        name: Option<String>,
        /// The app ID, such as com.example.notes. The app stores make it permanent.
        #[arg(long)]
        identifier: Option<String>,
        /// Use the LaraNative crates from this checkout instead of crates.io.
        #[arg(long, value_name = "DIR")]
        path: Option<PathBuf>,
    },
    /// Create a Laravel Rust app with LaraNative installed, ready to run on SQLite. It starts on a
    /// native screen, drawn by Jetpack Compose and SwiftUI; --vue or --react adds web pages, and
    /// --starter a starter kit to build on.
    New {
        /// The directory to create, such as my-app.
        dir: PathBuf,
        /// The app's name on the phone. Defaults to the directory's name.
        #[arg(long)]
        name: Option<String>,
        /// The app ID, such as com.example.myapp. The app stores make it permanent.
        #[arg(long)]
        identifier: Option<String>,
        /// Use the LaraNative crates from this checkout instead of crates.io.
        #[arg(long, value_name = "DIR")]
        path: Option<PathBuf>,
        /// A Laravel Go app, made with Laravel's CLI (`laravel new --go`), rather than Laravel Rust.
        #[arg(long)]
        go: bool,
        /// Web pages in Vue, with Inertia, in the phone's WebView, beside native screens.
        #[arg(long, conflicts_with = "react")]
        vue: bool,
        /// Web pages in React, with Inertia, in the phone's WebView, as Laravel's skeletons come.
        #[arg(long)]
        react: bool,
        /// The starter kit: Tasks and Account tabs on native screens, the tasks synced with the
        /// app's own server once the phone signs in, and tests of each.
        #[arg(long, conflicts_with_all = ["vue", "react"])]
        starter: bool,
    },
    /// Build a release, ready for the app stores.
    Build {
        #[command(subcommand)]
        platform: BuildPlatform,
    },
    /// Make the app's icon, in every size Android and iOS want, from one square image.
    Icon {
        /// A square PNG, best at 1024 pixels, or an SVG. Kept as native/app-icon.png (or .svg).
        image: PathBuf,
        /// The colour behind the icon on iOS, whose icons can't be see-through, such as #1b1b18.
        /// Kept in .env as NATIVE_ICON_BACKGROUND. White if it isn't set.
        #[arg(long)]
        background: Option<String>,
    },
    /// Show the app's version and build number, or move them on for the next release, in .env.
    Version {
        /// major, minor or patch, a version such as 2.0.0, or build for the same version with the
        /// next build number (to upload it again).
        bump: Option<String>,
    },
    /// Set up signing for release builds.
    Signing {
        #[command(subcommand)]
        platform: SigningPlatform,
    },
    /// Serve the app for LaraNative Dev on a phone, restart it when files change, and open the
    /// dev console.
    Dev {
        /// The port to serve the app on.
        #[arg(long, default_value_t = 8000)]
        port: u16,
        /// Don't open the dev console in the browser.
        #[arg(long)]
        no_open: bool,
        /// Build the frontend and restart the app when it changes, rather than serve it with
        /// Vite's hot reload.
        #[arg(long)]
        no_hot: bool,
        /// Build the matching Android LaraNative Dev APK before showing the QR codes.
        #[arg(long)]
        build_client: bool,
    },
    /// The app's native features: the camera, biometrics, location, notifications and more.
    Plugin {
        #[command(subcommand)]
        action: PluginAction,
    },
    /// The links that open the app: its website's, at the same path, or its own scheme's.
    Links {
        #[command(subcommand)]
        action: Option<LinksAction>,
    },
    /// Updates over the air: new web pages and views for the phones that have the app, with no new
    /// build from the stores.
    Updates {
        #[command(subcommand)]
        action: Option<UpdatesAction>,
    },
    /// LaraNative Dev, the phone app that runs apps from `laranative dev`.
    DevApp {
        #[command(subcommand)]
        action: DevAppAction,
    },
    /// Follow the app's log on a phone or emulator: its logs, its webview's console, and crashes.
    Logs {
        #[command(subcommand)]
        platform: LogsPlatform,
    },
    /// Build the app and run it on a phone or emulator.
    Run {
        #[command(subcommand)]
        platform: Platform,
    },
}

#[derive(Subcommand)]
enum BuildPlatform {
    /// A release APK and app bundle (AAB), signed when the app has an upload key.
    Android {
        /// The Rust targets to build for: aarch64 (phones), armv7 (old phones), x86_64, i686.
        #[arg(long = "target", default_values_t = android::RELEASE_TARGETS.map(String::from))]
        targets: Vec<String>,
        /// Build the app's native-only feature and skip the frontend build.
        #[arg(long)]
        native_only: bool,
        /// Fail before building if an upload key is missing.
        #[arg(long)]
        require_signing: bool,
    },
    /// On a Mac with Xcode: an IPA for the App Store and TestFlight, signed by the team in
    /// native/tauri.conf.json (bundle.iOS.developmentTeam).
    Ios {
        /// Build the app's native-only feature and skip the frontend build.
        #[arg(long)]
        native_only: bool,
    },
}

#[derive(Subcommand)]
enum PluginAction {
    /// Include native features and plugins in the app, with the permissions and descriptions each
    /// needs on Android and iOS.
    Add {
        /// LaraNative's own by name, such as camera or scanner (`laranative plugin list` has them
        /// all); another's by its folder, such as ./plugins/battery-saver, or as a crate on
        /// crates.io with its version, such as laranative-plugin-battery-saver@0.1.
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Leave native features and plugins out of the app, and all they brought.
    Remove {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// The native features and plugins LaraNative has, others the app includes, and which it does.
    List,
}

#[derive(Subcommand)]
enum LinksAction {
    /// Open the app for links to its website (App Links on Android, Universal Links on iOS), such
    /// as `https://example.com` or `example.com/open`, or for its own scheme, such as `myapp://`.
    Add {
        #[arg(required = true)]
        links: Vec<String>,
    },
    /// Stop links opening the app.
    Remove {
        #[arg(required = true)]
        links: Vec<String>,
    },
    /// The links that open the app.
    List,
}

#[derive(Subcommand)]
enum UpdatesAction {
    /// Have release builds look for updates in a folder on your web server, such as
    /// `https://example.com/updates`, and make the key that signs them.
    On { url: String },
    /// Stop new builds looking for updates.
    Off,
    /// Build the frontend, and write it and the views as a signed update, in native/updates, for
    /// your web server.
    Publish {
        /// The build number of the release it's for. The newest one's unless it's set.
        #[arg(long, value_name = "NUMBER")]
        build: Option<u32>,
        /// Write it to this folder instead of native/updates.
        #[arg(long, value_name = "DIR")]
        to: Option<PathBuf>,
        /// Publish it even though the code compiled into the release isn't what's here now, or the
        /// release isn't in native/updates.json.
        #[arg(long)]
        force: bool,
    },
    /// Send the phones that have a release back to the files it was built with.
    Revert {
        /// The build number of the release. The newest one's unless it's set.
        #[arg(long, value_name = "NUMBER")]
        build: Option<u32>,
        /// Write it to this folder instead of native/updates.
        #[arg(long, value_name = "DIR")]
        to: Option<PathBuf>,
        /// Do it for a release that isn't in native/updates.json.
        #[arg(long)]
        force: bool,
    },
    /// Where the app's updates are, and the releases they can be for.
    Status,
}

#[derive(Subcommand)]
enum DevAppAction {
    /// Build it from this LaraNative checkout, small and ready for phones, for `laranative dev` to
    /// offer them.
    Build {
        /// The Rust targets to build for: aarch64 (phones), x86_64 (emulators), armv7, i686.
        #[arg(long = "target", default_values_t = android::RELEASE_TARGETS.map(String::from))]
        targets: Vec<String>,
        /// For Google Play: an app bundle (AAB) signed with LaraNative Dev's upload key, which
        /// `laranative dev-app signing` creates, or LARANATIVE_UPLOAD_KEY names.
        #[arg(long)]
        store: bool,
    },
    /// Create LaraNative Dev's upload key for Google Play, in ~/.laranative/keys/com.laranative.dev.
    Signing,
}

#[derive(Subcommand)]
enum SigningPlatform {
    /// Create the app's upload key, and sign release builds with it.
    Android,
}

#[derive(Subcommand)]
enum LogsPlatform {
    /// The app on an Android phone or emulator, waiting for it to start, and following it
    /// across restarts.
    Android {
        /// The device's serial, from `adb devices`. Needed when more than one is connected.
        #[arg(long)]
        device: Option<String>,
    },
}

#[derive(Subcommand)]
enum Platform {
    /// Build a debug APK for the device's CPU, install it, and open it.
    Android {
        /// The device's serial, from `adb devices`. Needed when more than one is connected.
        #[arg(long)]
        device: Option<String>,
        /// Build the app's native-only feature and skip the frontend build.
        #[arg(long)]
        native_only: bool,
        /// Keep running, and send each change as it's saved: views and web files straight to the
        /// phone, with no build but the frontend's and no install; the app's Rust built and
        /// installed.
        #[arg(long)]
        watch: bool,
    },
    /// On a Mac with Xcode: build the app for the iPhone simulator, or a connected iPhone,
    /// install it, and open it.
    Ios {
        /// The simulator's name or UDID. Without one, the booted simulator, or else the newest
        /// iPhone simulator.
        #[arg(long, conflicts_with = "device")]
        simulator: Option<String>,
        /// An iPhone connected to the Mac, by its name (`xcrun devicectl list devices`). It needs
        /// the app signed: `bundle.iOS.developmentTeam` in native/tauri.conf.json.
        #[arg(long)]
        device: Option<String>,
        /// Build the app's native-only feature and skip the frontend build.
        #[arg(long)]
        native_only: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let here = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    let output = Output::new(cli.verbose);
    match cli.command {
        Command::Doctor { native_only } => doctor(&here, native_only),
        Command::Install { name, identifier, path } => install(&here, name, identifier, path, &output),
        Command::New { dir, name, identifier, path, go, vue, react, starter } => {
            let frontend = match (vue, react) {
                (true, _) => Frontend::Vue,
                (_, true) => Frontend::React,
                _ => Frontend::Native,
            };
            create(&dir, name, identifier, path, Kind { go, frontend, starter }, &output)
        }
        Command::Build { platform: BuildPlatform::Android { targets, native_only, require_signing } } => {
            build_android(&here, &targets, native_only, require_signing, &output)
        }
        Command::Build { platform: BuildPlatform::Ios { native_only } } => build_ios(&here, native_only, &output),
        Command::Icon { image, background } => icon(&here, &image, background.as_deref(), &output),
        Command::Version { bump } => version(&here, bump.as_deref(), &output),
        Command::Signing { platform: SigningPlatform::Android } => signing_android(&here, &output),
        Command::Dev { port, no_open, no_hot, build_client } => {
            serve(&here, port, !no_open, !no_hot, build_client, &output)
        }
        Command::Run { platform: Platform::Android { device, native_only, watch } } => {
            run_android(&here, device.as_deref(), native_only, watch, &output)
        }
        Command::Run { platform: Platform::Ios { simulator, device, native_only } } => {
            run_ios(&here, simulator, device, native_only, &output)
        }
        Command::Logs { platform: LogsPlatform::Android { device } } => logs_android(&here, device.as_deref()),
        Command::DevApp { action: DevAppAction::Build { targets, store } } => build_dev_app(&targets, store, &output),
        Command::DevApp { action: DevAppAction::Signing } => dev_app_signing(&output),
        Command::Plugin { action } => plugin(&here, action, &output),
        Command::Links { action } => links(&here, action.unwrap_or(LinksAction::List), &output),
        Command::Updates { action } => updates(&here, action.unwrap_or(UpdatesAction::Status), &output),
    }
}

/// The app ID for an app called `name` when none is given, saying so: `com.example.myapp`. Letters
/// and digits alone, as Android's package names take no hyphens, and iOS's IDs no underscores.
fn default_identifier(name: &str) -> String {
    let part: String = name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    let part = if part.starts_with(|c: char| c.is_ascii_lowercase()) { part } else { format!("app{part}") };
    let identifier = format!("com.example.{part}");
    println!(
        "! No --identifier given, so the app ID is {identifier}. Choose your own before publishing: the stores make it permanent."
    );
    identifier
}

fn doctor(here: &Path, native_only: bool) -> ExitCode {
    // Node builds web pages: an app with none, on native screens alone, doesn't need it...
    let pages = Project::find(here).map_or(true, |project| project.dir.join("package.json").is_file());
    let report = doctor::run_for_build(here, !native_only && pages);

    for check in &report.checks {
        let mark = match check.status {
            Status::Ok => "✓",
            Status::Warning => "!",
            Status::Missing => "✗",
        };
        println!("{mark} {:<22} {}", check.name, check.found);
        if let Some(fix) = &check.fix {
            println!("  {:<22} → {fix}", "");
        }
    }

    println!();
    if report.is_ready() {
        println!("Ready to build Android apps.");
        ExitCode::SUCCESS
    } else {
        println!("Fix the ✗ items above, then run `laranative doctor` again.");
        ExitCode::FAILURE
    }
}

fn install(
    here: &Path,
    name: Option<String>,
    identifier: Option<String>,
    path: Option<PathBuf>,
    output: &Output,
) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };

    let name = name.or_else(|| project.app_name()).unwrap_or_else(|| title_case(&project.package));
    let identifier = identifier.unwrap_or_else(|| default_identifier(&project.package));
    let Some(source) = source(path) else { return ExitCode::FAILURE };

    let options = install::Options { name, identifier, source };
    match install::install(&project, &options, &|event| output.show(event)) {
        Ok(installed) => {
            println!();
            println!(
                "LaraNative is installed. The phone app is {} in {}.",
                installed.native_package,
                installed.native_dir.display()
            );
            if project.dir.join("package.json").is_file() {
                println!("Next: build the frontend (npm run build), then `laranative run android`.");
            } else {
                println!("Next: `laranative run android`. The app starts on `/`'s native screen.");
            }
            ExitCode::SUCCESS
        }
        Err(error) => fail(&error),
    }
}

/// What `laranative new` makes: Laravel Rust or Laravel Go, its frontend, and the starter kit.
struct Kind {
    go: bool,
    frontend: Frontend,
    starter: bool,
}

fn create(
    dir: &Path,
    name: Option<String>,
    identifier: Option<String>,
    path: Option<PathBuf>,
    Kind { go, frontend, starter }: Kind,
    output: &Output,
) -> ExitCode {
    let folder = dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let name = name.unwrap_or_else(|| title_case(&folder));
    let identifier = identifier.unwrap_or_else(|| default_identifier(&folder));
    let Some(source) = source(path) else { return ExitCode::FAILURE };

    let options = install::Options { name, identifier, source };
    let created = if go {
        new::create_go(dir, &options, frontend, starter, &|event| output.show(event))
    } else {
        new::create(dir, &options, frontend, starter, &|event| output.show(event))
    };
    match created {
        Ok(installed) => {
            println!();
            println!("Created {}. Its phone app is {}.", dir.display(), installed.native_package);
            println!("Next: cd {} && laranative run android   (or `laranative dev` for LaraNative Dev)", dir.display());
            if starter && go {
                println!(
                    "Its server, to sign in to: `go run . migrate:fresh --seed`, then `go run . serve`, each with \
                     DATABASE_URL=… in front, a Postgres or MySQL database, and sign in on the phone as \
                     test@example.com, with the password `password`."
                );
            } else if starter {
                println!(
                    "Its server, to sign in to: `cargo run -- migrate:fresh --seed`, then `cargo run`, and sign in on the \
                     phone as test@example.com, with the password `password`."
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            output.replay();
            fail(&error)
        }
    }
}

fn build_android(
    here: &Path,
    targets: &[String],
    native_only: bool,
    require_signing: bool,
    output: &Output,
) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    if !project.is_installed() {
        return fail(&laranative_engine::Error::NotInstalled);
    }
    let Some(triples) = targets.iter().map(|target| android::target_triple(target)).collect::<Option<Vec<_>>>() else {
        eprintln!("✗ Choose an Android target from aarch64, armv7, x86_64, or i686.");
        return ExitCode::FAILURE;
    };
    let mut report = doctor::run_for_build(&project.dir, !native_only && project.dir.join("package.json").is_file());
    report.require_targets(&triples);
    if !report.is_ready() {
        for check in report.checks.iter().filter(|check| check.status == Status::Missing) {
            eprintln!("✗ {}: {}", check.name, check.fix.as_deref().unwrap_or(&check.found));
        }
        return ExitCode::FAILURE;
    }
    let signed = match signing::preflight(&project) {
        Ok(signed) => signed,
        Err(error) => return fail(&error),
    };
    if !signed {
        let message =
            "The project needs an upload key for a signed release. Run `laranative signing android` to create one.";
        if require_signing {
            eprintln!("✗ {message}");
            return ExitCode::FAILURE;
        }
        println!("! Building unsigned. {message}");
    }

    let show = |event| output.show(event);
    let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
    let result = android::build_release(&project, &report.toolchain, &targets, native_only, &show);

    match result {
        Ok(files) => {
            println!();
            for file in &files {
                let kind =
                    if file.extension().is_some_and(|extension| extension == "aab") { "App bundle" } else { "APK" };
                let size = file
                    .metadata()
                    .map(|metadata| format!(" ({:.1} MB)", metadata.len() as f64 / 1_000_000.0))
                    .unwrap_or_default();
                println!("  {kind}{size}  {}", file.display());
            }
            if signed {
                println!("\nSigned with the upload key.");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            output.replay();
            fail(&error)
        }
    }
}

fn build_ios(here: &Path, native_only: bool, output: &Output) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    match laranative_engine::ios::build_release(&project, native_only, &|event| output.show(event)) {
        Ok(ipa) => {
            let size = ipa
                .metadata()
                .map(|metadata| format!(" ({:.1} MB)", metadata.len() as f64 / 1_000_000.0))
                .unwrap_or_default();
            println!();
            println!("  IPA{size}  {}", ipa.display());
            println!("\nUpload it to App Store Connect with Transporter, or `xcrun altool --upload-app`.");
            ExitCode::SUCCESS
        }
        Err(error) => {
            output.replay();
            fail(&error)
        }
    }
}

fn icon(here: &Path, image: &Path, background: Option<&str>, output: &Output) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    let image = if image.is_absolute() { image.to_owned() } else { here.join(image) };
    match laranative_engine::appearance::set_icon(&project, &image, background, &|event| output.show(event)) {
        Ok(kept) => {
            println!();
            println!("✓ The app's icon is {}: each build makes its sizes again when it changes.", kept.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            output.replay();
            fail(&error)
        }
    }
}

fn version(here: &Path, bump: Option<&str>, output: &Output) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    let result = match bump {
        None => laranative_engine::config::version(&project),
        Some(bump) => match bump.parse::<laranative_engine::config::Bump>() {
            Ok(bump) => laranative_engine::config::bump(&project, &bump, &|event| output.show(event)),
            Err(message) => {
                eprintln!("✗ {message}");
                return ExitCode::FAILURE;
            }
        },
    };
    match result {
        Ok((version, code)) => {
            println!("{version} (build {code})");
            ExitCode::SUCCESS
        }
        Err(error) => fail(&error),
    }
}

fn signing_android(here: &Path, output: &Output) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    if !project.is_installed() {
        return fail(&laranative_engine::Error::NotInstalled);
    }

    let toolchain = laranative_engine::toolchain::Toolchain::discover(&project.dir);
    match signing::create(&project, &toolchain, &|event| output.show(event)) {
        Ok(keystore) => {
            println!();
            println!("Release builds are signed with {}.", keystore.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            output.replay();
            fail(&error)
        }
    }
}

/// Where the crates come from: a checkout, or crates.io.
fn source(path: Option<PathBuf>) -> Option<Source> {
    match path.or_else(bundled_checkout) {
        Some(repository) => match repository.canonicalize() {
            Ok(repository) => Some(Source::Path { repository }),
            Err(error) => {
                eprintln!("✗ Can't use `{}` as the LaraNative checkout: {error}", repository.display());
                None
            }
        },
        None => Some(Source::Registry { version: env!("CARGO_PKG_VERSION").to_owned() }),
    }
}

fn serve(here: &Path, port: u16, open_console: bool, hot: bool, build_client: bool, output: &Output) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };

    // The app's own output is the point here, and phones coming and going...
    let show = |event: Event| match event {
        Event::Serving { app, link, console, dev_app } => {
            if let Some(code) = dev::terminal_qr(&link) {
                println!("\n{code}");
            }
            println!("  Scan this with the LaraNative Dev app, on the same Wi-Fi as this computer.");
            println!("  App:          {app}");
            println!("  Link:         {link}");
            if let Some(dev_app) = dev_app {
                println!("  No LaraNative Dev on the phone yet? Open {dev_app} on it.");
            }
            println!("  Dev console:  {console}   (phones, emulators, simulators, preview and DevTools)\n");
            if open_console {
                open_in_browser(&console);
            }
        }
        Event::Output { line } => println!("{line}"),
        Event::Step { title } => println!("› {title}"),
        Event::Warning { message } => println!("! {message}"),
        Event::Info { message } => println!("  {message}"),
        Event::Created { .. } | Event::Updated { .. } => {}
    };

    // Ctrl+C (or being told to stop) stops the app, then the dev server, which tidies up after
    // itself...
    static STOP: AtomicBool = AtomicBool::new(false);
    if ctrlc::set_handler(|| {
        if STOP.swap(true, Ordering::Relaxed) {
            std::process::exit(130);
        }
    })
    .is_err()
    {
        eprintln!("! Ctrl+C will stop the dev server without tidying up");
    }
    let checkout = bundled_checkout();
    let dev_app = if build_client {
        let Some(checkout) = checkout.as_deref() else {
            eprintln!("✗ Building LaraNative Dev needs a CLI built from a LaraNative checkout.");
            return ExitCode::FAILURE;
        };
        let toolchain = laranative_engine::toolchain::Toolchain::discover(checkout);
        match laranative_engine::dev_app::build(checkout, &toolchain, &android::RELEASE_TARGETS, &|event| {
            output.show(event)
        }) {
            Ok(apk) => Some(apk),
            Err(error) => {
                output.replay();
                return fail(&error);
            }
        }
    } else {
        dev::find_dev_app(checkout.as_deref())
    };
    let options = dev::Options { port, dev_app, hot };
    match dev::run(&project, &options, &STOP, &show) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

fn open_in_browser(url: &str) {
    let opened = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else if cfg!(windows) {
        std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if opened.is_err() {
        println!("Open the dev console: {url}");
    }
}

fn run_ios(
    here: &Path,
    simulator: Option<String>,
    device: Option<String>,
    native_only: bool,
    output: &Output,
) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    let destination = match device {
        Some(device) => laranative_engine::ios::Destination::Device(device),
        None => laranative_engine::ios::Destination::Simulator(simulator),
    };
    let started = std::time::Instant::now();
    match laranative_engine::ios::run(&project, &destination, native_only, &|event| output.show(event)) {
        Ok(place) => {
            println!();
            println!("✓ Running on {place}, in {:.1}s.", started.elapsed().as_secs_f32());
            ExitCode::SUCCESS
        }
        Err(error) => {
            output.replay();
            fail(&error)
        }
    }
}

fn run_android(here: &Path, serial: Option<&str>, native_only: bool, watch: bool, output: &Output) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    if !project.is_installed() {
        return fail(&laranative_engine::Error::NotInstalled);
    }

    let mut report = doctor::run_for_build(&project.dir, !native_only && project.dir.join("package.json").is_file());
    let device = match choose_device(&report.devices, serial) {
        Ok(device) => device,
        Err(message) => {
            eprintln!("✗ {message}");
            return ExitCode::FAILURE;
        }
    };
    let toolchain = &report.toolchain;
    let Some(target) = android::abi(toolchain, &device.serial).as_deref().and_then(android::target_for) else {
        eprintln!("✗ Couldn't tell which CPU {} has.", device.serial);
        return ExitCode::FAILURE;
    };

    let device = device.clone();
    let triple = android::target_triple(target).expect("known Android ABI");
    report.require_targets(&[triple]);
    if !report.is_ready() {
        for check in report.checks.iter().filter(|check| check.status == Status::Missing) {
            eprintln!("✗ {}: {}", check.name, check.fix.as_deref().unwrap_or(&check.found));
        }
        return ExitCode::FAILURE;
    }
    let toolchain = &report.toolchain;
    println!("Targeting {} ({}, {target})", device.model.as_deref().unwrap_or("Android device"), device.serial);

    let show = |event| output.show(event);
    let phone = device.model.as_deref().unwrap_or(&device.serial).to_owned();
    let build_and_deliver = || {
        let started = std::time::Instant::now();
        let delivered = android::build(&project, toolchain, &[target], native_only, &show)
            .and_then(|apk| quick::deliver(&project, toolchain, &device, &apk, &show));
        (delivered, started.elapsed())
    };

    let (delivered, took) = build_and_deliver();
    match delivered {
        Ok(delivered) => {
            println!();
            println!("✓ {} Running on {phone}, in {:.1}s.", said(delivered), took.as_secs_f32());
        }
        Err(error) => {
            output.replay();
            return fail(&error);
        }
    }
    if !watch {
        return ExitCode::SUCCESS;
    }

    static STOP: AtomicBool = AtomicBool::new(false);
    let _ = ctrlc::set_handler(|| STOP.store(true, Ordering::Relaxed));
    println!("\nWatching {} for changes. Ctrl+C stops.", project.dir.display());
    let watched = quick::watch(&project, &STOP, |change| {
        let started = std::time::Instant::now();
        let delivered = match change {
            Change::Rust => build_and_deliver().0,
            Change::Frontend | Change::Files if native_only => return,
            Change::Frontend | Change::Files => {
                let built = if change == Change::Frontend { frontend::build(&project, &show) } else { Ok(()) };
                built.and_then(|()| quick::send_files(&project, toolchain, &device, &show)).and_then(
                    |sent| match sent {
                        Some(delivered) => Ok(delivered),
                        // ...with nothing noted for this phone, the next build sends everything...
                        None => build_and_deliver().0,
                    },
                )
            }
        };
        match delivered {
            Ok(delivered) => println!("✓ {} {:.1}s.\n", said(delivered), started.elapsed().as_secs_f32()),
            Err(error) => {
                output.replay();
                eprintln!("✗ {error}\n  Still watching: save again once it's fixed.\n");
            }
        }
    });
    match watched {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

/// What reached the phone, said briefly.
fn said(delivered: Delivered) -> String {
    let files = |count: usize| if count == 1 { "1 file".to_owned() } else { format!("{count} files") };
    match delivered {
        Delivered::Installed => "Installed the app.".to_owned(),
        Delivered::Unchanged => "The app was as installed: restarted it.".to_owned(),
        Delivered::Files { sent: 0, removed: 0 } => "Nothing to send.".to_owned(),
        Delivered::Files { sent, removed: 0 } => format!("Sent {} and restarted the app.", files(sent)),
        Delivered::Files { sent, removed } => {
            format!("Sent {}, removed {}, and restarted the app.", files(sent), files(removed))
        }
    }
}

/// The device to run on: the one named, or the only one ready.
fn choose_device<'a>(devices: &'a [Device], serial: Option<&str>) -> Result<&'a Device, String> {
    let ready: Vec<&Device> = devices.iter().filter(|device| device.is_ready()).collect();
    let list = || {
        ready
            .iter()
            .map(|device| format!("{} ({})", device.serial, device.model.as_deref().unwrap_or("unknown")))
            .collect::<Vec<_>>()
            .join(", ")
    };

    match (serial, ready.as_slice()) {
        (Some(serial), _) => ready
            .iter()
            .copied()
            .find(|device| device.serial == serial)
            .ok_or_else(|| format!("No ready device is {serial}. Ready: {}", list())),
        (None, []) => {
            Err("No phone or emulator is ready. Connect a phone with USB debugging on, or start an emulator."
                .to_owned())
        }
        (None, [device]) => Ok(device),
        (None, _) => Err(format!("More than one device is ready; choose one with --device: {}", list())),
    }
}

/// Shows a job's steps as they happen. Tools' output is shown with --verbose, and otherwise kept
/// so the end of it can be shown if the job fails.
struct Output {
    verbose: bool,
    recent: Mutex<VecDeque<String>>,
    /// Icons created since the last other event: a list of 55 icons helps nobody.
    icons: Mutex<Option<(PathBuf, usize)>>,
}

impl Output {
    const KEEP: usize = 40;

    fn new(verbose: bool) -> Self {
        Self { verbose, recent: Mutex::new(VecDeque::with_capacity(Self::KEEP)), icons: Mutex::new(None) }
    }

    fn show(&self, event: Event) {
        let mut icons = self.icons.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Event::Created { path } = &event
            && let Some(dir) = icons_dir(path)
        {
            match icons.as_mut() {
                Some((_, count)) => *count += 1,
                None => *icons = Some((dir, 1)),
            }
            return;
        }
        if let Some((dir, count)) = icons.take() {
            println!("  + {}/ ({count} files)", dir.display());
        }
        drop(icons);

        match event {
            Event::Step { title } => println!("› {title}"),
            Event::Created { path } => println!("  + {}", path.display()),
            Event::Updated { path, change } => println!("  ~ {}: {change}", path.display()),
            Event::Info { message } => println!("  {message}"),
            Event::Warning { message } => println!("  ! {message}"),
            Event::Serving { console, .. } => println!("  Dev console: {console}"),
            Event::Output { line } if self.verbose => println!("    {line}"),
            Event::Output { line } => {
                let mut recent = self.recent.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if recent.len() == Self::KEEP {
                    recent.pop_front();
                }
                recent.push_back(line);
            }
        }
    }

    /// Show the tools' last lines, after a failure.
    fn replay(&self) {
        let recent = self.recent.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if recent.is_empty() {
            return;
        }
        eprintln!("\nThe last {} lines the tools printed:", recent.len());
        for line in recent.iter() {
            eprintln!("    {line}");
        }
    }
}

/// The `icons` directory `path` is in, if any.
fn icons_dir(path: &Path) -> Option<PathBuf> {
    path.ancestors().find(|ancestor| ancestor.file_name().is_some_and(|name| name == "icons")).map(Path::to_path_buf)
}

fn plugin(here: &Path, action: PluginAction, output: &Output) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    let show = |event| output.show(event);
    let changed = match action {
        PluginAction::Add { names } => plugins::add(&project, &names, &show),
        PluginAction::Remove { names } => plugins::remove(&project, &names, &show),
        PluginAction::List => {
            let enabled = match plugins::enabled(&project) {
                Ok(enabled) => enabled,
                Err(error) => return fail(&error),
            };
            for plugin in plugins::catalog() {
                let mark = if plugin.is_always_on() {
                    "·"
                } else if enabled.iter().any(|included| included.name() == plugin.name()) {
                    "✓"
                } else {
                    " "
                };
                println!("{mark} {:<15} {}", plugin.name(), plugin.manifest.summary);
            }
            let others: Vec<_> = enabled.iter().filter(|plugin| plugin.kind == plugins::Kind::Other).collect();
            if !others.is_empty() {
                println!("\n  Others' plugins:");
                for plugin in others {
                    println!("✓ {:<15} {}", plugin.name(), plugin.manifest.summary);
                }
            }
            println!(
                "\n  ✓ the app includes it   · every app has it. Add others with `laranative plugin add <name>`, or another's by its folder or crate."
            );
            return ExitCode::SUCCESS;
        }
    };
    match changed {
        Ok(changed) => {
            for plugin in changed {
                let manifest = &plugin.manifest;
                if plugin.kind == plugins::Kind::App {
                    // Rust in the app itself, with no bridge functions...
                    println!("✓ {}: laranative::{}", manifest.name, manifest.name);
                } else if manifest.functions.is_empty() {
                    // ...or a part of native screens, such as a map...
                    println!("✓ {}: {}", manifest.name, manifest.summary);
                } else {
                    println!("✓ {}: {}", manifest.name, manifest.functions.join(", "));
                }
            }
            println!(
                "  Rebuild the app (`laranative run android`) for the change to reach the phone. LaraNative Dev has LaraNative's own already."
            );
            ExitCode::SUCCESS
        }
        Err(error) => fail(&error),
    }
}

fn links(here: &Path, action: LinksAction, output: &Output) -> ExitCode {
    use laranative_engine::links;

    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    let show = |event| output.show(event);
    let current = match action {
        LinksAction::Add { links } => links::add(&project, &links, &show),
        LinksAction::Remove { links } => links::remove(&project, &links, &show),
        LinksAction::List => links::list(&project),
    };
    let current = match current {
        Ok(current) => current,
        Err(error) => return fail(&error),
    };
    if current.is_empty() {
        println!("No links open the app. Add its website's with `laranative links add https://example.com`.");
        return ExitCode::SUCCESS;
    }
    for link in &current {
        println!("✓ {link}");
    }
    if current.iter().any(|link| matches!(link, links::Link::Website { .. })) {
        println!(
            "\n  The website says which apps may open its links, at /.well-known/assetlinks.json (Android)\n  \
             and /.well-known/apple-app-site-association (iOS). A Laravel Rust website serves both with\n  \
             laranative::links::routes: see docs/guide/links.md."
        );
    }
    println!("  Rebuild the app (`laranative run android`) for the change to reach the phone.");
    ExitCode::SUCCESS
}

fn updates(here: &Path, action: UpdatesAction, output: &Output) -> ExitCode {
    use laranative_engine::updates;

    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    let show = |event| output.show(event);
    let folder = |to: Option<PathBuf>| to.map(|to| if to.is_absolute() { to } else { here.join(to) });
    let (published, reverted) = match action {
        UpdatesAction::On { url } => match updates::on(&project, &url, &show) {
            Ok(status) => {
                println!("\n✓ Release builds look for updates at {}", status.config.url);
                match status.key {
                    Some(key) => println!(
                        "  The key that signs them is {}.\n  \
                         Back it up, and keep it out of Git: phones only take updates it signed.",
                        key.display()
                    ),
                    None => println!(
                        "  The key that signs them isn't on this computer: copy it here to publish them \
                         ({} says where it is).",
                        updates::KEY_VARIABLE
                    ),
                }
                println!(
                    "\n  Next: a new release for the stores, as phones only look for updates with one built from now on.\n  \
                     Then `laranative updates publish`. docs/guide/updates.md has the rest."
                );
                return ExitCode::SUCCESS;
            }
            Err(error) => return fail(&error),
        },
        UpdatesAction::Off => match updates::off(&project, &show) {
            Ok(()) => {
                println!(
                    "✓ New builds don't look for updates. Phones that have one that does still will: to send them \
                     back to\n  the files they were built with, use `laranative updates revert` before turning \
                     updates off."
                );
                return ExitCode::SUCCESS;
            }
            Err(error) => return fail(&error),
        },
        UpdatesAction::Status => return updates_status(&project),
        UpdatesAction::Publish { build, to, force } => {
            (updates::publish(&project, &updates::Options { build, to: folder(to), force }, &show), false)
        }
        UpdatesAction::Revert { build, to, force } => {
            (updates::revert(&project, &updates::Options { build, to: folder(to), force }, &show), true)
        }
    };
    let published = match published {
        Ok(published) => published,
        Err(error) => {
            output.replay();
            return fail(&error);
        }
    };

    let version = published.version.map(|version| format!(" ({version})")).unwrap_or_default();
    println!();
    if published.unchanged {
        println!("✓ Build {}{version} has this already: nothing changed since it was last published.", published.build);
    } else if reverted {
        println!("✓ Build {}{version} goes back to the files it was built with.", published.build);
    } else {
        println!(
            "✓ An update for build {}{version}: {} files, {:.1} MB, {} of them new here.",
            published.build,
            published.files,
            published.bytes as f64 / 1_000_000.0,
            published.added
        );
    }
    println!(
        "  Copy what's in {} to your web server,\n  for phones to find it at {}.\n  \
         They look while the app is open, and have it the next time it starts.",
        published.dir.display(),
        published.url
    );
    ExitCode::SUCCESS
}

fn updates_status(project: &Project) -> ExitCode {
    let status = match laranative_engine::updates::status(project) {
        Ok(Some(status)) => status,
        Ok(None) => {
            println!(
                "The app doesn't have updates on. `laranative updates on https://example.com/updates` turns them on, \
                 with where on\nyour web server they'll be."
            );
            return ExitCode::SUCCESS;
        }
        Err(error) => return fail(&error),
    };
    println!("✓ Release builds look for updates at {}", status.config.url);
    match status.key {
        Some(key) => println!("✓ The key that signs them is {}", key.display()),
        None => println!("! The key that signs them isn't on this computer, so it can't publish any"),
    }
    if status.config.builds.is_empty() {
        println!("  No release has been built since they were turned on.");
    }
    for (build, release) in status.config.builds.iter().rev() {
        let platforms: Vec<&str> = [("Android", &release.android), ("iOS", &release.ios)]
            .into_iter()
            .filter(|(_, code)| code.is_some())
            .map(|(platform, _)| platform)
            .collect();
        println!(
            "  Build {build} ({}), {}{}",
            release.version,
            platforms.join(" and "),
            if release.native_only { ", native-only" } else { "" }
        );
    }
    ExitCode::SUCCESS
}

fn logs_android(here: &Path, serial: Option<&str>) -> ExitCode {
    let project = match Project::find(here) {
        Ok(project) => project,
        Err(error) => return fail(&error),
    };
    let toolchain = laranative_engine::toolchain::Toolchain::discover(&project.dir);
    let devices = toolchain.devices();
    let device = match choose_device(&devices, serial) {
        Ok(device) => device,
        Err(message) => {
            eprintln!("✗ {message}");
            return ExitCode::FAILURE;
        }
    };

    static STOP: AtomicBool = AtomicBool::new(false);
    let _ = ctrlc::set_handler(|| STOP.store(true, Ordering::Relaxed));
    let show = |event: Event| match event {
        Event::Output { line } => println!("{line}"),
        Event::Step { title } => println!("› {title}"),
        Event::Warning { message } => println!("! {message}"),
        Event::Info { message } => println!("  {message}"),
        _ => {}
    };
    match android::logs(&project, &toolchain, device, &STOP, &show) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

fn build_dev_app(targets: &[String], store: bool, output: &Output) -> ExitCode {
    let Some(checkout) = bundled_checkout() else {
        eprintln!("✗ LaraNative Dev is built from a LaraNative checkout, and this `laranative` wasn't built from one");
        return ExitCode::FAILURE;
    };
    let toolchain = laranative_engine::toolchain::Toolchain::discover(&checkout);
    let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
    let report = |event| output.show(event);
    if store {
        return match laranative_engine::dev_app::build_for_store(&checkout, &toolchain, &targets, &report) {
            Ok(bundle) => {
                let size = std::fs::metadata(&bundle).map(|metadata| metadata.len() / 1_000_000).unwrap_or_default();
                println!("✓ LaraNative Dev for Google Play ({size} MB): {}", bundle.display());
                println!(
                    "  Upload it in the Play Console. Each upload needs a higher version (apps/dev-app/native/tauri.conf.json)."
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                output.replay();
                fail(&error)
            }
        };
    }
    match laranative_engine::dev_app::build(&checkout, &toolchain, &targets, &report) {
        Ok(apk) => {
            let size = std::fs::metadata(&apk).map(|metadata| metadata.len() / 1_000_000).unwrap_or_default();
            println!("✓ LaraNative Dev ({size} MB): {}", apk.display());
            println!(
                "  `laranative dev` offers it to phones: scan \"Get the app\" in the dev console, or Install LaraNative Dev under Devices."
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            output.replay();
            fail(&error)
        }
    }
}

fn dev_app_signing(output: &Output) -> ExitCode {
    let here = std::env::current_dir().unwrap_or_default();
    let toolchain = laranative_engine::toolchain::Toolchain::discover(&bundled_checkout().unwrap_or(here));
    match laranative_engine::dev_app::create_upload_key(&toolchain, &|event| output.show(event)) {
        Ok(keystore) => {
            println!("✓ LaraNative Dev's upload key: {}", keystore.display());
            println!("  `laranative dev-app build --store` signs its app bundle with it.");
            ExitCode::SUCCESS
        }
        Err(error) => {
            output.replay();
            fail(&error)
        }
    }
}

/// The LaraNative checkout this binary was built from, while the crates aren't on crates.io.
fn bundled_checkout() -> Option<PathBuf> {
    let checkout = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    checkout.join("crates/laranative-runtime/Cargo.toml").is_file().then(|| checkout.canonicalize().unwrap_or(checkout))
}

fn fail(error: &laranative_engine::Error) -> ExitCode {
    eprintln!("✗ {error}");
    ExitCode::FAILURE
}

fn title_case(package: &str) -> String {
    package
        .split(['-', '_'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
