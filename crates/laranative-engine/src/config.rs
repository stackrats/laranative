//! The phone app's settings, in the app's `.env` as the rest of its settings are, and written into
//! `native/` as it builds:
//!
//! | Key | What it is | Written to |
//! | --- | --- | --- |
//! | `APP_NAME` | The name under the app's icon | `productName`, Android's `strings.xml`, iOS's `CFBundleDisplayName` |
//! | `NATIVE_APP_ID` | The app's ID, reverse-DNS, as `com.example.notes` | `identifier` |
//! | `NATIVE_APP_VERSION` | Its version, as the stores show it: `1.2.0` | `version` |
//! | `NATIVE_APP_VERSION_CODE` | Its build number: a whole number, higher for each upload | `bundle.android.versionCode`, `bundle.iOS.bundleVersion` |
//!
//! The environment's own variables come before `.env`'s, as Laravel's `env()` has them, so a build
//! can set its own: `NATIVE_APP_VERSION_CODE=42 laranative build android`. A key that isn't set
//! leaves `native/` as it is, so `tauri.conf.json` keeps what was last built.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{Map, Value};

use crate::Error;
use crate::events::{Event, Reporter};
use crate::project::Project;

pub const NAME: &str = "APP_NAME";
pub const ID: &str = "NATIVE_APP_ID";
pub const VERSION: &str = "NATIVE_APP_VERSION";
pub const VERSION_CODE: &str = "NATIVE_APP_VERSION_CODE";

/// The most Google Play takes.
const MAX_VERSION_CODE: u32 = 2_100_000_000;

/// The settings the app's environment gives, each `None` when it doesn't.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Settings {
    pub name: Option<String>,
    pub id: Option<String>,
    pub version: Option<String>,
    pub version_code: Option<u32>,
}

impl Settings {
    /// The settings from the environment, then the app's `.env`.
    ///
    /// # Errors
    ///
    /// Returns an error for a setting that isn't one: an app ID that isn't reverse-DNS, a version
    /// that isn't three numbers, a build number that isn't a whole number from 1.
    pub fn of(project: &Project) -> Result<Self, Error> {
        let file = parse_env(&std::fs::read_to_string(project.dir.join(".env")).unwrap_or_default());
        Self::from(|key| std::env::var(key).ok().or_else(|| file.get(key).cloned()), &project.dir.join(".env"))
    }

    fn from(get: impl Fn(&str) -> Option<String>, env: &Path) -> Result<Self, Error> {
        let get = |key: &str| get(key).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
        let invalid = |key: &str, value: &str, wanted: &str| Error::Manifest {
            path: env.to_owned(),
            message: format!("{key} is \"{value}\", but it's {wanted}"),
        };

        // The skeleton's placeholder isn't a name...
        let name = get(NAME).filter(|name| name != "Laravel");
        let id = get(ID);
        if let Some(id) = &id {
            crate::install::validate_identifier(id)
                .map_err(|error| Error::Manifest { path: env.to_owned(), message: format!("{ID}: {error}") })?;
        }
        let version = get(VERSION);
        if let Some(version) = &version {
            let parts: Vec<&str> = version.split('.').collect();
            if parts.len() != 3 || parts.iter().any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err(invalid(VERSION, version, "three numbers, as 1.2.0, as both stores take"));
            }
        }
        let version_code = match get(VERSION_CODE) {
            None => None,
            Some(code) => match code.parse::<u32>() {
                Ok(number) if (1..=MAX_VERSION_CODE).contains(&number) => Some(number),
                _ => return Err(invalid(VERSION_CODE, &code, "a whole number from 1 to 2100000000")),
            },
        };
        Ok(Self { name, id, version, version_code })
    }
}

