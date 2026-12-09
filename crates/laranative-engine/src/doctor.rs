//! What this machine has for building LaraNative apps, what's missing, and how to fix it.

use std::path::Path;

use serde::Serialize;

use crate::toolchain::{Device, Toolchain, Version};

/// Laravel Rust needs Rust 1.99.
pub const MIN_RUST: Version = Version::new(1, 99, 0);
pub const MIN_TAURI_CLI: Version = Version::new(2, 0, 0);
/// The Laravel Rust skeleton's frontend needs Node 22.18 or later.
pub const MIN_NODE: Version = Version::new(22, 18, 0);
/// Gradle, which builds the Android app, needs Java 17.
pub const MIN_JAVA: u32 = 17;
/// Phones are arm64; the Android emulator on a PC is x86_64.
pub const ANDROID_TARGETS: [&str; 2] = ["aarch64-linux-android", "x86_64-linux-android"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    /// Works, but something deserves attention.
    Warning,
    /// Blocks building.
    Missing,
}

/// One thing the doctor looked at.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub status: Status,
    /// What was found, such as "1.99.0" or "not found".
    pub found: String,
    /// What to do about it, when it isn't [`Status::Ok`].
    pub fix: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub toolchain: Toolchain,
    pub devices: Vec<Device>,
    pub checks: Vec<Check>,
}

impl Report {
    /// Check the architectures this build actually targets.
    pub fn require_targets(&mut self, targets: &[&str]) {
        if let Some(check) = self.checks.iter_mut().find(|check| check.name == "Android Rust targets") {
            *check = rust_targets(&self.toolchain, targets);
        }
    }

    /// Whether everything that blocks an Android build is in place.
    pub fn is_ready(&self) -> bool {
        self.checks.iter().all(|check| check.status != Status::Missing)
    }
}

/// Examine this machine, from `dir`, which decides the Rust version through its
/// `rust-toolchain.toml`.
pub fn run(dir: &Path) -> Report {
    run_for_build(dir, true)
}

/// Examine the tools needed for an Android build, including Node when building web assets.
pub fn run_for_build(dir: &Path, build_frontend: bool) -> Report {
    let toolchain = Toolchain::discover(dir);
    let devices = toolchain.devices();
    let mut checks = vec![rust(&toolchain), rust_targets(&toolchain, &ANDROID_TARGETS), tauri_cli(&toolchain)];
    if build_frontend {
        checks.push(node(&toolchain));
    }
    checks.extend([java(&toolchain), android_sdk(&toolchain), ndk(&toolchain), self::devices(&toolchain, &devices)]);

    Report { toolchain, devices, checks }
}

fn ok(name: &'static str, found: impl Into<String>) -> Check {
    Check { name, status: Status::Ok, found: found.into(), fix: None }
}

fn problem(name: &'static str, status: Status, found: impl Into<String>, fix: impl Into<String>) -> Check {
    Check { name, status, found: found.into(), fix: Some(fix.into()) }
}

fn rust(toolchain: &Toolchain) -> Check {
    match toolchain.rust {
        Some(version) if version >= MIN_RUST => ok("Rust", version.to_string()),
        Some(version) => problem(
            "Rust",
            Status::Missing,
            version.to_string(),
            format!(
                "Laravel Rust needs Rust {MIN_RUST} or later: run `rustup update stable`, or pin it for this app with a rust-toolchain.toml"
            ),
        ),
        None => problem("Rust", Status::Missing, "not found", "Install Rust from https://rustup.rs"),
    }
}

fn rust_targets(toolchain: &Toolchain, required: &[&str]) -> Check {
    let missing: Vec<&str> = required
        .iter()
        .copied()
        .filter(|target| !toolchain.rust_targets.iter().any(|installed| installed == target))
        .collect();

    if missing.is_empty() {
        return ok("Android Rust targets", required.join(", "));
    }
    problem(
        "Android Rust targets",
        Status::Missing,
        format!("missing {}", missing.join(", ")),
        format!("rustup target add {}", missing.join(" ")),
    )
}

