//! Generates, builds, installs and launches the Android app, with the toolchain's paths set so
//! nobody has to export `ANDROID_HOME`, `NDK_HOME` or `JAVA_HOME`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use crate::Error;
use crate::events::{Event, Reporter};
use crate::project::Project;
use crate::toolchain::{Device, Toolchain};
use crate::updates::Platform;
use crate::{frontend, process, signing, updates};

/// Where Tauri writes a debug APK.
const DEBUG_APK: &str = "gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk";

/// The Rust target Tauri builds for a device's CPU, from its ABI such as `arm64-v8a`.
pub fn target_for(abi: &str) -> Option<&'static str> {
    match abi {
        "arm64-v8a" => Some("aarch64"),
        "x86_64" => Some("x86_64"),
        "armeabi-v7a" => Some("armv7"),
        "x86" => Some("i686"),
        _ => None,
    }
}

/// Rust's target triple for a Tauri Android architecture.
pub fn target_triple(target: &str) -> Option<&'static str> {
    match target {
        "aarch64" => Some("aarch64-linux-android"),
        "x86_64" => Some("x86_64-linux-android"),
        "armv7" => Some("armv7-linux-androideabi"),
        "i686" => Some("i686-linux-android"),
        _ => None,
    }
}

/// The CPU ABI of the device `serial`, such as `arm64-v8a` for a phone.
pub fn abi(toolchain: &Toolchain, serial: &str) -> Option<String> {
    let output = Command::new(toolchain.adb.as_ref()?)
        .args(["-s", serial, "shell", "getprop", "ro.product.cpu.abi"])
        .output()
        .ok()?;
    let abi = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!abi.is_empty()).then_some(abi)
}

/// The app ID from `native/tauri.conf.json`, such as `com.example.notes`.
///
/// # Errors
///
/// Returns an error when the file can't be read or has no identifier.
pub fn identifier(project: &Project) -> Result<String, Error> {
    let path = project.native_dir().join("tauri.conf.json");
    let text = std::fs::read_to_string(&path).map_err(|source| Error::Read { path: path.clone(), source })?;
    let config: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| Error::Manifest { path: path.clone(), message: error.to_string() })?;
    config
        .get("identifier")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or(Error::Manifest { path, message: "it has no `identifier`".to_owned() })
}

/// Generate the Android project in `native/gen/android`, unless it's there already.
///
/// # Errors
///
/// Returns an error when LaraNative isn't installed, or Tauri's generator fails.
pub fn prepare(project: &Project, toolchain: &Toolchain, reporter: &dyn Reporter) -> Result<(), Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    // The app's ID, version and name from its `.env`, before Tauri reads them...
    crate::config::sync(project, reporter)?;
    if !project.native_dir().join("gen/android").is_dir() {
        reporter.report(Event::Step { title: "Generating the Android project".to_owned() });
        process::run(
            "cargo",
            &["tauri", "android", "init", "--ci"],
            &project.native_dir(),
            &toolchain.android_env(),
            reporter,
        )?;
        signing::patch_gradle(project, reporter)?;
        crate::appearance::place_icons(project, Platform::Android)?;
    }
    crate::install::add_missing_build_files(project, reporter)?;
    patch_main_activity(project, reporter)?;
    // The permissions follow the app's plugins, and push its Firebase file, whichever way they
    // changed since...
    crate::plugins::sync_android(project, reporter)?;
    // ...and the icons and splash screen, as the app's image and `.env` have them.
    crate::appearance::sync(project, reporter)
}

/// What LaraNative adds to the app's activity. Android brings an app it stopped back in its old
/// task: the intent that opened it, such as a tapped notification's, comes as a new intent, before
/// the plugins that read it have loaded, and they read the activity's intent when they do.
const NEWEST_INTENT: &str = "
  // LaraNative: plugins that load after a new intent, such as a tapped notification's, read it...
  override fun onNewIntent(intent: android.content.Intent) {
    setIntent(intent)
    super.onNewIntent(intent)
  }
";