/// Write the app's settings into `native/`: `tauri.conf.json`, and the name into the Android and
/// Xcode projects. Does nothing for a setting the environment doesn't give.
///
/// # Errors
///
/// Returns an error for a setting that isn't one, when the files can't be read or written, and
/// when the app ID has changed since the Android or Xcode project was made for the old one.
pub fn sync(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    if !project.is_installed() {
        return Ok(());
    }
    let settings = Settings::of(project)?;
    if settings == Settings::default() {
        return Ok(());
    }

    let path = project.native_dir().join("tauri.conf.json");
    let text = std::fs::read_to_string(&path).map_err(|source| Error::Read { path: path.clone(), source })?;
    let mut config: Value = serde_json::from_str(&text)
        .map_err(|error| Error::Manifest { path: path.clone(), message: format!("not JSON: {error}") })?;
    let before = config.clone();

    if let (Some(id), Some(old)) = (&settings.id, config.get("identifier").and_then(Value::as_str)) {
        let made: Vec<&str> =
            ["gen/android", "gen/apple"].into_iter().filter(|dir| project.native_dir().join(dir).is_dir()).collect();
        if id != old && !made.is_empty() {
            return Err(Error::Toolchain(format!(
                "{ID} is now `{id}`, but native/{} was made for `{old}`: delete {}, and the next build makes \
                 {} again for `{id}`, with LaraNative's changes (any of yours are in git)",
                made.join(" and native/"),
                made.iter().map(|dir| format!("native/{dir}")).collect::<Vec<_>>().join(" and "),
                if made.len() == 1 { "it" } else { "them" },
            )));
        }
    }

    let old_name = config.get("productName").and_then(Value::as_str).map(str::to_owned);
    apply(&mut config, &settings);
    if config != before {
        let changed = changes(&before, &config);
        std::fs::write(&path, format!("{}\n", crate::links::pretty(&config)))
            .map_err(|source| Error::Write { path: path.clone(), source })?;
        reporter.report(Event::Updated { path, change: format!("from .env: {changed}") });
    }

    if let Some(name) = &settings.name {
        android_name(project, name, reporter)?;
        if old_name.as_deref() != Some(name) || has_ios_name(project) {
            ios_name(project, name, reporter)?;
        }
    }
    Ok(())
}

/// `config` with `settings` in it.
fn apply(config: &mut Value, settings: &Settings) {
    let Some(object) = config.as_object_mut() else { return };
    if let Some(name) = &settings.name {
        object.insert("productName".to_owned(), Value::from(name.as_str()));
    }
    if let Some(id) = &settings.id {
        object.insert("identifier".to_owned(), Value::from(id.as_str()));
    }
    if let Some(version) = &settings.version {
        object.insert("version".to_owned(), Value::from(version.as_str()));
    }
    if let Some(code) = settings.version_code {
        let bundle = object.entry("bundle").or_insert_with(|| Value::Object(Map::new()));
        if let Some(bundle) = bundle.as_object_mut() {
            for (platform, key, value) in
                [("android", "versionCode", Value::from(code)), ("iOS", "bundleVersion", Value::from(code.to_string()))]
            {
                let platform = bundle.entry(platform).or_insert_with(|| Value::Object(Map::new()));
                if let Some(platform) = platform.as_object_mut() {
                    platform.insert(key.to_owned(), value);
                }
            }
        }
    }
}

/// What changed, as `the version 1.2.0, the build number 7`.
fn changes(before: &Value, after: &Value) -> String {
    let mut found = Vec::new();
    for (pointer, what) in [
        ("/productName", "the name"),
        ("/identifier", "the app ID"),
        ("/version", "the version"),
        ("/bundle/android/versionCode", "the build number"),
    ] {
        if let Some(value) = after.pointer(pointer).filter(|value| before.pointer(pointer) != Some(*value)) {
            let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
            found.push(format!("{what} {value}"));
        }
    }
    if found.is_empty() { "the build number".to_owned() } else { found.join(", ") }
}

/// The name under the icon on Android: the app's label, which Tauri wrote when it made the project.
fn android_name(project: &Project, name: &str, reporter: &dyn Reporter) -> Result<(), Error> {
    let path = project.native_dir().join("gen/android/app/src/main/res/values/strings.xml");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
    let escaped =
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\"").replace('&', "&amp;").replace('<', "&lt;"));
    let mut updated = text.clone();
    for key in ["app_name", "main_activity_title"] {
        let open = format!("<string name=\"{key}\">");
        let Some(start) = updated.find(&open).map(|at| at + open.len()) else { continue };
        let Some(end) = updated[start..].find("</string>").map(|at| start + at) else { continue };
        updated.replace_range(start..end, &escaped);
    }
    if updated != text {
        std::fs::write(&path, &updated).map_err(|source| Error::Write { path: path.clone(), source })?;
        reporter.report(Event::Updated { path, change: format!("the app is called {name}") });
    }
    Ok(())
}

