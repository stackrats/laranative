//! iOS, on a Mac with Xcode: build the app for the iPhone simulator, or for an iPhone connected to
//! the Mac, install it there and open it.
//!
//! For the simulator, it runs Tauri's `ios build` for the simulator's architecture, installs the
//! app with `simctl` and opens it, then follows what it prints. The simulator needs no signing:
//! LaraNative sets the Xcode project's simulator builds unsigned. For an iPhone, it runs Tauri's
//! `ios run`, and the app's signed for development, with the team in
//! `native/tauri.conf.json` (`bundle.iOS.developmentTeam`). A Laravel Go app is linked into the
//! app as a static library (`laranative_build::go_app`).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::events::{Event, Reporter};
use crate::project::{Language, Project};
use crate::updates::Platform;
use crate::{Error, frontend, process, updates};

/// Where the app runs: a simulator, by its name or UDID, or an iPhone, by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    /// The simulator with this id, or the booted one, or else the newest iPhone simulator, booted.
    Simulator(Option<String>),
    /// The iPhone connected to the Mac with this name.
    Device(String),
}

/// Build the app for `destination`, install it there, and open it. Returns what it ran on.
///
/// # Errors
///
/// Returns an error off a Mac, without Xcode, when there's no simulator, or when the build,
/// install or launch fails.
pub fn run(
    project: &Project,
    destination: &Destination,
    native_only: bool,
    reporter: &dyn Reporter,
) -> Result<String, Error> {
    prepare(project, reporter)?;
    if !native_only && project.dir.join("package.json").is_file() {
        frontend::build_if_changed(project, reporter)?;
    }
    let native = project.native_dir();

    let name = match destination {
        Destination::Simulator(id) => {
            let simulator = simulator(id.as_deref(), reporter)?;
            run_on_simulator(project, &simulator, native_only, reporter)?;
            return Ok(simulator.name);
        }
        Destination::Device(id) => id.clone(),
    };
    reporter.report(Event::Step { title: format!("Building the iOS app for {name}, and opening it") });
    let mut args = vec!["tauri", "ios", "run", name.as_str(), "--no-watch"];
    if native_only {
        args.extend(["--features", "native-only"]);
    }
    process::run("cargo", &args, &native, &debug_env(project), reporter)?;
    Ok(name)
}

/// Check this is a Mac with Xcode, and bring the Xcode project up to date with the app: made if
/// it isn't yet, with the app's settings, plugins, icons and launch screen.
fn prepare(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    if !cfg!(target_os = "macos") {
        return Err(Error::Toolchain("iOS apps are built on a Mac with Xcode: run this there".to_owned()));
    }
    xcrun(&["--find", "simctl"]).map_err(|_| {
        Error::Toolchain("Xcode wasn't found: install it from the App Store, and open it once".to_owned())
    })?;
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    let native = project.native_dir();
    // The app's ID, version and name from its `.env`, before Tauri reads them...
    crate::config::sync(project, reporter)?;
    if !native.join("gen/apple").is_dir() {
        reporter.report(Event::Step { title: "Generating the Xcode project".to_owned() });
        process::run("cargo", &["tauri", "ios", "init", "--ci"], &native, &[], reporter)?;
        crate::appearance::place_icons(project, Platform::Ios)?;
    }
    patch_xcode_project(project, reporter)?;
    add_privacy_manifest(project, reporter)?;
    // The plugins' usage descriptions and entitlements, as they are now, and the icons and launch
    // screen...
    crate::plugins::sync_ios(project, reporter)?;
    crate::appearance::sync(project, reporter)
}

/// What a debug build is told of the app.
fn debug_env(project: &Project) -> Vec<(&'static str, std::ffi::OsString)> {
    updates::try_env().into_iter().chain(updates::translations_env(project)).collect()
}

