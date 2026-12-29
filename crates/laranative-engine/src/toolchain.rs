//! Finds the tools LaraNative builds with, wherever they're usually installed.
//!
//! Tauri's Android build needs `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME`. Most machines don't set
//! them, but the tools are in well-known places, so [`Toolchain::android_env`] supplies them.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

/// A tool's version, such as Rust 1.99.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self { major, minor, patch }
    }

    /// The first version number in `text`, as in `rustc 1.99.0 (…)`, `v22.18.0` or
    /// `openjdk version "21.0.7"`.
    pub fn find_in(text: &str) -> Option<Self> {
        text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .filter(|word| word.contains('.') || word.parse::<u32>().is_ok())
            .find_map(|word| {
                let mut parts = word.split('.').filter(|part| !part.is_empty());
                let major = parts.next()?.parse().ok()?;
                let minor = parts.next().map_or(Some(0), |part| part.parse().ok())?;
                let patch = parts.next().map_or(Some(0), |part| part.parse().ok())?;
                Some(Self::new(major, minor, patch))
            })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// What this machine has, as seen from a project directory.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Toolchain {
    /// The Rust that `rustc` runs in the directory, honouring its `rust-toolchain.toml`.
    pub rust: Option<Version>,
    pub rust_targets: Vec<String>,
    pub tauri_cli: Option<Version>,
    pub node: Option<Version>,
    pub java_home: Option<PathBuf>,
    pub java: Option<Version>,
    pub android_sdk: Option<PathBuf>,
    /// The Android API levels whose platforms are installed, such as 36.
    pub android_platforms: Vec<u32>,
    pub ndk: Option<PathBuf>,
    pub adb: Option<PathBuf>,
}

/// A phone or emulator `adb` can see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    pub serial: String,
    pub model: Option<String>,
    pub emulator: bool,
    /// `device` when it's ready; `unauthorized` until the phone accepts USB debugging.
    pub state: String,
}

impl Device {
    pub fn is_ready(&self) -> bool {
        self.state == "device"
    }
}

impl Toolchain {
    /// Look for everything, from `dir`.
    pub fn discover(dir: &Path) -> Self {
        let android_sdk = android_sdk();
        let (java_home, java) = java();

        Self {
            rust: version_of(dir, "rustc", &["--version"]),
            rust_targets: run(dir, "rustup", &["target", "list", "--installed"])
                .map(|output| output.lines().map(str::trim).filter(|line| !line.is_empty()).map(String::from).collect())
                .unwrap_or_default(),
            tauri_cli: version_of(dir, "cargo", &["tauri", "--version"]),
            node: version_of(dir, "node", &["--version"]),
            java_home,
            java,
            android_platforms: android_sdk.as_deref().map(platforms).unwrap_or_default(),
            ndk: ndk(android_sdk.as_deref()),
            adb: android_sdk
                .as_ref()
                .map(|sdk| sdk.join("platform-tools").join(executable("adb")))
                .filter(|adb| adb.is_file()),
            android_sdk,
        }
    }

    /// The variables Tauri's Android build needs, for the tools found.
    pub fn android_env(&self) -> Vec<(&'static str, OsString)> {
        [
            ("ANDROID_HOME", self.android_sdk.as_ref()),
            ("NDK_HOME", self.ndk.as_ref()),
            ("JAVA_HOME", self.java_home.as_ref()),
        ]
        .into_iter()
        .filter_map(|(name, path)| Some((name, path?.clone().into_os_string())))
        .collect()
    }

    /// The phones and emulators `adb` can see, ready or not.
    pub fn devices(&self) -> Vec<Device> {
        let Some(adb) = &self.adb else { return Vec::new() };
        let Ok(output) = Command::new(adb).args(["devices", "-l"]).output() else { return Vec::new() };
        parse_devices(&String::from_utf8_lossy(&output.stdout))
    }
}

/// The devices in what `adb devices -l` printed.
pub fn parse_devices(text: &str) -> Vec<Device> {
    text.lines()
        .skip_while(|line| !line.starts_with("List of devices"))
        .skip(1)
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let serial = words.next()?.to_owned();
            let state = words.next()?.to_owned();
            let model = line
                .split_whitespace()
                .find_map(|word| word.strip_prefix("model:"))
                .map(|model| model.replace('_', " "));
            Some(Device { emulator: serial.starts_with("emulator-"), serial, model, state })
        })
        .collect()
}