const BEGIN_NAME: &str = "<!-- LaraNative: the name under the icon, from APP_NAME -->";
const END_NAME: &str = "<!-- LaraNative: end of the name -->";

fn has_ios_name(project: &Project) -> bool {
    std::fs::read_to_string(project.native_dir().join("Info.ios.plist")).is_ok_and(|text| text.contains(BEGIN_NAME))
}

/// The name under the icon on iOS: `CFBundleDisplayName`, in `Info.ios.plist`, which Tauri merges
/// into the app's, as the plugins' descriptions are.
fn ios_name(project: &Project, name: &str, reporter: &dyn Reporter) -> Result<(), Error> {
    let path = project.native_dir().join("Info.ios.plist");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let base = if text.trim().is_empty() {
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n</dict>\n</plist>\n".to_owned()
    } else {
        text.clone()
    };
    let outside = crate::plugins::remove_block(&base, BEGIN_NAME, END_NAME);
    // The app's own, outside the block, wins...
    if outside.contains("<key>CFBundleDisplayName</key>") {
        return Ok(());
    }
    let name = name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let block =
        format!("    {BEGIN_NAME}\n    <key>CFBundleDisplayName</key>\n    <string>{name}</string>\n    {END_NAME}\n");
    let Some(at) = outside.rfind("</dict>") else {
        return Err(Error::Manifest { path, message: "it has no <dict>".to_owned() });
    };
    let updated = format!("{}{block}{}", &outside[..at], &outside[at..]);
    if updated != text {
        std::fs::write(&path, &updated).map_err(|source| Error::Write { path: path.clone(), source })?;
        reporter.report(Event::Updated { path, change: format!("the app is called {name} on iOS") });
    }
    Ok(())
}

/// The app's version and build number, as the next build has them: `.env`'s, or else what
/// `native/tauri.conf.json` was last given. A build number that isn't set is the version's, as
/// Tauri makes it: 1.2.3 is 1002003.
///
/// # Errors
///
/// Returns an error for a setting that isn't one.
pub fn version(project: &Project) -> Result<(String, u32), Error> {
    let settings = Settings::of(project)?;
    let conf = std::fs::read_to_string(project.native_dir().join("tauri.conf.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let version = settings
        .version
        .or_else(|| conf.as_ref().and_then(|conf| conf.get("version")).and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| "0.1.0".to_owned());
    let code = settings.version_code.unwrap_or_else(|| derived_code(&version));
    Ok((version, code))
}

/// Tauri's build number for `version`: 1.2.3 is 1002003.
fn derived_code(version: &str) -> u32 {
    let parts: Vec<u32> = version.split('.').map(|part| part.parse().unwrap_or(0)).collect();
    match parts[..] {
        [major, minor, patch] => {
            major.saturating_mul(1_000_000).saturating_add(minor.saturating_mul(1000)).saturating_add(patch)
        }
        _ => 1,
    }
}

/// What `laranative version` changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bump {
    Major,
    Minor,
    Patch,
    /// The same version, uploaded again: only the build number goes up.
    Build,
    /// This version, such as `2.0.0`.
    To(String),
}

impl std::str::FromStr for Bump {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "major" => Ok(Self::Major),
            "minor" => Ok(Self::Minor),
            "patch" => Ok(Self::Patch),
            "build" => Ok(Self::Build),
            version
                if version.split('.').count() == 3
                    && version.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())) =>
            {
                Ok(Self::To(version.to_owned()))
            }
            _ => Err(format!("\"{text}\" is major, minor, patch, build, or a version such as 1.2.0")),
        }
    }
}