/// The team that signs the app: `bundle.iOS.developmentTeam` in `native/tauri.conf.json`, or
/// `APPLE_DEVELOPMENT_TEAM`, as Tauri reads them.
fn team(project: &Project) -> Option<String> {
    let conf: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(project.native_dir().join("tauri.conf.json")).ok()?).ok()?;
    conf.pointer("/bundle/iOS/developmentTeam")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .or_else(|| std::env::var("APPLE_DEVELOPMENT_TEAM").ok())
        .filter(|team| !team.trim().is_empty())
}

/// Build the app for the App Store and TestFlight: an IPA, signed for distribution by the team in
/// `native/tauri.conf.json` (`bundle.iOS.developmentTeam`), with Xcode's automatic signing.
/// Returns the IPA, for Transporter, or `xcrun altool --upload-app`.
///
/// # Errors
///
/// Returns an error off a Mac, without Xcode or a team, or when the build fails or makes no IPA.
pub fn build_release(project: &Project, native_only: bool, reporter: &dyn Reporter) -> Result<PathBuf, Error> {
    prepare(project, reporter)?;
    if team(project).is_none() {
        return Err(Error::Toolchain(
            "the App Store's build is signed by your team: set bundle.iOS.developmentTeam in \
             native/tauri.conf.json to your team's ID (Xcode, Settings, Accounts), or APPLE_DEVELOPMENT_TEAM"
                .to_owned(),
        ));
    }
    if !native_only && project.dir.join("package.json").is_file() {
        frontend::build(project, reporter)?;
    }
    let code = updates::compiled_if_on(project, reporter)?;
    reporter.report(Event::Step { title: "Building the iOS app for the App Store".to_owned() });
    let started = std::time::SystemTime::now();
    let mut args = vec!["tauri", "ios", "build", "--ci", "--export-method", "app-store-connect"];
    if native_only {
        args.extend(["--features", "native-only"]);
    }
    // Phones download every byte: no symbols, for this build only...
    let mut env = vec![("CARGO_PROFILE_RELEASE_STRIP", "symbols".into())];
    env.extend(updates::translations_env(project));
    process::run("cargo", &args, &project.native_dir(), &env, reporter)?;

    let build = project.native_dir().join("gen/apple/build");
    let ipa = newest_ipa(&build, started).ok_or_else(|| Error::Read {
        path: build,
        source: std::io::Error::new(std::io::ErrorKind::NotFound, "the build made no IPA"),
    })?;
    updates::record(project, updates::Platform::Ios, native_only, code, reporter)?;
    Ok(ipa)
}

/// When the app bundle at `app` last changed: the newest of the bundle and what's in it, such as its
/// executable and `Info.plist`. A build that changes only those leaves the bundle's own time as it
/// was.
fn last_changed(app: &Path) -> Option<std::time::SystemTime> {
    let modified = |path: &Path| std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok();
    let inside = std::fs::read_dir(app).ok()?.filter_map(Result::ok).filter_map(|entry| modified(&entry.path()));
    inside.chain(modified(app)).max()
}

/// The newest IPA under `dir` written since `since`.
fn newest_ipa(dir: &Path, since: std::time::SystemTime) -> Option<PathBuf> {
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).ok()?.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|extension| extension == "ipa")
                && let Ok(modified) = entry.metadata().and_then(|metadata| metadata.modified())
                && modified >= since
                && newest.as_ref().is_none_or(|(at, _)| modified > *at)
            {
                newest = Some((modified, path));
            }
        }
    }
    newest.map(|(_, path)| path)
}