/// Have the app's `MainActivity` keep the newest intent as its own (see [`NEWEST_INTENT`]).
fn patch_main_activity(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let Some(path) = find_file(&project.native_dir().join("gen/android/app/src/main/java"), "MainActivity.kt") else {
        return Ok(());
    };
    let text = std::fs::read_to_string(&path).map_err(|source| Error::Read { path: path.clone(), source })?;
    let Some(patched) = with_newest_intent(&text) else { return Ok(()) };
    std::fs::write(&path, patched).map_err(|source| Error::Write { path: path.clone(), source })?;
    reporter.report(Event::Updated {
        path,
        change: "the activity keeps the newest intent, for plugins that load after it".to_owned(),
    });
    Ok(())
}

/// `text`, an activity, with [`NEWEST_INTENT`] added; `None` if it has it already or isn't a class.
fn with_newest_intent(text: &str) -> Option<String> {
    if text.contains("setIntent(intent)") {
        return None;
    }
    let end = text.trim_end().strip_suffix('}')?.len();
    Some(format!("{}{NEWEST_INTENT}}}\n", &text[..end]))
}

/// The first file called `name` under `dir`.
fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file(&path, name) {
                return Some(found);
            }
        } else if path.file_name().is_some_and(|file| file == name) {
            return Some(path);
        }
    }
    None
}

/// The Rust targets a release is built for unless asked otherwise: phones are arm64.
pub const RELEASE_TARGETS: [&str; 1] = ["aarch64"];

/// Build a release APK and app bundle (AAB) for the Rust `targets`, and return the files made.
/// They're signed when the app has an upload key ([`signing::is_configured`]).
///
/// # Errors
///
/// Returns an error when the build fails or leaves nothing behind.
pub fn build_release(
    project: &Project,
    toolchain: &Toolchain,
    targets: &[&str],
    native_only: bool,
    reporter: &dyn Reporter,
) -> Result<Vec<PathBuf>, Error> {
    prepare_build(project, toolchain, native_only, true, reporter)?;
    signing::patch_gradle(project, reporter)?;
    let code = updates::compiled_if_on(project, reporter)?;

    reporter.report(Event::Step { title: format!("Building the release for {}", targets.join(", ")) });
    let started = SystemTime::now();
    let mut args = vec!["tauri", "android", "build", "--apk", "--aab"];
    if native_only {
        args.extend(["--features", "native-only"]);
    }
    for target in targets {
        args.extend(["--target", target]);
    }
    // Phones download every byte: symbols make up over a third of an unstripped Laravel app's
    // library. Set for this build only, so the app's own release profile, which its server
    // builds use, stays as it is...
    let mut env = toolchain.android_env();
    env.push(("CARGO_PROFILE_RELEASE_STRIP", "symbols".into()));
    env.extend(updates::translations_env(project));
    tauri_kotlin(project, toolchain, targets, reporter)?;
    process::run("cargo", &args, &project.native_dir(), &env, reporter)?;

    let outputs = project.native_dir().join("gen/android/app/build/outputs");
    let mut made = Vec::new();
    collect_since(&outputs, started, &mut made);
    made.sort();
    if made.is_empty() {
        return Err(Error::Read { path: outputs, source: std::io::Error::from(std::io::ErrorKind::NotFound) });
    }
    updates::record(project, updates::Platform::Android, native_only, code, reporter)?;
    Ok(made)
}

/// The APKs and AABs under `dir` written since `since`.
fn collect_since(dir: &Path, since: SystemTime, made: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect_since(&path, since, made);
        } else if path.extension().is_some_and(|extension| extension == "apk" || extension == "aab")
            && entry.metadata().and_then(|metadata| metadata.modified()).is_ok_and(|modified| modified >= since)
        {
            made.push(path);
        }
    }
}