/// Give the app its next version, or build number, in its `.env`, and return both. The build
/// number goes up by one with each, as the stores want, where `.env` sets it; otherwise the
/// version's own goes up with it.
///
/// # Errors
///
/// Returns an error for a version lower than the one now, or when `.env` can't be written.
pub fn bump(project: &Project, bump: &Bump, reporter: &dyn Reporter) -> Result<(String, u32), Error> {
    let (version, code) = version(project)?;
    let explicit_code = Settings::of(project)?.version_code.is_some();
    let parts: Vec<u32> = version.split('.').map(|part| part.parse().unwrap_or(0)).collect();
    let [major, minor, patch] = parts[..] else { return Ok((version, code)) };
    let next = match bump {
        Bump::Major => format!("{}.0.0", major + 1),
        Bump::Minor => format!("{major}.{}.0", minor + 1),
        Bump::Patch => format!("{major}.{minor}.{}", patch + 1),
        Bump::Build => version.clone(),
        Bump::To(to) => to.clone(),
    };
    let next_derived = derived_code(&next);
    if next_derived < derived_code(&version) {
        return Err(Error::Manifest {
            path: project.dir.join(".env"),
            message: format!("{next} is lower than {version}: the stores only take a higher version"),
        });
    }
    let next_code = if explicit_code || *bump == Bump::Build {
        code.max(if next == version { 0 } else { next_derived.saturating_sub(1) }).saturating_add(1)
    } else {
        next_derived
    };
    if next_code > MAX_VERSION_CODE {
        return Err(Error::Manifest {
            path: project.dir.join(".env"),
            message: format!("build number {next_code} exceeds Google Play's maximum of {MAX_VERSION_CODE}"),
        });
    }
    if next != version {
        crate::appearance::set_env(project, VERSION, &next, reporter)?;
    }
    if explicit_code || *bump == Bump::Build {
        crate::appearance::set_env(project, VERSION_CODE, &next_code.to_string(), reporter)?;
    }
    Ok((next, next_code))
}

/// A `.env` file's variables, as Laravel reads them: `KEY=value`, quoted or not, with comments.
pub(crate) fn parse_env(text: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        let value = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split(quote).next().unwrap_or_default(),
            _ => value.split(" #").next().unwrap_or_default().trim_end(),
        };
        found.insert(key.trim().to_owned(), value.to_owned());
    }
    found
}

/// The lines `laranative install` adds to an app's `.env` and `.env.example`. The build number is
/// left to the version, as Tauri has it (1.2.3 is 1002003), until the app sets its own: one lower
/// than a phone's install would be refused.
pub fn env_lines(identifier: &str, version: &str) -> String {
    format!(
        "\n# The phone app: its ID and version, which `laranative` writes into native/ as it builds;\n\
         # APP_NAME is its name. Its build number, higher for each upload to the stores, comes from\n\
         # the version (1.2.3 is 1002003) unless it's set here.\n\
         {ID}={identifier}\n{VERSION}={version}\n# {VERSION_CODE}=1002003\n"
    )
}

