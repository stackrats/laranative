//! The iOS simulators booted on this Mac, which the console lists beside the devices `adb` sees,
//! and whose screens it shows (see `mirror`). Xcode's `simctl` drives them: off a Mac, or without
//! Xcode, there are none.
//!
//! Only simulators: an iPhone plugged in has no supported way to show its screen elsewhere without
//! tools Xcode doesn't include.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

/// How long `simctl` may take to list the simulators: a Mac that's busy can be slow to answer.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct Simulators {
    /// Xcode's `simctl`, as `xcrun --find simctl` found it.
    simctl: PathBuf,
    booted: Mutex<Vec<SimulatorView>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SimulatorView {
    pub(crate) udid: String,
    /// Such as `iPhone 17`.
    pub(crate) name: String,
    /// Such as `iOS 26.5`.
    pub(crate) runtime: String,
}

impl Simulators {
    pub(crate) fn new(simctl: PathBuf) -> Self {
        Self { simctl, booted: Mutex::new(Vec::new()) }
    }

    pub(crate) fn simctl(&self) -> &Path {
        &self.simctl
    }

    /// Look again at which simulators are booted. When `simctl` doesn't answer, the last list
    /// stands.
    pub(crate) async fn poll(&self) {
        if let Some(booted) = booted(&self.simctl).await {
            *self.booted.lock().unwrap_or_else(PoisonError::into_inner) = booted;
        }
    }

    /// The booted simulators, as the console lists them.
    pub(crate) fn list(&self) -> Vec<SimulatorView> {
        self.booted.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Whether the simulator `udid` was booted when last looked at.
    pub(crate) fn is_booted(&self, udid: &str) -> bool {
        self.booted.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|simulator| simulator.udid == udid)
    }
}