/// Build the app for the simulator, install it there and open it, following what it prints until
/// it's closed. Tauri's `ios run` builds for an iPhone first, whatever it runs on, which needs a
/// development team; its `ios build`, for the simulator's architecture alone, doesn't. After its
/// build it archives the app, which a simulator doesn't need, and which Xcode 26 does for an
/// iPhone whatever it's asked (on an Intel Mac, at least), so it fails without a team: then the
/// app its build made, in Xcode's derived data, is the one.
fn run_on_simulator(
    project: &Project,
    simulator: &Simulator,
    native_only: bool,
    reporter: &dyn Reporter,
) -> Result<(), Error> {
    let native = project.native_dir();
    reporter.report(Event::Step { title: format!("Building the iOS app for {}", simulator.name) });
    // The simulator runs the Mac's own architecture...
    let target = if cfg!(target_arch = "aarch64") { "aarch64-sim" } else { "x86_64" };
    let mut args = vec!["tauri", "ios", "build", "--debug", "--ci", "--target", target];
    if native_only {
        args.extend(["--features", "native-only"]);
    }
    let started = std::time::SystemTime::now();
    let built = process::run("cargo", &args, &native, &debug_env(project), reporter);

    let fresh = |app: &std::path::PathBuf| last_changed(app).is_some_and(|modified| modified >= started);
    let archived = built_app(&native.join("gen/apple/build")).filter(|app| fresh(app));
    let app = match (built, archived) {
        (Ok(()), Some(app)) => app,
        (built, _) => {
            let derived = std::env::var_os("HOME").and_then(|home| {
                derived_app(&Path::new(&home).join("Library/Developer/Xcode/DerivedData"), &project.native_package())
            });
            match (built, derived.filter(|app| fresh(app))) {
                (Ok(()), Some(app)) => app,
                (Err(_), Some(app)) => {
                    reporter.report(Event::Info {
                        message: "Tauri's archive of the app failed, which the simulator doesn't need: opening the app its build made".to_owned(),
                    });
                    app
                }
                (Err(error), None) => return Err(error),
                (Ok(()), None) => {
                    return Err(Error::Toolchain(
                        "the build made no app: look in native/gen/apple/build for what it made".to_owned(),
                    ));
                }
            }
        }
    };
    let identifier = crate::android::identifier(project)?;
    reporter.report(Event::Step { title: format!("Opening the app on {}", simulator.name) });
    let app = app.to_string_lossy();
    run_xcrun(&["simctl", "install", &simulator.udid, &app], reporter)?;
    run_xcrun(
        &["simctl", "launch", "--terminate-running-process", "--console-pty", &simulator.udid, &identifier],
        reporter,
    )
}

/// The newest simulator app Xcode built for the project `project`, in `derived_data`, where Xcode
/// keeps each project's builds: `{project}-{hash}/Build/Products/{configuration}-iphonesimulator`.
fn derived_app(derived_data: &Path, project: &str) -> Option<std::path::PathBuf> {
    let prefix = format!("{project}-");
    std::fs::read_dir(derived_data)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .filter_map(|entry| std::fs::read_dir(entry.path().join("Build/Products")).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with("-iphonesimulator"))
        .filter_map(|entry| std::fs::read_dir(entry.path()).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "app") && path.is_dir())
        .max_by_key(|path| std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok())
}

/// The newest app in `dir`'s folders, where Tauri puts each architecture's build.
fn built_app(dir: &Path) -> Option<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|folder| std::fs::read_dir(folder.path()).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "app") && path.is_dir())
        .max_by_key(|path| std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok())
}