/// Add the phone app's settings to the app's `.env` and `.env.example`, where they aren't yet.
///
/// # Errors
///
/// Returns an error when a file can't be written.
pub fn add_to_env(project: &Project, identifier: &str, reporter: &dyn Reporter) -> Result<(), Error> {
    let version = if project.version.split('.').count() == 3 { project.version.as_str() } else { "0.1.0" };
    for file in [".env", ".env.example"] {
        let path = project.dir.join(file);
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        if parse_env(&text).contains_key(ID) {
            continue;
        }
        let updated = format!("{}\n{}", text.trim_end(), env_lines(identifier, version));
        std::fs::write(&path, updated).map_err(|source| Error::Write { path: path.clone(), source })?;
        reporter.report(Event::Updated {
            path,
            change: format!("the phone app's ID, version and build number: {ID}, {VERSION}, {VERSION_CODE}"),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: fn(Event) = |_| {};

    fn app(env: &str) -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[lib]\nname = \"app\"\n[dependencies]\nlaravel-rust = \"0.1\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("native")).unwrap();
        std::fs::write(dir.path().join("native/Cargo.toml"), "[package]\nname = \"demo-native\"\n").unwrap();
        std::fs::write(
            dir.path().join("native/tauri.conf.json"),
            r#"{"productName": "Demo", "version": "0.1.0", "identifier": "com.example.demo", "bundle": {"android": {"minSdkVersion": 26}}}"#,
        )
        .unwrap();
        std::fs::write(dir.path().join(".env"), env).unwrap();
        let project = Project::find(dir.path()).unwrap();
        (dir, project)
    }

    fn config(dir: &tempfile::TempDir) -> Value {
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("native/tauri.conf.json")).unwrap()).unwrap()
    }

    #[test]
    fn versions_move_on_with_their_build_numbers() {
        let (dir, project) = app("NATIVE_APP_VERSION=1.2.3\n");
        assert_eq!(version(&project).unwrap(), ("1.2.3".to_owned(), 1_002_003));
        // Without a build number of its own, the version's goes up with it...
        assert_eq!(bump(&project, &Bump::Patch, &QUIET).unwrap(), ("1.2.4".to_owned(), 1_002_004));
        assert_eq!(bump(&project, &Bump::Minor, &QUIET).unwrap(), ("1.3.0".to_owned(), 1_003_000));
        // ...the same version again needs one, one higher...
        assert_eq!(bump(&project, &Bump::Build, &QUIET).unwrap(), ("1.3.0".to_owned(), 1_003_001));
        // ...which goes up by one from then on.
        assert_eq!(bump(&project, &Bump::Major, &QUIET).unwrap(), ("2.0.0".to_owned(), 2_000_000));
        let env = std::fs::read_to_string(dir.path().join(".env")).unwrap();
        assert!(env.contains("NATIVE_APP_VERSION=2.0.0") && env.contains("NATIVE_APP_VERSION_CODE=2000000"), "{env}");
        assert_eq!(bump(&project, &Bump::To("2.0.1".to_owned()), &QUIET).unwrap(), ("2.0.1".to_owned(), 2_000_001));
        assert!(bump(&project, &Bump::To("1.0.0".to_owned()), &QUIET).is_err(), "the stores only take higher");
        assert_eq!("2.1.0".parse::<Bump>(), Ok(Bump::To("2.1.0".to_owned())));
        assert!("next".parse::<Bump>().is_err());

        // Bumping past Google Play's maximum build number fails cleanly without corrupting `.env`...
        let (_dir, capped) = app("NATIVE_APP_VERSION=1.0.0\nNATIVE_APP_VERSION_CODE=2100000000\n");
        let error = bump(&capped, &Bump::Build, &QUIET).unwrap_err().to_string();
        assert!(error.contains("2100000000"), "{error}");
    }

    #[test]
    fn env_files_are_read_as_laravel_reads_them() {
        let env = parse_env(
            "# A comment\nAPP_NAME=\"My Notes\"\nexport NATIVE_APP_ID=com.example.notes\nNATIVE_APP_VERSION=1.2.0 # the next\nEMPTY=\nSINGLE='a # b'\n",
        );
        assert_eq!(env["APP_NAME"], "My Notes");
        assert_eq!(env["NATIVE_APP_ID"], "com.example.notes");
        assert_eq!(env["NATIVE_APP_VERSION"], "1.2.0");
        assert_eq!(env["EMPTY"], "");
        assert_eq!(env["SINGLE"], "a # b");
    }

    #[test]
    fn settings_are_checked() {
        let env = Path::new(".env");
        let settings = |pairs: &[(&str, &str)]| {
            let pairs: HashMap<String, String> =
                pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect();
            Settings::from(|key| pairs.get(key).cloned(), env)
        };
        assert_eq!(
            settings(&[(NAME, "Laravel"), (VERSION, "2.0.1"), (VERSION_CODE, "12")]).unwrap(),
            Settings { name: None, id: None, version: Some("2.0.1".to_owned()), version_code: Some(12) }
        );
        assert!(settings(&[(ID, "com.example.my-notes")]).unwrap_err().to_string().contains("hyphens"));
        assert!(settings(&[(VERSION, "1.2")]).unwrap_err().to_string().contains("three numbers"));
        assert!(settings(&[(VERSION_CODE, "0")]).unwrap_err().to_string().contains("whole number"));
        assert!(settings(&[(VERSION_CODE, "1.5")]).is_err());
    }

    #[test]
    fn the_settings_go_into_the_tauri_config() {
        let (dir, project) = app(
            "APP_NAME=\"Notes & Co\"\nNATIVE_APP_ID=com.example.notes\nNATIVE_APP_VERSION=1.2.0\nNATIVE_APP_VERSION_CODE=7\n",
        );
        sync(&project, &QUIET).unwrap();
        let config = config(&dir);
        assert_eq!(config["productName"], "Notes & Co");
        assert_eq!(config["identifier"], "com.example.notes");
        assert_eq!(config["version"], "1.2.0");
        assert_eq!(config["bundle"]["android"], serde_json::json!({ "minSdkVersion": 26, "versionCode": 7 }));
        assert_eq!(config["bundle"]["iOS"]["bundleVersion"], "7");
        let plist = std::fs::read_to_string(dir.path().join("native/Info.ios.plist")).unwrap();
        assert!(plist.contains("<key>CFBundleDisplayName</key>\n    <string>Notes &amp; Co</string>"), "{plist}");

        // Again, nothing changes...
        let written = std::fs::read_to_string(dir.path().join("native/tauri.conf.json")).unwrap();
        sync(&project, &QUIET).unwrap();
        assert_eq!(std::fs::read_to_string(dir.path().join("native/tauri.conf.json")).unwrap(), written);
        assert_eq!(std::fs::read_to_string(dir.path().join("native/Info.ios.plist")).unwrap(), plist);
    }

    #[test]
    fn unset_settings_leave_the_config_alone() {
        let (dir, project) = app("APP_NAME=Laravel\n");
        let before = std::fs::read_to_string(dir.path().join("native/tauri.conf.json")).unwrap();
        sync(&project, &QUIET).unwrap();
        assert_eq!(std::fs::read_to_string(dir.path().join("native/tauri.conf.json")).unwrap(), before);
        assert!(!dir.path().join("native/Info.ios.plist").exists());
    }

    #[test]
    fn the_android_label_follows_the_name() {
        let (dir, project) = app("APP_NAME=Notebook\n");
        let values = dir.path().join("native/gen/android/app/src/main/res/values");
        std::fs::create_dir_all(&values).unwrap();
        std::fs::write(
            values.join("strings.xml"),
            "<resources>\n    <string name=\"app_name\">\"Demo\"</string>\n    <string name=\"main_activity_title\">\"Demo\"</string>\n</resources>",
        )
        .unwrap();
        sync(&project, &QUIET).unwrap();
        let strings = std::fs::read_to_string(values.join("strings.xml")).unwrap();
        assert_eq!(strings.matches("\"Notebook\"").count(), 2, "{strings}");
    }

    #[test]
    fn a_new_app_id_waits_for_the_projects_made_for_the_old_one_to_go() {
        let (dir, project) = app("NATIVE_APP_ID=com.example.other\n");
        std::fs::create_dir_all(dir.path().join("native/gen/android")).unwrap();
        let error = sync(&project, &QUIET).unwrap_err().to_string();
        assert!(error.contains("delete native/gen/android"), "{error}");
        assert_eq!(config(&dir)["identifier"], "com.example.demo");

        std::fs::remove_dir_all(dir.path().join("native/gen")).unwrap();
        sync(&project, &QUIET).unwrap();
        assert_eq!(config(&dir)["identifier"], "com.example.other");
    }

    #[test]
    fn install_adds_the_settings_to_the_env_files_once() {
        let (dir, project) = app("APP_NAME=Demo\n");
        std::fs::write(dir.path().join(".env.example"), "APP_NAME=Laravel\n").unwrap();
        add_to_env(&project, "com.example.demo", &QUIET).unwrap();
        add_to_env(&project, "com.example.demo", &QUIET).unwrap();
        for file in [".env", ".env.example"] {
            let env = std::fs::read_to_string(dir.path().join(file)).unwrap();
            assert_eq!(env.matches("NATIVE_APP_ID=com.example.demo\n").count(), 1, "{env}");
            assert!(env.contains("NATIVE_APP_VERSION=0.1.0\n# NATIVE_APP_VERSION_CODE=1002003\n"), "{env}");
            assert_eq!(parse_env(&env).get(VERSION_CODE), None);
        }
    }
}
