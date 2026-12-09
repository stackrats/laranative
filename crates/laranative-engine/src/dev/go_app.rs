//! A Laravel Go app's dev loop without Cargo: when only its Go changes, `laranative dev` builds the
//! Go library itself while the app keeps serving, then runs the phone app's `dev` binary again
//! with the new library (`LARANATIVE_APP_LIBRARY`, which `built_library!()` reads). Cargo would
//! rerun the build script and relink the Rust binary for nothing.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::project::Project;
use crate::toolchain;

/// The Go library `laranative dev` builds, and the `dev` binary Cargo built, to run it with.
pub(super) struct GoDev {
    /// Where the library goes: in Cargo's target directory, beside the binary.
    library: PathBuf,
    /// The `dev` binary, once a Cargo build of it has come up: the one to run the library with.
    binary: Option<PathBuf>,
    target_dir: PathBuf,
}

impl GoDev {
    /// For `project`, when it's a Laravel Go app whose Cargo target directory can be found.
    pub(super) fn new(project: &Project) -> Option<Self> {
        if project.language != crate::project::Language::Go {
            return None;
        }
        let target_dir = target_dir(project)?;
        let name = if cfg!(windows) {
            "goapp.dll"
        } else if cfg!(target_os = "macos") {
            "libgoapp.dylib"
        } else {
            "libgoapp.so"
        };
        Some(Self { library: target_dir.join("laranative-dev").join(name), binary: None, target_dir })
    }

    /// The Cargo build of the `dev` binary has come up, so it's current.
    pub(super) fn binary_built(&mut self) {
        let binary = self.target_dir.join("debug").join(format!("dev{}", std::env::consts::EXE_SUFFIX));
        self.binary = binary.is_file().then_some(binary);
    }

    /// The Rust changed: until Cargo has built it again, the binary is out of date.
    pub(super) fn binary_changed(&mut self) {
        self.binary = None;
    }

    /// The `dev` binary to run the library with, when it's current.
    pub(super) fn binary(&self) -> Option<&Path> {
        self.binary.as_deref()
    }

    /// Build the Go app's library beside the current one, which may still be running: Go's output
    /// when it doesn't build.
    pub(super) fn build(&self, project: &Project) -> Result<(), String> {
        let go = toolchain::go().ok_or("Go isn't installed: https://go.dev/dl, or set GO")?;
        let building = self.building();
        if let Some(dir) = building.parent() {
            std::fs::create_dir_all(dir).map_err(|error| format!("couldn't make {}: {error}", dir.display()))?;
        }
        let output = Command::new(&go)
            .current_dir(&project.dir)
            .env("CGO_ENABLED", "1")
            // Without debug information, which halves the link (panics still say where)...
            .args(["build", "-buildmode=c-shared", "-ldflags=-s -w", "-o"])
            .arg(&building)
            .arg("./phone")
            .output()
            .map_err(|error| format!("couldn't run Go ({}): {error}", go.display()))?;
        if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).trim().to_owned()) }
    }

    /// Put the library just built where the app loads it from, once the app using the last one
    /// has stopped (Windows can't replace a library in use), and say where it is.
    pub(super) fn install(&self) -> Result<OsString, String> {
        std::fs::rename(self.building(), &self.library)
            .map_err(|error| format!("couldn't replace {}: {error}", self.library.display()))?;
        Ok(self.library.clone().into_os_string())
    }

    fn building(&self) -> PathBuf {
        let mut name = self.library.file_name().unwrap_or_default().to_owned();
        name.push(".building");
        self.library.with_file_name(name)
    }
}

/// The phone app's Cargo target directory, from `cargo metadata`.
fn target_dir(project: &Project) -> Option<PathBuf> {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps", "--manifest-path"])
        .arg(project.native_dir().join("Cargo.toml"))
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    metadata["target_directory"].as_str().map(PathBuf::from)
}