/// The Xcode project's settings LaraNative needs, in the project and in `project.yml`, which Tauri
/// regenerates it from: simulator builds unsigned, as they can be, so the simulator needs no
/// development team; and for a Laravel Go app, the system's DNS resolver, which Go's runtime
/// calls and Cargo can't link into the app for it.
fn patch_xcode_project(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    // (Setting, as the project has it, as project.yml has it, what it does.)
    let mut settings = vec![(
        "CODE_SIGNING_ALLOWED[sdk=iphonesimulator*]",
        "\"CODE_SIGNING_ALLOWED[sdk=iphonesimulator*]\" = NO;",
        "CODE_SIGNING_ALLOWED[sdk=iphonesimulator*]: NO",
        "simulator builds are unsigned",
    )];
    if project.language == Language::Go {
        settings.push((
            "OTHER_LDFLAGS",
            "OTHER_LDFLAGS = (\"$(inherited)\", \"-lresolv\", );",
            "OTHER_LDFLAGS: $(inherited) -lresolv",
            "the Go app's DNS resolver is linked",
        ));
    }

    let apple = project.native_dir().join("gen/apple");
    let Ok(entries) = std::fs::read_dir(&apple) else { return Ok(()) };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let (file, xcode) = if path.extension().is_some_and(|extension| extension == "xcodeproj") {
            (path.join("project.pbxproj"), true)
        } else if path.file_name().is_some_and(|name| name == "project.yml") {
            (path, false)
        } else {
            continue;
        };
        let Ok(mut text) = std::fs::read_to_string(&file) else { continue };
        let mut changes = Vec::new();
        for (name, in_project, in_yml, change) in &settings {
            if text.contains(name) {
                continue;
            }
            let patched = if xcode {
                // ...in each of the app target's configurations, beside its entitlements...
                insert_after_lines(&text, "\t\t\t\tCODE_SIGN_ENTITLEMENTS = ", &format!("\t\t\t\t{in_project}\n"))
            } else {
                insert_after_lines(&text, "        EXCLUDED_ARCHS[sdk=iphoneos*]: ", &format!("        {in_yml}\n"))
            };
            if patched != text {
                text = patched;
                changes.push(*change);
            }
        }
        if !changes.is_empty() {
            std::fs::write(&file, &text).map_err(|source| Error::Write { path: file.clone(), source })?;
            reporter.report(Event::Updated { path: file, change: changes.join(", ") });
        }
    }
    Ok(())
}

/// What the app says it does with what Apple guards: the app's own file, in `native/`.
const PRIVACY_MANIFEST: &str = "PrivacyInfo.xcprivacy";

/// The one an app starts with: the APIs LaraNative and Laravel use, and nothing collected.
const OWN_PRIVACY_MANIFEST: &str = include_str!("../templates/native/PrivacyInfo.xcprivacy");

/// Put the app's privacy manifest in the app, as App Store Connect refuses one that uses these APIs
/// without it: made in `native/` if there's none, and listed in the Xcode project, and in the
/// `project.yml` Tauri regenerates it from. An app that lists one of its own is left as it is.
fn add_privacy_manifest(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let path = project.native_dir().join(PRIVACY_MANIFEST);
    match std::fs::read_to_string(&path) {
        Ok(kept) => {
            let missing: Vec<&str> = accessed_apis(OWN_PRIVACY_MANIFEST)
                .filter(|api| !accessed_apis(&kept).any(|kept| kept == *api))
                .collect();
            if !missing.is_empty() {
                reporter.report(Event::Warning {
                    message: format!(
                        "native/{PRIVACY_MANIFEST} doesn't declare {}, which LaraNative uses: App Store Connect may refuse the app",
                        missing.join(", ")
                    ),
                });
            }
        }
        Err(_) => {
            std::fs::write(&path, OWN_PRIVACY_MANIFEST)
                .map_err(|source| Error::Write { path: path.clone(), source })?;
            reporter.report(Event::Updated { path, change: "what the app does with what Apple guards".to_owned() });
        }
    }

    let apple = project.native_dir().join("gen/apple");
    let Ok(entries) = std::fs::read_dir(&apple) else { return Ok(()) };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        let (file, listed): (_, fn(&str) -> Option<String>) =
            if path.extension().is_some_and(|extension| extension == "xcodeproj") {
                (path.join("project.pbxproj"), in_xcode_project)
            } else if path.file_name().is_some_and(|name| name == "project.yml") {
                (path, in_project_yml)
            } else {
                continue;
            };
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        if text.contains(PRIVACY_MANIFEST) {
            continue;
        }
        let Some(updated) = listed(&text) else {
            reporter.report(Event::Warning {
                message: format!(
                    "couldn't add native/{PRIVACY_MANIFEST} to {}: add it to the app's target in Xcode, or App Store Connect will refuse the app",
                    file.display()
                ),
            });
            continue;
        };
        std::fs::write(&file, updated).map_err(|source| Error::Write { path: file.clone(), source })?;
        reporter.report(Event::Updated { path: file, change: "the app has its privacy manifest".to_owned() });
    }
    Ok(())
}

