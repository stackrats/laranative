//! Updates over the air: new web files, views and language files for an app that's already
//! installed, with no new build from the stores. This is what the tooling that publishes them and
//! the phone that installs them share: where they are, how they're signed, and what one may hold.
//!
//! An update is static files, on any web server, under the app's `url`:
//!
//! ```text
//! <url>/1002003.json              the newest update for build 1002003: its manifest, signed
//! <url>/files/<sha256>.js         each file it names, by what's in it, shared between updates
//! ```
//!
//! The manifest is signed with an Ed25519 key that stays with whoever publishes, and the app
//! carries its public half, so the web server (or whoever breaks into it) can't change what
//! phones run. It names its files by their SHA-256, so the signature covers them too, and the app
//! and the build it's for, so one can't be passed off as another's.
//!
//! An update is for one build number, as its pages count on what the routes compiled into that
//! build answer with.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

#[cfg(any(test, feature = "updates-signing"))]
mod signing;
#[cfg(any(test, feature = "updates-signing"))]
pub use signing::{SigningKey, hex, is_public_key, sha256};

/// The app's updates, beside its phone crate: `native/updates.json`, kept in Git.
pub const FILE: &str = "updates.json";

/// Set to `1`, has a debug build take updates too, to try them on an emulator or a simulator. A
/// debug build runs what's on this computer, so it takes none otherwise.
pub const TRY: &str = "LARANATIVE_TRY_UPDATES";
/// The same, as the tooling passes it on: of the variables it's given, Tauri gives the builds that
/// Xcode and Gradle start `CARGO_`'s and a few others.
pub const TRY_IN_BUILD: &str = "CARGO_LARANATIVE_TRY_UPDATES";

/// The folders of an app an update may replace, from its base path.
pub const PUBLIC: &str = "public";
pub const VIEWS: &str = "resources/views";
pub const LANG: &str = "lang";

/// Says to the app's build script that it has a `lang/` folder, for a first one to build the app
/// again: Cargo can't watch for a folder that isn't there without building each time.
pub const LANG_IN_BUILD: &str = "CARGO_LARANATIVE_LANG";

/// The most a manifest may be, in bytes: thousands of files.
pub const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;
/// The most one of an update's files may be, and all of them together.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024;

/// `native/updates.json`: where the app looks for updates, the key they're signed with, and the
/// release builds phones may have.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    /// The folder of a web server the updates are in, such as `https://example.com/updates`.
    pub url: String,
    /// The public half of the key that signs them, in base64.
    pub key: String,
    /// The release builds made with updates on, by build number.
    #[serde(default)]
    pub builds: BTreeMap<u32, Release>,
}

/// A release build, as an update for it needs to know it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// Its version, such as `1.2.3`.
    pub version: String,
    /// Built with no WebView, so it carries none of the frontend's build.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub native_only: bool,
    /// Its LaraNative takes language files, `lang/`, in an update: 0.3 and before refuse any update
    /// that has them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub translations: bool,
    /// A digest of the code compiled into each platform's build: an update's pages have to suit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub android: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ios: Option<String>,
}

/// What a phone app knows of its updates, which its build script builds in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phone {
    /// The app's ID, such as `com.example.notes`.
    pub app: String,
    /// Its build number, as the stores have it.
    pub build: u32,
    pub url: String,
    pub key: String,
}

impl Phone {
    /// Where the newest update for this build is.
    pub fn manifest_url(&self) -> String {
        format!("{}/{}", self.url.trim_end_matches('/'), manifest_name(self.build))
    }

    /// Where one of an update's files is.
    pub fn file_url(&self, file: &File) -> String {
        format!("{}/{}", self.url.trim_end_matches('/'), file.address())
    }
}

/// The name of the newest update for `build`, under the app's updates.
pub fn manifest_name(build: u32) -> String {
    format!("{build}.json")
}

/// An update: the files that replace the app's, or word to go back to its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The app it's for, by its ID, and the build.
    pub app: String,
    pub build: u32,
    /// When it was published, in milliseconds since 1970: a phone never goes back to an older one.
    pub created: u64,
    /// Go back to the files the app was built with: there are none here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub built_in: bool,
    /// Every file of the folders it replaces. A folder it has none of stays the app's own.
    #[serde(default)]
    pub files: Vec<File>,
}

/// One of an update's files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Where it goes in the app, such as `public/build/assets/app-C8F9HNMo.js`.
    pub path: String,
    /// The SHA-256 of what's in it, in hexadecimal.
    pub sha256: String,
    pub size: u64,
}

impl File {
    /// Where it is under the app's updates: by what's in it, with its extension, which web servers
    /// go by to compress it and say what it is.
    pub fn address(&self) -> String {
        let name = self.path.rsplit('/').next().unwrap_or_default();
        match name.rsplit_once('.') {
            Some((_, extension))
                if (1..=8).contains(&extension.len()) && extension.bytes().all(|byte| byte.is_ascii_alphanumeric()) =>
            {
                format!("files/{}.{}", self.sha256, extension.to_ascii_lowercase())
            }
            _ => format!("files/{}", self.sha256),
        }
    }
}