/// Build a debug APK for the Rust `targets`, such as `["aarch64"]`, and return its path.
///
/// # Errors
///
/// Returns an error when the build fails or leaves no APK.
pub fn build(
    project: &Project,
    toolchain: &Toolchain,
    targets: &[&str],
    native_only: bool,
    reporter: &dyn Reporter,
) -> Result<PathBuf, Error> {
    prepare_build(project, toolchain, native_only, false, reporter)?;

    reporter.report(Event::Step { title: format!("Building the Android app for {}", targets.join(", ")) });
    let mut args = vec!["tauri", "android", "build", "--debug", "--apk"];
    if native_only {
        args.extend(["--features", "native-only"]);
    }
    for target in targets {
        args.extend(["--target", target]);
    }
    tauri_kotlin(project, toolchain, targets, reporter)?;
    let mut env = toolchain.android_env();
    env.extend(updates::try_env());
    env.extend(updates::translations_env(project));
    process::run("cargo", &args, &project.native_dir(), &env, reporter)?;

    let apk = project.native_dir().join(DEBUG_APK);
    if apk.is_file() {
        Ok(apk)
    } else {
        Err(Error::Read { path: apk, source: std::io::Error::from(std::io::ErrorKind::NotFound) })
    }
}

/// Make sure Tauri writes its Kotlin (`TauriActivity`) into the app's Android project. Its build
/// script writes it as it compiles, and doesn't run again for another app sharing the target
/// folder, as a workspace's apps do: their first build would fail on a missing `TauriActivity`.
/// So, until the app has it, Tauri is compiled again for its targets.
fn tauri_kotlin(
    project: &Project,
    toolchain: &Toolchain,
    targets: &[&str],
    reporter: &dyn Reporter,
) -> Result<(), Error> {
    let java = project.native_dir().join("gen/android/app/src/main/java");
    if has_file(&java, "TauriActivity.kt") {
        return Ok(());
    }
    reporter.report(Event::Step { title: "Compiling Tauri for this app's Android project".to_owned() });
    for target in targets {
        let Some(triple) = rust_target(target) else { continue };
        process::run(
            "cargo",
            &["clean", "-p", "tauri", "--target", triple],
            &project.native_dir(),
            &toolchain.android_env(),
            reporter,
        )?;
    }
    Ok(())
}

/// Whether there's a file `name` in `dir` or below.
fn has_file(dir: &Path, name: &str) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            let path = entry.path();
            if path.is_dir() { has_file(&path, name) } else { entry.file_name() == name }
        })
    })
}

/// The Rust target for one of Tauri's Android targets: `aarch64` is `aarch64-linux-android`.
fn rust_target(target: &str) -> Option<&'static str> {
    match target {
        "aarch64" => Some("aarch64-linux-android"),
        "armv7" => Some("armv7-linux-androideabi"),
        "i686" => Some("i686-linux-android"),
        "x86_64" => Some("x86_64-linux-android"),
        _ => None,
    }
}

/// Get the app ready to build: its frontend built (always for a release; for a debug build, only
/// when something it's built from changed), and its Android project generated and up to date.
fn prepare_build(
    project: &Project,
    toolchain: &Toolchain,
    native_only: bool,
    release: bool,
    reporter: &dyn Reporter,
) -> Result<(), Error> {
    if native_only {
        let path = project.native_dir().join("Cargo.toml");
        let manifest = crate::project::read_manifest(&path)?;
        if manifest.get("features").and_then(|features| features.get("native-only")).is_none() {
            return Err(Error::Manifest {
                path,
                message: "this app must define a native-only feature to build without a WebView".to_owned(),
            });
        }
        reporter.report(Event::Step { title: "Building without web assets".to_owned() });
    } else if release {
        frontend::build(project, reporter)?;
    } else {
        frontend::build_if_changed(project, reporter)?;
    }
    prepare(project, toolchain, reporter)
}

/// Install `apk` on `device` and open it.
///
/// # Errors
///
/// Returns an error when `adb` can't be found, or installing or launching fails.
pub fn install_and_launch(
    project: &Project,
    toolchain: &Toolchain,
    device: &Device,
    apk: &std::path::Path,
    reporter: &dyn Reporter,
) -> Result<(), Error> {
    let adb = toolchain
        .adb
        .as_ref()
        .ok_or_else(|| Error::Toolchain("adb wasn't found: install Android SDK Platform-Tools".to_owned()))?;
    let adb = adb.to_string_lossy();
    let activity = format!("{}/.MainActivity", identifier(project)?);

    reporter
        .report(Event::Step { title: format!("Installing on {}", device.model.as_deref().unwrap_or(&device.serial)) });
    // `-d`: a debug build may carry a lower build number than the one installed, as one set in
    // `.env` while developing...
    process::run(
        &adb,
        &["-s", &device.serial, "install", "-r", "-d", &apk.to_string_lossy()],
        &project.dir,
        &[],
        reporter,
    )?;

    reporter.report(Event::Step { title: "Opening the app".to_owned() });
    process::run(
        &adb,
        &["-s", &device.serial, "shell", "am", "start", "-W", "-n", &activity],
        &project.dir,
        &[],
        reporter,
    )
}