/// The APIs a privacy manifest gives reasons for, such as `NSPrivacyAccessedAPICategoryDiskSpace`.
fn accessed_apis(manifest: &str) -> impl Iterator<Item = &str> {
    manifest
        .split("<string>")
        .filter_map(|rest| rest.split("</string>").next())
        .filter(|value| value.starts_with("NSPrivacyAccessedAPICategory"))
}

/// The Xcode project `text` with the privacy manifest in the app: beside the launch screen, which
/// Tauri's always has, in each of the four places Xcode lists a file.
fn in_xcode_project(text: &str) -> Option<String> {
    // Xcode's IDs are 24 hexadecimal digits, and need only be the project's own.
    const FILE: &str = "4C4152414E41544956450001 /* PrivacyInfo.xcprivacy */";
    const RESOURCE: &str = "4C4152414E41544956450002 /* PrivacyInfo.xcprivacy in Resources */";
    let mut text = text.to_owned();
    for (after, added) in [
        (
            "/* Begin PBXBuildFile section */\n",
            format!("\t\t{RESOURCE} = {{isa = PBXBuildFile; fileRef = {FILE}; }};\n"),
        ),
        (
            "/* Begin PBXFileReference section */\n",
            format!(
                "\t\t{FILE} = {{isa = PBXFileReference; lastKnownFileType = text.xml; name = {PRIVACY_MANIFEST}; path = ../../{PRIVACY_MANIFEST}; sourceTree = SOURCE_ROOT; }};\n"
            ),
        ),
        (" /* LaunchScreen.storyboard */,\n", format!("\t\t\t\t{FILE},\n")),
        (" /* LaunchScreen.storyboard in Resources */,\n", format!("\t\t\t\t{RESOURCE},\n")),
    ] {
        let at = text.find(after)? + after.len();
        text.insert_str(at, &added);
    }
    Some(text)
}

/// `project.yml`'s `text` with the privacy manifest in the app, beside the launch screen.
fn in_project_yml(text: &str) -> Option<String> {
    let after = "      - path: LaunchScreen.storyboard\n";
    let at = text.find(after)? + after.len();
    Some(format!(
        "{}      - path: ../../{PRIVACY_MANIFEST}\n        buildPhase: resources\n{}",
        &text[..at],
        &text[at..]
    ))
}

/// `text` with `added` after each line that starts with `start`.
fn insert_after_lines(text: &str, start: &str, added: &str) -> String {
    let mut out = String::with_capacity(text.len() + added.len() * 2);
    for line in text.split_inclusive('\n') {
        out.push_str(line);
        if line.starts_with(start) {
            out.push_str(added);
        }
    }
    out
}