impl Manifest {
    /// Whether it has any files in `folder`, one of [`PUBLIC`], [`VIEWS`] and [`LANG`].
    pub fn replaces(&self, folder: &str) -> bool {
        self.files.iter().any(|file| is_in(&file.path, folder))
    }

    /// Check the files are ones an update may have.
    ///
    /// # Errors
    ///
    /// When it has none and doesn't say to go back to the app's own, one is outside the folders an
    /// update replaces, two are the same, or they're too big.
    pub fn check(&self) -> Result<(), Invalid> {
        if self.files.is_empty() != self.built_in {
            return Err(Invalid::Empty);
        }
        let mut paths = HashSet::new();
        let mut total = 0_u64;
        for file in &self.files {
            if !is_allowed(&file.path) || !paths.insert(file.path.as_str()) {
                return Err(Invalid::Path(file.path.clone()));
            }
            if file.sha256.len() != 64
                || !file.sha256.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err(Invalid::Path(file.path.clone()));
            }
            total = total.saturating_add(file.size);
            if file.size > MAX_FILE_BYTES || total > MAX_UPDATE_BYTES {
                return Err(Invalid::Size(file.path.clone()));
            }
        }
        Ok(())
    }
}

/// Why an update can't be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invalid {
    Unreadable(String),
    Key,
    Signature,
    Other { app: String, build: u32 },
    Empty,
    Path(String),
    Size(String),
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(error) => write!(f, "it isn't an update's manifest: {error}"),
            Self::Key => write!(f, "the app's key for updates isn't one"),
            Self::Signature => write!(f, "it isn't signed with the app's key"),
            Self::Other { app, build } => write!(f, "it's for {app}, build {build}"),
            Self::Empty => write!(f, "it has no files"),
            Self::Path(path) => write!(f, "it can't have the file `{path}`"),
            Self::Size(path) => write!(f, "it's too big, by `{path}`"),
        }
    }
}

impl std::error::Error for Invalid {}

/// Check a phone may look for updates at `url`: over HTTPS, or on the phone itself, for trying them
/// with `adb reverse` or on a simulator.
///
/// # Errors
///
/// A message for people when it may not.
pub fn check_url(url: &str) -> Result<(), String> {
    let is_plain = |rest: &str| !rest.is_empty() && !rest.contains(['?', '#', '@', '\\', ' ', '"', '\n']);
    if url.strip_prefix("https://").is_some_and(|rest| is_plain(rest) && !rest.starts_with(['/', ':'])) {
        return Ok(());
    }
    if is_loopback(url) && is_plain(url.trim_start_matches("http://")) {
        return Ok(());
    }
    Err(format!(
        "`{url}` isn't where updates can be: an https:// address of a folder, such as https://example.com/updates"
    ))
}

/// Whether `url` is on the phone or simulator itself, over plain HTTP.
pub fn is_loopback(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    matches!(host, "127.0.0.1" | "localhost")
}

/// The build number Tauri gives the app that `conf`, its `tauri.conf.json`, describes: Android's
/// `versionCode` (which `laranative` sets iOS's to as well), or else its version's, as 1002003 for
/// 1.2.3.
pub fn build_number(conf: &serde_json::Value) -> Option<u32> {
    if let Some(code) = conf.pointer("/bundle/android/versionCode").and_then(serde_json::Value::as_u64) {
        return u32::try_from(code).ok();
    }
    let version = conf.get("version")?.as_str()?;
    let parts = version.split('.').map(|part| part.parse().ok()).collect::<Option<Vec<u32>>>()?;
    let [major, minor, patch] = parts[..] else { return None };
    major.checked_mul(1_000_000)?.checked_add(minor.checked_mul(1000)?)?.checked_add(patch)
}

fn is_in(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

/// Whether an update may have a file at `path`: a plain path, in a folder it replaces, on every
/// system. (Not `public/hot`, which would send pages to somebody's Vite for their scripts.)
fn is_allowed(path: &str) -> bool {
    [PUBLIC, VIEWS, LANG].iter().any(|folder| is_in(path, folder))
        && path != "public/hot"
        && path.len() <= 1024
        && !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|part| !part.is_empty() && part != "." && part != ".." && part.len() <= 255)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_come_over_https_or_from_the_phone_itself() {
        for url in [
            "https://example.com/updates",
            "https://cdn.example.com:8443",
            "http://127.0.0.1:8099/updates",
            "http://localhost",
        ] {
            assert_eq!(check_url(url), Ok(()), "{url}");
        }
        for url in [
            "http://example.com",
            "http://127.0.0.1.example.com",
            "http://localhost@example.com",
            "https://",
            "https:///x",
            "ftp://example.com",
            "example.com",
            "https://example.com/?a=b",
        ] {
            assert!(check_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn the_build_number_is_the_stores() {
        let conf = |text: &str| build_number(&serde_json::from_str(text).unwrap());
        assert_eq!(conf(r#"{"version":"1.2.3"}"#), Some(1_002_003));
        assert_eq!(conf(r#"{"version":"1.2.3","bundle":{"android":{"minSdkVersion":26}}}"#), Some(1_002_003));
        assert_eq!(conf(r#"{"version":"1.2.3","bundle":{"android":{"versionCode":42}}}"#), Some(42));
        assert_eq!(conf(r#"{"version":"../package.json"}"#), None);
        assert_eq!(conf("{}"), None);
    }
}