fn tauri_cli(toolchain: &Toolchain) -> Check {
    match toolchain.tauri_cli {
        Some(version) if version >= MIN_TAURI_CLI => ok("Tauri CLI", version.to_string()),
        Some(version) => problem(
            "Tauri CLI",
            Status::Missing,
            version.to_string(),
            "cargo install tauri-cli --version \"^2\" --locked",
        ),
        None => problem("Tauri CLI", Status::Missing, "not found", "cargo install tauri-cli --version \"^2\" --locked"),
    }
}

fn node(toolchain: &Toolchain) -> Check {
    match toolchain.node {
        Some(version) if version >= MIN_NODE => ok("Node.js", version.to_string()),
        Some(version) => problem(
            "Node.js",
            Status::Missing,
            version.to_string(),
            format!("The app's frontend needs Node {MIN_NODE} or later: install the LTS from https://nodejs.org"),
        ),
        None => problem("Node.js", Status::Missing, "not found", "Install the LTS from https://nodejs.org"),
    }
}

fn java(toolchain: &Toolchain) -> Check {
    let found = match (&toolchain.java_home, toolchain.java) {
        (Some(home), Some(version)) => format!("{version} at {}", home.display()),
        (Some(home), None) => format!("{}, version unknown", home.display()),
        _ => "not found".to_owned(),
    };

    match toolchain.java {
        Some(version) if version.major >= MIN_JAVA => ok("Java (JDK)", found),
        _ => problem(
            "Java (JDK)",
            Status::Missing,
            found,
            format!("Install JDK {MIN_JAVA} or later, or Android Studio, which bundles one. LaraNative finds either"),
        ),
    }
}

fn android_sdk(toolchain: &Toolchain) -> Check {
    let Some(sdk) = &toolchain.android_sdk else {
        return problem(
            "Android SDK",
            Status::Missing,
            "not found",
            "Install Android Studio (https://developer.android.com/studio) and open it once, or set ANDROID_HOME",
        );
    };

    match toolchain.android_platforms.last() {
        Some(level) => ok("Android SDK", format!("{} (platforms up to API {level})", sdk.display())),
        None => problem(
            "Android SDK",
            Status::Missing,
            format!("{}, with no platforms", sdk.display()),
            "Install a platform: Android Studio → Settings → Android SDK → SDK Platforms",
        ),
    }
}

fn ndk(toolchain: &Toolchain) -> Check {
    match &toolchain.ndk {
        Some(ndk) => ok("Android NDK", ndk.display().to_string()),
        None => problem(
            "Android NDK",
            Status::Missing,
            "not found",
            "Android Studio → Settings → Android SDK → SDK Tools → NDK (Side by side), or `sdkmanager --install \"ndk;30.0.16248370\"`",
        ),
    }
}

fn devices(toolchain: &Toolchain, devices: &[Device]) -> Check {
    if toolchain.adb.is_none() {
        return problem(
            "Devices",
            Status::Warning,
            "adb not found",
            "Install Android SDK Platform-Tools to run apps on a phone or emulator",
        );
    }

    let ready: Vec<String> = devices
        .iter()
        .filter(|device| device.is_ready())
        .map(|device| {
            let name = device.model.clone().unwrap_or_else(|| device.serial.clone());
            if device.emulator { format!("{name} (emulator)") } else { format!("{name} (USB)") }
        })
        .collect();
    let waiting = devices.iter().filter(|device| device.state == "unauthorized").count();

    match (ready.is_empty(), waiting) {
        (false, _) => ok("Devices", ready.join(", ")),
        (true, 0) => problem(
            "Devices",
            Status::Warning,
            "none connected",
            "Connect a phone with USB debugging on, or start an emulator. Or use LaraNative Dev over Wi-Fi",
        ),
        (true, _) => problem(
            "Devices",
            Status::Warning,
            "a phone is waiting",
            "Unlock the phone and accept \"Allow USB debugging\"",
        ),
    }
}