/// The simulator to run on: `id`, or the booted one, or else the newest iPhone simulator, which
/// is booted and shown.
fn simulator(id: Option<&str>, reporter: &dyn Reporter) -> Result<Simulator, Error> {
    let listed = xcrun(&["simctl", "list", "devices", "available", "--json"])
        .map_err(|error| Error::Toolchain(format!("couldn't list the simulators: {error}")))?;
    let devices = simulators(&listed);
    let chosen = match id {
        Some(id) => devices.iter().find(|device| device.udid == id || device.name == id).ok_or_else(|| {
            Error::Toolchain(format!("there's no simulator {id}: `xcrun simctl list devices` lists them"))
        })?,
        None => devices
            .iter()
            .find(|device| device.booted)
            .or_else(|| devices.iter().rev().find(|device| device.name.starts_with("iPhone")))
            .ok_or_else(|| {
                Error::Toolchain("there's no iPhone simulator: add one in Xcode's Devices and Simulators".to_owned())
            })?,
    };
    if !chosen.booted {
        reporter.report(Event::Step { title: format!("Starting the simulator {}", chosen.name) });
        run_xcrun(&["simctl", "boot", &chosen.udid], reporter)?;
        let _ = Command::new("open").args(["-a", "Simulator"]).status();
    }
    run_xcrun(&["simctl", "bootstatus", &chosen.udid, "-b"], reporter)?;
    Ok(Simulator { udid: chosen.udid.clone(), name: chosen.name.clone(), booted: true })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Simulator {
    udid: String,
    name: String,
    booted: bool,
}

/// The simulators in `simctl list devices --json`, oldest runtime first.
fn simulators(listed: &str) -> Vec<Simulator> {
    let Ok(listed) = serde_json::from_str::<serde_json::Value>(listed) else {
        return Vec::new();
    };
    let Some(runtimes) = listed["devices"].as_object() else {
        return Vec::new();
    };
    let mut runtimes: Vec<(&String, &serde_json::Value)> =
        runtimes.iter().filter(|(runtime, _)| runtime.contains("iOS")).collect();
    runtimes.sort_by_key(|(runtime, _)| version_of(runtime));
    runtimes
        .into_iter()
        .flat_map(|(_, devices)| devices.as_array().into_iter().flatten())
        .filter_map(|device| {
            Some(Simulator {
                udid: device["udid"].as_str()?.to_owned(),
                name: device["name"].as_str()?.to_owned(),
                booted: device["state"].as_str() == Some("Booted"),
            })
        })
        .collect()
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-18-2` as `[18, 2]`, for sorting.
fn version_of(runtime: &str) -> Vec<u32> {
    runtime.rsplit("iOS-").next().unwrap_or_default().split('-').filter_map(|part| part.parse().ok()).collect()
}

/// `xcrun` with `args`: what it printed, or why it failed.
fn xcrun(args: &[&str]) -> Result<String, String> {
    let output = Command::new("xcrun").args(args).output().map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

fn run_xcrun(args: &[&str], reporter: &dyn Reporter) -> Result<(), Error> {
    process::run("xcrun", args, Path::new("."), &[], reporter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_apps_last_change_is_its_newest_files() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Demo.app");
        let plist = app.join("Info.plist");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(&plist, "<plist/>").unwrap();
        let folder_modified = std::fs::metadata(&app).unwrap().modified().unwrap();
        // Simulate a build that updates an existing file inside the bundle.
        let file = std::fs::OpenOptions::new().write(true).open(&plist).unwrap();
        file.set_modified(folder_modified + std::time::Duration::from_secs(60)).unwrap();
        let file_modified = file.metadata().unwrap().modified().unwrap();
        assert!(file_modified > folder_modified);
        assert_eq!(last_changed(&app), Some(file_modified));
        assert_eq!(last_changed(&dir.path().join("Missing.app")), None);
    }

    #[test]
    fn the_simulator_app_is_found_in_xcodes_derived_data() {
        let dir = tempfile::tempdir().unwrap();
        for app in [
            "demo-native-abc/Build/Products/debug-iphoneos/Demo.app",
            "demo-native-abc/Build/Products/debug-iphonesimulator/Demo.app",
            "other-native-def/Build/Products/debug-iphonesimulator/Other.app",
        ] {
            std::fs::create_dir_all(dir.path().join(app)).unwrap();
        }
        assert_eq!(
            derived_app(dir.path(), "demo-native"),
            Some(dir.path().join("demo-native-abc/Build/Products/debug-iphonesimulator/Demo.app"))
        );
        assert_eq!(derived_app(dir.path(), "missing-native"), None);
    }

    #[test]
    fn a_go_apps_xcode_project_builds_unsigned_for_the_simulator_and_links_dns_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("go.mod"),
            "module example.com/hello\n\ngo 1.27\n\nrequire go.laravel.com v0.7.0\n",
        )
        .unwrap();
        let apple = dir.path().join("native/gen/apple");
        std::fs::create_dir_all(apple.join("hello-native.xcodeproj")).unwrap();
        let config = "\t\t\t\tCODE_SIGN_ENTITLEMENTS = \"hello-native_iOS/hello-native_iOS.entitlements\";\n";
        std::fs::write(apple.join("hello-native.xcodeproj/project.pbxproj"), format!("{config}{config}")).unwrap();
        std::fs::write(apple.join("project.yml"), "      base:\n        EXCLUDED_ARCHS[sdk=iphoneos*]: x86_64\n")
            .unwrap();
        let project = Project::find(dir.path()).unwrap();

        patch_xcode_project(&project, &crate::events::ignore()).unwrap();
        patch_xcode_project(&project, &crate::events::ignore()).unwrap();

        let pbxproj = std::fs::read_to_string(apple.join("hello-native.xcodeproj/project.pbxproj")).unwrap();
        assert_eq!(pbxproj.matches("\"CODE_SIGNING_ALLOWED[sdk=iphonesimulator*]\" = NO;").count(), 2, "{pbxproj}");
        assert_eq!(pbxproj.matches("\"-lresolv\"").count(), 2, "{pbxproj}");
        let yml = std::fs::read_to_string(apple.join("project.yml")).unwrap();
        assert_eq!(yml.matches("\n        CODE_SIGNING_ALLOWED[sdk=iphonesimulator*]: NO\n").count(), 1, "{yml}");
        assert_eq!(yml.matches("\n        OTHER_LDFLAGS: $(inherited) -lresolv\n").count(), 1, "{yml}");
    }

    #[test]
    fn the_booted_or_newest_iphone_simulator_is_found() {
        let listed = r#"{"devices": {
            "com.apple.CoreSimulator.SimRuntime.iOS-18-2": [
                {"udid": "A", "name": "iPhone 16", "state": "Shutdown"}
            ],
            "com.apple.CoreSimulator.SimRuntime.iOS-26-0": [
                {"udid": "B", "name": "iPad Air", "state": "Shutdown"},
                {"udid": "C", "name": "iPhone 17", "state": "Shutdown"}
            ],
            "com.apple.CoreSimulator.SimRuntime.watchOS-11-0": [
                {"udid": "D", "name": "Apple Watch", "state": "Booted"}
            ]
        }}"#;
        let devices = simulators(listed);
        assert_eq!(devices.iter().map(|device| device.udid.as_str()).collect::<Vec<_>>(), ["A", "B", "C"]);
        assert_eq!(devices.iter().rev().find(|device| device.name.starts_with("iPhone")).unwrap().udid, "C");
        assert_eq!(version_of("com.apple.CoreSimulator.SimRuntime.iOS-26-0"), [26, 0]);
    }

    /// The parts of an Xcode project of Tauri's that list its files.
    const XCODE_PROJECT: &str = "/* Begin PBXBuildFile section */
\t\t001C688A9BE3A941627E5491 /* LaunchScreen.storyboard in Resources */ = {isa = PBXBuildFile; fileRef = 9A34F36DCCB98144AC23547D /* LaunchScreen.storyboard */; };
/* End PBXBuildFile section */
/* Begin PBXFileReference section */
\t\t9A34F36DCCB98144AC23547D /* LaunchScreen.storyboard */ = {isa = PBXFileReference; lastKnownFileType = file.storyboard; path = LaunchScreen.storyboard; sourceTree = \"<group>\"; };
/* End PBXFileReference section */
/* Begin PBXGroup section */
\t\t\tchildren = (
\t\t\t\t9A34F36DCCB98144AC23547D /* LaunchScreen.storyboard */,
\t\t\t);
/* End PBXGroup section */
/* Begin PBXResourcesBuildPhase section */
\t\t\tfiles = (
\t\t\t\t001C688A9BE3A941627E5491 /* LaunchScreen.storyboard in Resources */,
\t\t\t);
/* End PBXResourcesBuildPhase section */
";

    #[test]
    fn the_app_has_its_privacy_manifest_once_and_the_apps_own_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("go.mod"),
            "module example.com/hello\n\ngo 1.27\n\nrequire go.laravel.com v0.7.0\n",
        )
        .unwrap();
        let native = dir.path().join("native");
        let xcode = native.join("gen/apple/hello-native.xcodeproj/project.pbxproj");
        let yml = native.join("gen/apple/project.yml");
        std::fs::create_dir_all(xcode.parent().unwrap()).unwrap();
        std::fs::write(&xcode, XCODE_PROJECT).unwrap();
        std::fs::write(&yml, "    sources:\n      - path: LaunchScreen.storyboard\n    info:\n").unwrap();
        let project = Project::find(dir.path()).unwrap();

        let said = std::sync::Mutex::new(Vec::new());
        let reporter = |event: Event| said.lock().unwrap().push(event);
        add_privacy_manifest(&project, &reporter).unwrap();
        add_privacy_manifest(&project, &reporter).unwrap();
        assert!(!said.lock().unwrap().iter().any(|event| matches!(event, Event::Warning { .. })));

        assert_eq!(std::fs::read_to_string(native.join(PRIVACY_MANIFEST)).unwrap(), OWN_PRIVACY_MANIFEST);
        let text = std::fs::read_to_string(&xcode).unwrap();
        let section = |name: &str| {
            text.split(&format!("/* Begin {name} section */")).nth(1).unwrap().split("/* End").next().unwrap()
        };
        for name in ["PBXBuildFile", "PBXFileReference", "PBXGroup", "PBXResourcesBuildPhase"] {
            let lines = section(name).lines().filter(|line| line.contains(PRIVACY_MANIFEST)).count();
            assert_eq!(lines, 1, "{name}: {text}");
        }
        assert!(section("PBXFileReference").contains("path = ../../PrivacyInfo.xcprivacy; sourceTree = SOURCE_ROOT;"));
        assert_eq!(
            std::fs::read_to_string(&yml).unwrap(),
            "    sources:\n      - path: LaunchScreen.storyboard\n      - path: ../../PrivacyInfo.xcprivacy\n        buildPhase: resources\n    info:\n"
        );

        // The app's own, with what it collects, is never written over: it's told what's missing.
        let own = OWN_PRIVACY_MANIFEST
            .replace("NSPrivacyAccessedAPICategoryDiskSpace", "NSPrivacyAccessedAPICategoryActiveKeyboards");
        std::fs::write(native.join(PRIVACY_MANIFEST), &own).unwrap();
        add_privacy_manifest(&project, &reporter).unwrap();
        assert_eq!(std::fs::read_to_string(native.join(PRIVACY_MANIFEST)).unwrap(), own);
        let said = said.into_inner().unwrap();
        let warnings: Vec<_> = said
            .iter()
            .filter_map(|event| if let Event::Warning { message } = event { Some(message.as_str()) } else { None })
            .collect();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("declare NSPrivacyAccessedAPICategoryDiskSpace,"), "{warnings:?}");
    }

    #[test]
    fn a_project_the_privacy_manifest_does_not_fit_is_left_alone() {
        // Without the launch screen beside which it goes, nothing's half done.
        assert_eq!(in_xcode_project(&XCODE_PROJECT.replace("LaunchScreen", "Launch")), None);
        assert_eq!(in_project_yml("    sources: []\n"), None);
    }

    #[test]
    fn laranative_dev_has_its_privacy_manifest_and_icons() {
        let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/dev-app/native");
        // (Only in LaraNative's own repository.)
        let Ok(own) = std::fs::read_to_string(native.join(PRIVACY_MANIFEST)) else { return };
        assert_eq!(own, OWN_PRIVACY_MANIFEST);

        // Tauri alone builds it, from an Xcode project it might have made again.
        let apple = native.join("gen/apple");
        for (listed, times) in [("project.yml", 1), ("laranative-dev-native.xcodeproj/project.pbxproj", 4)] {
            let text = std::fs::read_to_string(apple.join(listed)).unwrap();
            assert_eq!(text.lines().filter(|line| line.contains(PRIVACY_MANIFEST)).count(), times, "{listed}");
            // ...on either kind of Mac: Tauri writes the architectures of the one that made it.
            assert!(text.contains("ARCHS[sdk=iphonesimulator*]"), "{listed}");
        }
        let icon = |folder: &Path| std::fs::read(folder.join("AppIcon-512@2x.png")).unwrap();
        assert!(icon(&native.join("icons/ios")) == icon(&apple.join("Assets.xcassets/AppIcon.appiconset")));
    }
}