/// `adb` and the Android emulator, found without looking for everything else.
pub fn android_tools() -> (Option<PathBuf>, Option<PathBuf>) {
    let sdk = android_sdk();
    let tool = |path: &str, name: &str| {
        sdk.as_ref().map(|sdk| sdk.join(path).join(executable(name))).filter(|tool| tool.is_file())
    };
    (tool("platform-tools", "adb"), tool("emulator", "emulator"))
}

/// Xcode's `simctl`, which drives the iOS simulators, on a Mac with Xcode: off a Mac, `None`.
pub fn simctl() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    // `xcode-select -p` first: without the command line tools, `xcrun` offers to install them...
    let selected = Command::new("xcode-select")
        .arg("-p")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !selected {
        return None;
    }
    let found =
        Command::new("xcrun").args(["--find", "simctl"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let simctl = PathBuf::from(String::from_utf8_lossy(&found.stdout).trim());
    (found.status.success() && simctl.is_file()).then_some(simctl)
}

/// Run `program` in `dir` and return what it printed, if it ran and succeeded. Some tools, such
/// as `java -version`, print to stderr, so both are returned.
fn run(dir: &Path, program: &str, args: &[&str]) -> Option<String> {
    // What the app in `dir` has: not the Rust rustup chose for `laranative` itself, which it passes
    // on as `RUSTUP_TOOLCHAIN` when it runs with `cargo run` from a checkout...
    let output = Command::new(program).args(args).current_dir(dir).env_remove("RUSTUP_TOOLCHAIN").output().ok()?;
    if !output.status.success() {
        return None;
    }

    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Some(text)
}

fn version_of(dir: &Path, program: &str, args: &[&str]) -> Option<Version> {
    run(dir, program, args).as_deref().and_then(Version::find_in)
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_dir())
}

fn executable(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() }
}

/// The Android SDK: from `ANDROID_HOME` or `ANDROID_SDK_ROOT`, or where Android Studio puts it.
fn android_sdk() -> Option<PathBuf> {
    let is_sdk =
        |path: &PathBuf| ["platform-tools", "platforms", "build-tools"].iter().any(|dir| path.join(dir).is_dir());

    let usual = home().into_iter().flat_map(|home| {
        [home.join("Android/Sdk"), home.join("Library/Android/sdk"), home.join("AppData/Local/Android/Sdk")]
    });

    env_dir("ANDROID_HOME").into_iter().chain(env_dir("ANDROID_SDK_ROOT")).chain(usual).find(is_sdk)
}

/// The NDK: from `NDK_HOME` or `ANDROID_NDK_HOME`, or the newest in the SDK's `ndk/` folder.
fn ndk(sdk: Option<&Path>) -> Option<PathBuf> {
    let is_ndk = |path: &PathBuf| path.join("source.properties").is_file();

    if let Some(ndk) = env_dir("NDK_HOME").into_iter().chain(env_dir("ANDROID_NDK_HOME")).find(is_ndk) {
        return Some(ndk);
    }

    let installed = std::fs::read_dir(sdk?.join("ndk")).ok()?;
    installed
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(is_ndk)
        .max_by_key(|path| path.file_name().and_then(|name| name.to_str()).and_then(Version::find_in))
}

/// The API levels of the SDK's platforms, lowest first. Since Android 16 a platform's folder may
/// have a minor version too, as `android-37.0` does.
fn platforms(sdk: &Path) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir(sdk.join("platforms")) else { return Vec::new() };
    let mut levels: Vec<u32> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let version = name.to_str()?.strip_prefix("android-")?;
            let (level, minor) = version.split_once('.').unwrap_or((version, "0"));
            minor.parse::<u32>().ok()?;
            level.parse().ok()
        })
        .collect();
    levels.sort_unstable();
    levels.dedup();
    levels
}