/// The iOS simulators booted now, as `simctl list devices booted -j` says: `None` when it couldn't
/// say.
pub(crate) async fn booted(simctl: &Path) -> Option<Vec<SimulatorView>> {
    let listing = tokio::process::Command::new(simctl)
        .args(["list", "devices", "booted", "-j"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(LIST_TIMEOUT, listing).await.ok()?.ok()?;
    output.status.success().then(|| parse_booted(&String::from_utf8_lossy(&output.stdout)))
}

/// The booted iOS simulators in what `simctl list devices -j` printed, by name: not watchOS's,
/// tvOS's or visionOS's, nor ones whose runtime has gone.
fn parse_booted(listed: &str) -> Vec<SimulatorView> {
    let Ok(listed) = serde_json::from_str::<Value>(listed) else { return Vec::new() };
    let Some(runtimes) = listed["devices"].as_object() else { return Vec::new() };
    let mut booted: Vec<SimulatorView> = runtimes
        .iter()
        .filter_map(|(runtime, devices)| Some((runtime_name(runtime)?, devices.as_array()?)))
        .flat_map(|(runtime, devices)| {
            devices.iter().filter_map(move |device| {
                if device["state"] != "Booted" || device["isAvailable"] == false {
                    return None;
                }
                Some(SimulatorView {
                    udid: device["udid"].as_str()?.to_owned(),
                    name: device["name"].as_str()?.to_owned(),
                    runtime: runtime.clone(),
                })
            })
        })
        .collect();
    booted.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.udid.cmp(&b.udid)));
    booted
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-26-5` as `iOS 26.5`: iOS's runtimes only.
fn runtime_name(runtime: &str) -> Option<String> {
    let version = runtime.rsplit('.').next()?.strip_prefix("iOS-")?;
    Some(format!("iOS {}", version.replace('-', ".")))
}

/// A stand-in for `simctl`, for tests, in `dir`: it lists the simulators in `booted.json`, and
/// takes screenshots by copying `frame.jpg`. A file named `shut-down` shuts them down: the list
/// is empty and screenshots fail, as `simctl`'s do; one named `hang` makes screenshots hang, as
/// they do while a simulator shuts down. Each call is added to `calls`.
#[cfg(all(test, unix))]
pub(crate) fn fake_simctl(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let script = format!(
        r#"#!/bin/sh
dir='{}'
echo "$*" >> "$dir/calls"
if [ "$1" = list ]; then
    if [ -f "$dir/shut-down" ]; then echo '{{"devices": {{}}}}'; else cat "$dir/booted.json"; fi
    exit 0
fi
if [ "$1 $3" = "io screenshot" ]; then
    if [ -f "$dir/shut-down" ]; then echo 'Timeout waiting for screen surfaces' >&2; exit 60; fi
    if [ -f "$dir/hang" ]; then exec sleep 30; fi
    for file; do :; done
    exec cp "$dir/frame.jpg" "$file"
fi
exit 1
"#,
        dir.display()
    );
    let simctl = dir.join("simctl");
    std::fs::write(&simctl, script).unwrap();
    std::fs::set_permissions(&simctl, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("booted.json"), BOOTED).unwrap();
    simctl
}

/// The start of a JPEG `width` by `height`, for tests: as far as its frame header, then `fill`.
#[cfg(test)]
pub(crate) fn fake_jpeg(width: u16, height: u16, fill: u8) -> Vec<u8> {
    let mut jpeg = vec![0xFF, 0xD8];
    // A JFIF header, as JPEGs start with...
    jpeg.extend([0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0]);
    // ...a quantisation table's marker, cut short, which is skipped by its length...
    jpeg.extend([0xFF, 0xDB, 0x00, 0x04, 0x00, 0x00]);
    jpeg.extend([0xFF, 0xC0, 0x00, 0x11, 0x08]);
    jpeg.extend(height.to_be_bytes());
    jpeg.extend(width.to_be_bytes());
    jpeg.extend([0x03, 0x01, 0x22, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01]);
    jpeg.extend([fill; 64]);
    jpeg.extend([0xFF, 0xD9]);
    jpeg
}

/// What `xcrun simctl list devices booted -j` prints with an iPhone 17 booted (Xcode 26), and
/// a watch, which isn't an iOS simulator.
#[cfg(test)]
pub(crate) const BOOTED: &str = r#"{
  "devices" : {
    "com.apple.CoreSimulator.SimRuntime.iOS-26-5" : [
      {
        "lastBootedAt" : "2026-12-08T19:16:40Z",
        "dataPath" : "\/Users\/aurora\/Library\/Developer\/CoreSimulator\/Devices\/CEEA2F56-2D56-4C00-9804-CC452CC9844F\/data",
        "udid" : "CEEA2F56-2D56-4C00-9804-CC452CC9844F",
        "isAvailable" : true,
        "deviceTypeIdentifier" : "com.apple.CoreSimulator.SimDeviceType.iPhone-17",
        "state" : "Booted",
        "name" : "iPhone 17"
      }
    ],
    "com.apple.CoreSimulator.SimRuntime.watchOS-26-0" : [
      {
        "udid" : "9F1C3B57-0000-4000-8000-000000000001",
        "isAvailable" : true,
        "state" : "Booted",
        "name" : "Apple Watch Series 11 (46mm)"
      }
    ]
  }
}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn booted_ios_simulators_are_found_in_simctls_list() {
        assert_eq!(
            parse_booted(BOOTED),
            vec![SimulatorView {
                udid: "CEEA2F56-2D56-4C00-9804-CC452CC9844F".to_owned(),
                name: "iPhone 17".to_owned(),
                runtime: "iOS 26.5".to_owned(),
            }]
        );

        // `simctl list devices -j` without `booted` lists them all: only the booted ones count, and
        // not those whose runtime has gone...
        let all = r#"{"devices": {
            "com.apple.CoreSimulator.SimRuntime.iOS-26-0": [
                {"udid": "B", "name": "iPhone Air", "state": "Booted", "isAvailable": true},
                {"udid": "A", "name": "iPad Pro 11-inch (M5)", "state": "Booted"},
                {"udid": "C", "name": "iPhone 17 Pro", "state": "Shutdown", "isAvailable": true},
                {"udid": "D", "name": "iPhone 16", "state": "Booted", "isAvailable": false}
            ],
            "com.apple.CoreSimulator.SimRuntime.tvOS-26-0": [
                {"udid": "E", "name": "Apple TV", "state": "Booted"}
            ]
        }}"#;
        let booted = parse_booted(all);
        assert_eq!(booted.iter().map(|simulator| simulator.udid.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert_eq!(booted[0].runtime, "iOS 26.0");

        assert!(parse_booted("").is_empty());
        assert!(parse_booted(r#"{"devices": {}}"#).is_empty());
        assert_eq!(runtime_name("com.apple.CoreSimulator.SimRuntime.iOS-18-2").as_deref(), Some("iOS 18.2"));
        assert_eq!(runtime_name("com.apple.CoreSimulator.SimRuntime.xrOS-26-0"), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_list_is_simctls_latest_answer() {
        let dir = tempfile::tempdir().unwrap();
        let simulators = Simulators::new(fake_simctl(dir.path()));
        assert!(simulators.list().is_empty());

        simulators.poll().await;
        assert_eq!(simulators.list().len(), 1);
        assert!(simulators.is_booted("CEEA2F56-2D56-4C00-9804-CC452CC9844F"));
        assert!(!simulators.is_booted("emulator-5554"));

        std::fs::write(dir.path().join("shut-down"), "").unwrap();
        simulators.poll().await;
        assert!(simulators.list().is_empty());

        // A `simctl` that doesn't answer leaves the list as it was...
        std::fs::remove_file(dir.path().join("shut-down")).unwrap();
        simulators.poll().await;
        std::fs::remove_file(dir.path().join("simctl")).unwrap();
        simulators.poll().await;
        assert_eq!(simulators.list().len(), 1);
    }
}