/// Follow the app's log on `device` until `stop` is set: what it logs, what it prints, its
/// webview's console, and the crash when it crashes. It follows the app across restarts, and
/// waits for it when it isn't running.
///
/// # Errors
///
/// Returns an error when `adb` can't be found or run.
pub fn logs(
    project: &Project,
    toolchain: &Toolchain,
    device: &Device,
    stop: &std::sync::atomic::AtomicBool,
    reporter: &dyn Reporter,
) -> Result<(), Error> {
    use std::io::{BufRead, BufReader};
    use std::sync::atomic::Ordering;

    let adb = toolchain
        .adb
        .as_ref()
        .ok_or_else(|| Error::Toolchain("adb wasn't found: install Android SDK Platform-Tools".to_owned()))?;
    let identifier = identifier(project)?;
    let pid_of = || {
        Command::new(adb)
            .args(["-s", &device.serial, "shell", "pidof", &identifier])
            .output()
            .ok()
            .and_then(|output| String::from_utf8_lossy(&output.stdout).split_whitespace().next().map(str::to_owned))
    };

    let mut waiting_said = false;
    while !stop.load(Ordering::Relaxed) {
        let Some(pid) = pid_of() else {
            if !waiting_said {
                reporter.report(Event::Info {
                    message: format!(
                        "Waiting for {identifier} to start on {}…",
                        device.model.as_deref().unwrap_or(&device.serial)
                    ),
                });
                waiting_said = true;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
            continue;
        };
        waiting_said = false;
        reporter.report(Event::Step { title: format!("{identifier} is running (process {pid})") });

        let mut logcat = Command::new(adb)
            .args(["-s", &device.serial, "logcat", "-v", "time", "--pid", &pid])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|source| Error::Spawn { program: "adb".to_owned(), source })?;
        let (lines, received) = std::sync::mpsc::channel::<String>();
        if let Some(stdout) = logcat.stdout.take() {
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if lines.send(line).is_err() {
                        break;
                    }
                }
            });
        }

        // Until the app stops or restarts, as a new process...
        let mut checked = std::time::Instant::now();
        while !stop.load(Ordering::Relaxed) {
            match received.recv_timeout(std::time::Duration::from_millis(250)) {
                Ok(line) => {
                    if !is_noise(&line) {
                        reporter.report(Event::Output { line });
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            if checked.elapsed() > std::time::Duration::from_secs(2) {
                checked = std::time::Instant::now();
                if pid_of().as_deref() != Some(pid.as_str()) {
                    reporter.report(Event::Warning { message: format!("{identifier} stopped") });
                    break;
                }
            }
        }
        let _ = logcat.kill();
        let _ = logcat.wait();
    }
    Ok(())
}

/// Lines a GPU or the system prints about the app that say nothing about it.
fn is_noise(line: &str) -> bool {
    ["s_glBindAttribLocation", "Choreographer", "HWUI", "EGL_emulation", "OpenGLRenderer", "gralloc", "Davey!"]
        .iter()
        .any(|noise| line.contains(noise))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_activity_keeps_the_newest_intent_once() {
        let activity = "class MainActivity : TauriActivity() {\n  override fun onCreate(savedInstanceState: Bundle?) {\n    super.onCreate(savedInstanceState)\n  }\n}\n";
        let patched = with_newest_intent(activity).unwrap();
        assert!(patched.contains("    setIntent(intent)\n    super.onNewIntent(intent)\n  }\n}\n"), "{patched}");
        assert!(patched.starts_with("class MainActivity : TauriActivity() {\n  override fun onCreate"));
        assert_eq!(with_newest_intent(&patched), None);
    }
}