/// A JDK: `JAVA_HOME`, else Android Studio's bundled one, else the newest installed. Gradle needs
/// 17 or later.
fn java() -> (Option<PathBuf>, Option<Version>) {
    let mut candidates: Vec<PathBuf> = env_dir("JAVA_HOME").into_iter().collect();

    if let Some(home) = home() {
        candidates.extend([
            home.join("android-studio/jbr"),
            home.join(".local/share/JetBrains/Toolbox/apps/android-studio/jbr"),
        ]);
    }
    candidates.extend(
        [
            "/opt/android-studio/jbr",
            "/usr/local/android-studio/jbr",
            "/snap/android-studio/current/jbr",
            "/Applications/Android Studio.app/Contents/jbr/Contents/Home",
            "C:\\Program Files\\Android\\Android Studio\\jbr",
        ]
        .map(PathBuf::from),
    );
    for root in ["/usr/lib/jvm", "/Library/Java/JavaVirtualMachines"] {
        if let Ok(entries) = std::fs::read_dir(root) {
            candidates.extend(entries.filter_map(Result::ok).map(|entry| {
                let path = entry.path();
                if path.join("Contents/Home").is_dir() { path.join("Contents/Home") } else { path }
            }));
        }
    }

    let found = candidates.into_iter().filter(|home| home.join("bin").join(executable("java")).is_file()).map(|home| {
        let java = home.join("bin").join(executable("java"));
        let version = run(&home, &java.to_string_lossy(), &["-version"]).as_deref().and_then(java_version);
        (home, version)
    });

    // The first that's new enough, in the order above; else the newest of the rest...
    let mut best: Option<(PathBuf, Option<Version>)> = None;
    for (home, version) in found {
        if version.is_some_and(|version| version.major >= 17) {
            return (Some(home), version);
        }
        if best.as_ref().is_none_or(|(_, best)| version > *best) {
            best = Some((home, version));
        }
    }

    best.map_or((None, None), |(home, version)| (Some(home), version))
}

fn java_version(output: &str) -> Option<Version> {
    output.lines().find_map(|line| {
        let line = line.trim_start();
        let banner = line.strip_prefix("openjdk ").or_else(|| line.strip_prefix("java "))?;
        Version::find_in(banner)
    })
}

/// The Go command, for Laravel Go apps: `GO`, or `go` on the `PATH`, or the newest in `~/sdk`.
pub fn go() -> Option<PathBuf> {
    if let Some(go) = std::env::var_os("GO").map(PathBuf::from).filter(|go| go.is_file()) {
        return Some(go);
    }
    if Command::new("go").arg("version").output().is_ok_and(|output| output.status.success()) {
        return Some(PathBuf::from("go"));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)?;
    std::fs::read_dir(home.join("sdk"))
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("bin").join(if cfg!(windows) { "go.exe" } else { "go" }))
        .filter(|go| go.is_file())
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_version_ignores_options_echoed_before_the_banner() {
        let output = "Picked up JAVA_TOOL_OPTIONS: -XX:ActiveProcessorCount=4\nopenjdk version \"21.0.8\" 2025-07-15";
        assert_eq!(java_version(output), Some(Version::new(21, 0, 8)));
        assert_eq!(java_version("java version \"17\""), Some(Version::new(17, 0, 0)));
    }

    #[test]
    fn versions_are_found_in_what_tools_print() {
        assert_eq!(Version::find_in("rustc 1.99.0 (ac68faa20 2026-05-25)"), Some(Version::new(1, 99, 0)));
        assert_eq!(Version::find_in("v26.14.0"), Some(Version::new(26, 14, 0)));
        assert_eq!(Version::find_in("tauri-cli 2.11.4"), Some(Version::new(2, 11, 4)));
        assert_eq!(Version::find_in("openjdk version \"21.0.7\" 2025-04-15"), Some(Version::new(21, 0, 7)));
        assert_eq!(Version::find_in("java version \"17\""), Some(Version::new(17, 0, 0)));
        assert_eq!(Version::find_in("nothing here"), None);
    }

    #[test]
    fn a_platform_with_a_minor_version_counts_as_its_api_level() {
        let sdk = tempfile::tempdir().unwrap();
        for name in ["android-37.0", "android-36", "android-36.1", "android-35-ext14", "android-Baklava"] {
            std::fs::create_dir_all(sdk.path().join("platforms").join(name)).unwrap();
        }
        assert_eq!(platforms(sdk.path()), [36, 37]);
    }
}
