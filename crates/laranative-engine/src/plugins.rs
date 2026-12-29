//! The plugins an app includes: `laranative plugin add camera scanner ./plugins/battery-saver`.
//!
//! The app's `native/Cargo.toml` lists them under `[package.metadata.laranative] plugins`, and
//! those there only because another requires them under `required`. Each is one of:
//!
//! - **A feature every app has** that needs a permission or an `Info.plist` entry, such as
//!   `camera`: its code is in LaraNative's bridge, and including it brings only what it asks for.
//! - **A plugin**: native code of its own, in a crate of its own, `laranative-plugin-<name>`, with
//!   an Android library, a Swift package and a manifest, `laranative-plugin.toml`. LaraNative's own
//!   (`scanner`, `maps`...) are in its `plugins/`; anyone else's is a folder on this computer
//!   (`./plugins/battery-saver`) or a crate on crates.io (`laranative-plugin-battery-saver@0.2`).
//!   Including one adds its crate to `native/Cargo.toml`, for the phone's build, which links its
//!   native code (Tauri's build includes the Android library; `laranative_build` links the Swift
//!   package); someone else's goes in the app's own `Cargo.toml` too, for its Rust API. What it
//!   builds on (`requires`, as push brings notifications) comes with it, and goes with it once
//!   nothing the app includes requires it.
//! - **Rust in the app itself**, such as `sync`: a cargo feature of the app's `laranative` crate,
//!   in its own `Cargo.toml`, so it runs on the phone and on the app's server alike.
//!
//! For each, what its manifest asks for, and only that, so the app never asks for what it doesn't
//! use: Android permissions and additions to `<application>`, in marked blocks of the generated
//! Android project's manifest, and Maven libraries in one of its Gradle build, kept in step before
//! each build; iOS usage descriptions and other `Info.plist` entries, in a marked block of
//! `native/Info.ios.plist`, which Tauri merges into the iOS app's (what the app writes there itself,
//! outside the block, wins), and entitlements, in the Xcode project's. Leaving one out takes all of
//! it away again, and what builds on it. (An iOS app explains the camera, microphone and calendar
//! whatever it includes, as Apple wants of any app with code that can ask for them.)
//!
//! Adding and removing work everything out first, a crate from crates.io included, and then write
//! every file together (`crate::changes`): one that fails part way leaves the app as it was.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use laranative_catalog::manifest::Manifest;
use laranative_catalog::{FEATURES, Feature, Native, plugin_crate};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, value};

use crate::Error;
use crate::changes::Changes;
use crate::events::Reporter;
use crate::install::relative_path;
use crate::project::{Language, Project, read_manifest};

/// The bridge plugin's crate.
const BRIDGE: &str = "tauri-plugin-laranative";
/// The runtime's crate, and the features it has a cargo feature for too: `background` runs the app
/// without its screens on Android.
const RUNTIME: &str = "laranative-runtime";
const RUNTIME_FEATURES: &[&str] = &["background"];
/// The app's own crate for its native calls, whose cargo features are the app features.
const APP_CRATE: &str = "laranative";
/// Where the app's mobile-only dependencies go: its plugins' crates, among them.
const MOBILE: &str = r#"cfg(any(target_os = "android", target_os = "ios"))"#;
const BEGIN_ANDROID: &str = "<!-- laranative:permissions: `laranative plugin add` keeps these -->";
const END_ANDROID: &str = "<!-- /laranative:permissions -->";
const BEGIN_APPLICATION: &str = "<!-- laranative:application: `laranative plugin add` keeps these -->";
const END_APPLICATION: &str = "<!-- /laranative:application -->";
const BEGIN_IOS: &str = "<!-- laranative:usage: `laranative plugin add` keeps these -->";
const END_IOS: &str = "<!-- /laranative:usage -->";

/// What Apple wants explained in every app, as LaraNative's own code in it can ask: App Store
/// Connect refuses an app that has the code and no description, whether or not the app uses it.
/// Each is written unless a plugin, or the app, has its own words for it.
const USAGE_IN_EVERY_APP: &[(&str, &str)] = &[
    ("NSCameraUsageDescription", "The flashlight is the camera's light."),
    ("NSMicrophoneUsageDescription", "The microphone records sound when you choose to."),
    ("NSCalendarsUsageDescription", "Events you add go in your calendar."),
];

/// The descriptions in `Info.plist` that are there for Apple alone, as the app doesn't include the
/// plugin that asks: `hasUsageDescription`, in the iOS plugin interface, says there are none.
const UNUSED_USAGE: &str = "LaraNativeUnusedUsage";

/// Those of [`USAGE_IN_EVERY_APP`] that a plugin asks with, so an app without it can't.
const USAGE_OF_PLUGINS: &[&str] = &["NSCameraUsageDescription", "NSMicrophoneUsageDescription"];
const BEGIN_LIBRARIES: &str = "// laranative:libraries: `laranative plugin add` keeps these";
const END_LIBRARIES: &str = "// /laranative:libraries";
const BEGIN_ENTITLEMENTS: &str = "<!-- laranative:entitlements: `laranative plugin add` keeps these -->";
const END_ENTITLEMENTS: &str = "<!-- /laranative:entitlements -->";
/// The `<meta-data>` that tells the bridge on Android which plugin each `NativePlugin` class is, so
/// it registers them in order of their names, as iOS does.
const PLUGIN_CLASSES: &str = "com.laranative.bridge.plugins";
/// Where an Android library names its `NativePlugin`, for `ServiceLoader`.
const SERVICES: &str = "src/main/resources/META-INF/services/com.laranative.bridge.NativePlugin";
/// The Tauri plugins LaraNative ran before its modules were its own, which apps depended on.
const FORMER_MODULE_CRATES: &[&str] = &[
    "tauri-plugin-barcode-scanner",
    "tauri-plugin-biometric",
    "tauri-plugin-geolocation",
    "tauri-plugin-haptics",
    "tauri-plugin-notifications",
];

/// A plugin, or a feature an app includes: what its manifest says, and what kind it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    pub manifest: Manifest,
    pub kind: Kind,
    /// Where someone else's plugin's crate is, once it's been found.
    pub dir: Option<PathBuf>,
}

/// Where a plugin's code is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// In LaraNative's bridge, in every app: including it brings the permissions it needs.
    Builtin,
    /// Rust in the app itself (`sync`): a cargo feature of its `laranative` crate.
    App,
    /// A plugin of LaraNative's own, a crate in its `plugins/`.
    Own,
    /// Someone else's plugin: a crate on this computer, or on crates.io.
    Other,
}

impl Plugin {
    fn of(feature: &Feature) -> Self {
        let kind = match feature.native {
            Native::Builtin => Kind::Builtin,
            Native::Module(_) => Kind::Own,
            Native::App => Kind::App,
        };
        Self { manifest: Manifest::of(feature), kind, dir: None }
    }

    fn other(manifest: Manifest, dir: PathBuf) -> Self {
        Self { manifest, kind: Kind::Other, dir: Some(dir) }
    }

    pub fn name(&self) -> &str {
        &self.manifest.name
    }

    /// Whether every app has it with nothing to add: built in, and needing no permission.
    pub fn is_always_on(&self) -> bool {
        let (android, ios) = (&self.manifest.android, &self.manifest.ios);
        self.kind == Kind::Builtin
            && android.permissions.is_empty()
            && ios.usage.is_empty()
            && ios.plist.is_empty()
            && ios.entitlements.is_empty()
    }

    /// Its crate, for a plugin that has one.
    pub fn crate_name(&self) -> Option<String> {
        matches!(self.kind, Kind::Own | Kind::Other).then(|| self.manifest.crate_name())
    }

    /// Its `NativePlugin` classes on Android: LaraNative's own by their name, and someone else's
    /// as its Android library's `META-INF/services` names them. None for a library from Maven,
    /// whose files aren't here.
    fn android_classes(&self) -> Vec<String> {
        let Some(project) = &self.manifest.android.project else { return Vec::new() };
        match (self.kind, &self.dir) {
            (Kind::Own, _) => {
                laranative_catalog::feature(self.name()).and_then(Feature::android_class).into_iter().collect()
            }
            (Kind::Other, Some(dir)) => std::fs::read_to_string(dir.join(project).join(SERVICES))
                .unwrap_or_default()
                .lines()
                .map(|line| line.split('#').next().unwrap_or_default().trim())
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// Every feature and plugin of LaraNative's own.
pub fn catalog() -> Vec<Plugin> {
    FEATURES.iter().map(Plugin::of).collect()
}

/// The plugins and features the app includes: LaraNative's, in the catalog's order, then others',
/// by name.
///
/// # Errors
///
/// Returns an error when `native/Cargo.toml` can't be read, or another's plugin's manifest can't be
/// found or read.
pub fn enabled(project: &Project) -> Result<Vec<Plugin>, Error> {
    enabled_in(project, &read_manifest(&native_manifest(project))?, &[])
}

/// The plugins `manifest`, the app's `native/Cargo.toml` as it is or will be, lists: others' from
/// `known` when they're there, or else found by their crate.
fn enabled_in(project: &Project, manifest: &DocumentMut, known: &[Plugin]) -> Result<Vec<Plugin>, Error> {
    let names = listed(manifest, "plugins");
    let mut plugins: Vec<Plugin> =
        FEATURES.iter().filter(|feature| names.contains(feature.name)).map(Plugin::of).collect();
    for name in names.iter().filter(|name| laranative_catalog::feature(name).is_none()) {
        if let Some(plugin) = known.iter().find(|plugin| plugin.name() == name) {
            plugins.push(plugin.clone());
            continue;
        }
        let dir = crate_dir(project, manifest, &plugin_crate(name))?;
        let plugin = Manifest::read(&dir).map_err(Error::Toolchain)?;
        plugins.push(Plugin::other(plugin, dir));
    }
    Ok(plugins)
}

/// The names `[package.metadata.laranative]` lists under `key`: `plugins`, all the app includes,
/// or `required`, those of them it includes only because another requires them.
fn listed(manifest: &DocumentMut, key: &str) -> BTreeSet<String> {
    manifest
        .get("package")
        .and_then(|package| package.get("metadata"))
        .and_then(|metadata| metadata.get("laranative"))
        .and_then(|laranative| laranative.get(key))
        .and_then(Item::as_array)
        .map(|plugins| plugins.iter().filter_map(|plugin| plugin.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// Include the plugins `specs` in the app: LaraNative's by name (`scanner`), others' by their
/// folder (`./plugins/battery-saver`, from where `laranative` runs) or as a crate from crates.io
/// (`laranative-plugin-battery-saver@0.2`).
///
/// # Errors
///
/// Returns an error for a name LaraNative doesn't know, a folder or crate that isn't a plugin, a
/// plugin that registers what's LaraNative's or another plugin's, when LaraNative isn't installed,
/// or a file can't be read or written. Then no file has changed.
pub fn add(project: &Project, specs: &[String], reporter: &dyn Reporter) -> Result<Vec<Plugin>, Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    let mut changes = Changes::new();
    let path = native_manifest(project);
    let mut manifest = changes.manifest(&path)?;
    upgrade(&mut changes, project, &mut manifest)?;
    let before = enabled_in(project, &manifest, &[])?;
    let mut added: Vec<(Plugin, Option<Source>)> = Vec::new();
    for spec in specs {
        let (plugin, source) = resolve(project, &manifest, spec)?;
        if !added.iter().any(|(other, _)| other.name() == plugin.name()) {
            added.push((plugin, source));
        }
    }
    let asked: BTreeSet<String> = added.iter().map(|(plugin, _)| plugin.name().to_owned()).collect();
    // ...and LaraNative's own that they build on: push brings notifications...
    loop {
        let required: Vec<&'static Feature> = added
            .iter()
            .flat_map(|(plugin, _)| plugin.manifest.requires.iter())
            .filter_map(|name| laranative_catalog::feature(name))
            .filter(|feature| !added.iter().any(|(plugin, _)| plugin.name() == feature.name))
            .collect();
        if required.is_empty() {
            break;
        }
        for feature in required {
            added.push((Plugin::of(feature), own_source(project, &manifest, feature.name)?));
        }
    }
    if let Some((plugin, _)) = added
        .iter()
        .find(|(plugin, _)| plugin.manifest.requires.iter().any(|name| laranative_catalog::feature(name).is_none()))
    {
        return Err(Error::Toolchain(format!(
            "`{}` requires {}: a plugin may require LaraNative's own alone",
            plugin.name(),
            plugin.manifest.requires.join(", ")
        )));
    }
    // What another's plugin registers is its own: not LaraNative's, nor another plugin's.
    let others: Vec<&Manifest> = before
        .iter()
        .chain(added.iter().map(|(plugin, _)| plugin))
        .filter(|plugin| plugin.kind == Kind::Other)
        .map(|plugin| &plugin.manifest)
        .collect();
    for (plugin, _) in added.iter().filter(|(plugin, _)| plugin.kind == Kind::Other) {
        plugin.manifest.check_claims(others.iter().copied()).map_err(Error::Toolchain)?;
    }

    let app_features: Vec<&str> =
        added.iter().filter(|(plugin, _)| plugin.kind == Kind::App).map(|(plugin, _)| plugin.name()).collect();
    if let Some(name) = app_features.first()
        && project.language == Language::Go
    {
        return Err(Error::Toolchain(format!("`{name}` is Laravel Rust's own: a Laravel Go app can't include it yet")));
    }
    set_app_features(&mut changes, project, &app_features, true)?;
    let others: Vec<(&Plugin, &Source)> = added
        .iter()
        .filter(|(plugin, _)| plugin.kind == Kind::Other)
        .filter_map(|(plugin, source)| Some((plugin, source.as_ref()?)))
        .collect();
    if project.language == Language::Rust {
        set_app_crates(&mut changes, project, &others)?;
    }

    let mut names = listed(&manifest, "plugins");
    let mut required = listed(&manifest, "required");
    for (plugin, source) in &added {
        let name = plugin.name();
        // Asked for by name, it's the app's own choice now; brought by another, it goes with it,
        // unless the app had it already.
        if asked.contains(name) {
            required.remove(name);
        } else if !names.contains(name) {
            required.insert(name.to_owned());
        }
        names.insert(name.to_owned());
        if let (Some(crate_name), Some(source)) = (plugin.crate_name(), source) {
            set_plugin_dependency(&mut manifest, &crate_name, Some(source.item(&project.native_dir())));
        }
        if RUNTIME_FEATURES.contains(&name) && manifest["dependencies"].get(RUNTIME).is_some() {
            set_dependency_feature(&mut manifest, RUNTIME, name, true);
        }
    }
    let plugins: Vec<Plugin> = added.into_iter().map(|(plugin, _)| plugin).collect();
    set_listed(&mut manifest, &names, &required);
    changes.write(&path, manifest.to_string(), &format!("includes {}", list(&plugins)))?;
    let known: Vec<Plugin> = plugins.iter().chain(&before).cloned().collect();
    let now = enabled_in(project, &manifest, &known)?;
    stage_ios(&mut changes, project, &now)?;
    stage_android(&mut changes, project, &now)?;
    changes.commit(reporter)?;
    Ok(plugins)
}

/// Leave the plugins `names` out of the app, what builds on them, and what they alone required.
///
/// # Errors
///
/// Returns an error for a plugin the app doesn't include and LaraNative doesn't know, when
/// LaraNative isn't installed, or a file can't be read or written. Then no file has changed.
pub fn remove(project: &Project, names: &[String], reporter: &dyn Reporter) -> Result<Vec<Plugin>, Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    let mut changes = Changes::new();
    let path = native_manifest(project);
    let mut manifest = changes.manifest(&path)?;
    upgrade(&mut changes, project, &mut manifest)?;
    let enabled = enabled_in(project, &manifest, &[])?;
    let mut removed: Vec<Plugin> = Vec::new();
    for name in names {
        let plugin = match laranative_catalog::feature(name) {
            Some(feature) => Plugin::of(feature),
            None => enabled.iter().find(|plugin| plugin.name() == name).cloned().ok_or_else(|| unknown(name))?,
        };
        if !removed.iter().any(|gone| gone.name() == plugin.name()) {
            removed.push(plugin);
        }
    }
    let gone = |removed: &[Plugin], plugin: &Plugin| removed.iter().any(|gone| gone.name() == plugin.name());
    let required = listed(&manifest, "required");
    loop {
        // ...what builds on them: leaving out notifications leaves out push...
        let dependents = enabled.iter().filter(|plugin| {
            plugin.manifest.requires.iter().any(|name| removed.iter().any(|gone| gone.name() == name))
        });
        // ...and what was there only for what's gone, which nothing left requires: leaving out
        // push leaves out the notifications it brought.
        let staying: Vec<&Plugin> = enabled.iter().filter(|plugin| !gone(&removed, plugin)).collect();
        let unneeded = staying.iter().copied().filter(|plugin| {
            required.contains(plugin.name())
                && !staying.iter().any(|other| other.manifest.requires.iter().any(|name| name == plugin.name()))
        });
        let more: Vec<Plugin> = dependents.chain(unneeded).filter(|plugin| !gone(&removed, plugin)).cloned().collect();
        if more.is_empty() {
            break;
        }
        for plugin in more {
            if !gone(&removed, &plugin) {
                removed.push(plugin);
            }
        }
    }

    let app_features: Vec<&str> = removed.iter().filter(|plugin| plugin.kind == Kind::App).map(Plugin::name).collect();
    if !app_features.is_empty() && project.language == Language::Rust {
        set_app_features(&mut changes, project, &app_features, false)?;
    }
    let others: Vec<String> =
        removed.iter().filter(|plugin| plugin.kind == Kind::Other).filter_map(Plugin::crate_name).collect();
    if project.language == Language::Rust && !others.is_empty() {
        remove_app_crates(&mut changes, project, &others)?;
    }

    let mut names = listed(&manifest, "plugins");
    let mut required = required;
    for plugin in &removed {
        names.remove(plugin.name());
        required.remove(plugin.name());
        if let Some(crate_name) = plugin.crate_name() {
            set_plugin_dependency(&mut manifest, &crate_name, None);
        }
        if RUNTIME_FEATURES.contains(&plugin.name()) && manifest["dependencies"].get(RUNTIME).is_some() {
            set_dependency_feature(&mut manifest, RUNTIME, plugin.name(), false);
        }
    }
    set_listed(&mut manifest, &names, &required);
    changes.write(&path, manifest.to_string(), &format!("leaves out {}", list(&removed)))?;
    let now: Vec<Plugin> = enabled.iter().filter(|plugin| !gone(&removed, plugin)).cloned().collect();
    stage_ios(&mut changes, project, &now)?;
    stage_android(&mut changes, project, &now)?;
    changes.commit(reporter)?;
    Ok(removed)
}

/// Where a plugin's crate comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// A folder on this computer.
    Path(PathBuf),
    /// A version on crates.io.
    Version(String),
    /// The workspace's own, as the app's other LaraNative crates are.
    Workspace,
}

impl Source {
    /// The dependency on it, from a `Cargo.toml` in `dir`.
    fn item(&self, dir: &Path) -> Item {
        let mut table = InlineTable::new();
        match self {
            Self::Path(path) => {
                table.insert("path", relative_path(dir, path).into());
            }
            Self::Version(version) => return value(version.as_str()),
            Self::Workspace => {
                table.insert("workspace", true.into());
            }
        }
        value(table)
    }
}

/// The plugin `spec` names, and where its crate comes from: LaraNative's own come as the bridge
/// does, from the same checkout or version. Nothing in the app changes: a crate from crates.io is
/// fetched and read in a project of its own.
fn resolve(project: &Project, manifest: &DocumentMut, spec: &str) -> Result<(Plugin, Option<Source>), Error> {
    // A folder...
    if spec.starts_with('.') || spec.contains('/') || spec.contains('\\') {
        let dir = normal(&std::env::current_dir().map(|here| here.join(spec)).unwrap_or_else(|_| PathBuf::from(spec)));
        let plugin = Manifest::read(&dir).map_err(Error::Toolchain)?;
        own_name(&plugin)?;
        check_crate(&dir, &plugin)?;
        return Ok((Plugin::other(plugin, dir.clone()), Some(Source::Path(dir))));
    }
    // ...a crate on crates.io...
    if let Some((crate_name, version)) = spec.split_once('@') {
        let dir = registry_crate(crate_name, version)?;
        let plugin = Manifest::read(&dir).map_err(Error::Toolchain)?;
        own_name(&plugin)?;
        if plugin.crate_name() != crate_name {
            return Err(Error::Toolchain(format!(
                "`{crate_name}` is the plugin `{}`, whose crate would be `{}`",
                plugin.name,
                plugin.crate_name()
            )));
        }
        return Ok((Plugin::other(plugin, dir), Some(Source::Version(version.to_owned()))));
    }
    // ...or one of LaraNative's own.
    let feature = laranative_catalog::feature(spec).ok_or_else(|| unknown(spec))?;
    let source = own_source(project, manifest, feature.name)?;
    Ok((Plugin::of(feature), source))
}

/// Fetch the crate `crate_name` at `version` from crates.io, in a project of its own made for it,
/// and say where Cargo keeps it.
fn registry_crate(crate_name: &str, version: &str) -> Result<PathBuf, Error> {
    let valid =
        |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_.^~=<>*, +".contains(c));
    if !valid(crate_name) || !valid(version) {
        return Err(Error::Toolchain(format!("`{crate_name}@{version}` isn't a crate and its version")));
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |at| at.as_nanos());
    let probe = std::env::temp_dir().join(format!("laranative-plugin-{}-{nanos}", std::process::id()));
    let made = std::fs::create_dir_all(probe.join("src"))
        .and_then(|()| std::fs::write(probe.join("src/lib.rs"), ""))
        .and_then(|()| {
            let mut cargo = DocumentMut::new();
            cargo["package"]["name"] = value("laranative-plugin-probe");
            cargo["package"]["version"] = value("0.0.0");
            cargo["package"]["edition"] = value("2021");
            cargo["package"]["publish"] = value(false);
            cargo["dependencies"][crate_name] = value(version);
            cargo["workspace"] = Item::Table(Table::new());
            std::fs::write(probe.join("Cargo.toml"), cargo.to_string())
        });
    let found = made.map_err(|source| Error::Write { path: probe.clone(), source }).and_then(|()| {
        cargo_metadata(&probe.join("Cargo.toml"))?
            .remove(crate_name)
            .ok_or_else(|| Error::Toolchain(format!("Cargo has no `{crate_name}` at {version}")))
    });
    let _ = std::fs::remove_dir_all(&probe);
    found
}

/// The folder of each package the project at `manifest` depends on, by name, as Cargo finds them,
/// fetching them if it must.
fn cargo_metadata(manifest: &Path) -> Result<std::collections::BTreeMap<String, PathBuf>, Error> {
    let output = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()))
        .args(["metadata", "--format-version", "1", "--manifest-path"])
        .arg(manifest)
        .output()
        .map_err(|source| Error::Spawn { program: "cargo".to_owned(), source })?;
    if !output.status.success() {
        return Err(Error::Toolchain(format!(
            "Cargo couldn't find the plugin's crate: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| Error::Toolchain(format!("Cargo's metadata didn't read: {error}")))?;
    Ok(metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|package| {
            let name = package["name"].as_str()?;
            let dir = Path::new(package["manifest_path"].as_str()?).parent()?;
            Some((name.to_owned(), dir.to_path_buf()))
        })
        .collect())
}

/// Where LaraNative's own plugin `name` comes from, as the bridge does: none for a feature that
/// isn't a plugin.
fn own_source(project: &Project, manifest: &DocumentMut, name: &str) -> Result<Option<Source>, Error> {
    if laranative_catalog::feature(name).and_then(Feature::module).is_none() {
        return Ok(None);
    }
    let bridge = dependency(manifest, BRIDGE).ok_or_else(|| Error::Manifest {
        path: native_manifest(project),
        message: format!("it has no `{BRIDGE}` dependency: `laranative install` adds it"),
    })?;
    if bridge.get("workspace").and_then(Item::as_bool) == Some(true) {
        return Ok(Some(Source::Workspace));
    }
    if let Some(path) = bridge.get("path").and_then(Item::as_str) {
        return Ok(Some(Source::Path(normal(&project.native_dir().join(path).join("../../plugins").join(name)))));
    }
    let version = bridge.as_str().or_else(|| bridge.get("version").and_then(Item::as_str)).ok_or_else(|| {
        Error::Manifest { path: native_manifest(project), message: format!("its `{BRIDGE}` has no version or path") }
    })?;
    Ok(Some(Source::Version(version.to_owned())))
}

/// `path` with its `..` and `.` worked out, without looking at the disk.
fn normal(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir if normal.file_name().is_some() => {
                normal.pop();
            }
            std::path::Component::CurDir => {}
            part => normal.push(part),
        }
    }
    normal
}

/// Refuse another's plugin named as one of LaraNative's.
fn own_name(plugin: &Manifest) -> Result<(), Error> {
    if laranative_catalog::feature(&plugin.name).is_some() {
        return Err(Error::Toolchain(format!(
            "`{}` is one of LaraNative's own names: `laranative plugin add {}` adds LaraNative's",
            plugin.name, plugin.name
        )));
    }
    Ok(())
}

/// Check the plugin in `dir` is a crate named after it.
fn check_crate(dir: &Path, plugin: &Manifest) -> Result<(), Error> {
    let path = dir.join("Cargo.toml");
    let cargo = read_manifest(&path)?;
    let name = cargo.get("package").and_then(|package| package.get("name")).and_then(Item::as_str);
    if name != Some(plugin.crate_name().as_str()) {
        return Err(Error::Manifest {
            path,
            message: format!("the plugin `{}`'s crate is named `{}`, after it", plugin.name, plugin.crate_name()),
        });
    }
    Ok(())
}

fn unknown(name: &str) -> Error {
    let known: Vec<_> = FEATURES.iter().map(|feature| feature.name).collect();
    Error::Toolchain(format!(
        "there's no `{name}` plugin: LaraNative has {}. Another's is its folder (`./plugins/{name}`), or its crate on crates.io with a version (`laranative-plugin-{name}@0.1`)",
        known.join(", ")
    ))
}

fn list(plugins: &[Plugin]) -> String {
    plugins.iter().map(Plugin::name).collect::<Vec<_>>().join(", ")
}

/// The dependency `crate_name` of `manifest`, in `[dependencies]` or a target's.
fn dependency<'a>(manifest: &'a DocumentMut, crate_name: &str) -> Option<&'a Item> {
    manifest.get("dependencies").and_then(|dependencies| dependencies.get(crate_name)).or_else(|| {
        manifest
            .get("target")
            .and_then(Item::as_table)
            .into_iter()
            .flat_map(Table::iter)
            .find_map(|(_, platform)| platform.get("dependencies")?.get(crate_name))
    })
}

/// The folder of the crate `crate_name`, which `manifest`, the app's `native/Cargo.toml`, depends on:
/// by its path, or as Cargo found it.
fn crate_dir(project: &Project, manifest: &DocumentMut, crate_name: &str) -> Result<PathBuf, Error> {
    let item = dependency(manifest, crate_name).ok_or_else(|| Error::Manifest {
        path: native_manifest(project),
        message: format!("it lists a plugin whose crate, `{crate_name}`, it doesn't depend on"),
    })?;
    if let Some(path) = item.get("path").and_then(Item::as_str) {
        return Ok(project.native_dir().join(path));
    }
    // ...from crates.io, or Git: where Cargo keeps it, fetched if it must be.
    cargo_metadata(&native_manifest(project))?
        .remove(crate_name)
        .ok_or_else(|| Error::Toolchain(format!("Cargo has no `{crate_name}` among the app's dependencies")))
}

/// List `names` in `manifest`, the app's `native/Cargo.toml`, as the plugins it includes, and
/// `required` as those it includes only because another requires them.
fn set_listed(manifest: &mut DocumentMut, names: &BTreeSet<String>, required: &BTreeSet<String>) {
    forget_former_modules(manifest);
    let array = |names: &BTreeSet<String>| {
        let mut array = Array::new();
        for name in names {
            array.push(name.as_str());
        }
        value(array)
    };
    if names.is_empty() {
        // ...none: what LaraNative listed goes, as it was before any.
        let metadata = manifest.get_mut("package").and_then(|package| package.get_mut("metadata"));
        if let Some(metadata) = metadata.and_then(Item::as_table_like_mut) {
            metadata.remove("laranative");
            if metadata.is_empty()
                && let Some(package) = manifest["package"].as_table_like_mut()
            {
                package.remove("metadata");
            }
        }
        return;
    }
    manifest["package"]["metadata"]["laranative"]["plugins"] = array(names);
    let required: BTreeSet<String> = required.intersection(names).cloned().collect();
    if required.is_empty() {
        if let Some(laranative) = manifest["package"]["metadata"]["laranative"].as_table_like_mut() {
            laranative.remove("required");
        }
    } else {
        manifest["package"]["metadata"]["laranative"]["required"] = array(&required);
    }
    if let Some(metadata) = manifest["package"]["metadata"].as_table_mut() {
        metadata.set_implicit(true);
    }
}

/// Depend on the plugin crate `crate_name` in mobile builds, as `item` says, or not at all.
fn set_plugin_dependency(manifest: &mut DocumentMut, crate_name: &str, item: Option<Item>) {
    if let Some(dependencies) = manifest.get_mut("dependencies").and_then(Item::as_table_like_mut) {
        dependencies.remove(crate_name);
    }
    match item {
        Some(item) => {
            set_mobile_dependency(manifest, crate_name, "", true);
            manifest["target"][MOBILE]["dependencies"][crate_name] = item;
        }
        None => {
            set_mobile_dependency(manifest, crate_name, "", false);
            drop_empty_mobile_dependencies(manifest);
        }
    }
}

/// Turn the app features `features` on or off, in the app's own `laranative` dependency.
fn set_app_features(changes: &mut Changes, project: &Project, features: &[&str], include: bool) -> Result<(), Error> {
    if features.is_empty() {
        return Ok(());
    }
    let path = project.manifest();
    let mut manifest = changes.manifest(&path)?;
    if manifest.get("dependencies").and_then(|dependencies| dependencies.get(APP_CRATE)).is_none() {
        return Err(Error::Manifest {
            path,
            message: format!("it has no `{APP_CRATE}` dependency: `laranative install` adds it"),
        });
    }
    for feature in features {
        set_dependency_feature(&mut manifest, APP_CRATE, feature, include);
    }
    let change = format!("`{APP_CRATE}` {} {}", if include { "with" } else { "without" }, features.join(", "));
    changes.write(&path, manifest.to_string(), &change)
}

/// Depend on others' plugins' crates in the app's own `Cargo.toml`, for their Rust API.
fn set_app_crates(changes: &mut Changes, project: &Project, plugins: &[(&Plugin, &Source)]) -> Result<(), Error> {
    if plugins.is_empty() {
        return Ok(());
    }
    let path = project.manifest();
    let mut manifest = changes.manifest(&path)?;
    for (plugin, source) in plugins {
        manifest["dependencies"][&plugin.manifest.crate_name()] = source.item(&project.dir);
    }
    let change = format!(
        "depends on {}, for its Rust API",
        plugins.iter().map(|(plugin, _)| plugin.manifest.crate_name()).collect::<Vec<_>>().join(", ")
    );
    changes.write(&path, manifest.to_string(), &change)
}

/// Take others' plugins' crates out of the app's own `Cargo.toml`.
fn remove_app_crates(changes: &mut Changes, project: &Project, crates: &[String]) -> Result<(), Error> {
    let path = project.manifest();
    let mut manifest = changes.manifest(&path)?;
    let Some(dependencies) = manifest.get_mut("dependencies").and_then(Item::as_table_like_mut) else { return Ok(()) };
    let mut gone = Vec::new();
    for crate_name in crates {
        if dependencies.remove(crate_name).is_some() {
            gone.push(crate_name.as_str());
        }
    }
    if gone.is_empty() {
        return Ok(());
    }
    let change = format!("no longer depends on {}", gone.join(", "));
    changes.write(&path, manifest.to_string(), &change)
}

/// An app made when LaraNative's own plugins were features of its bridge
/// (`tauri-plugin-laranative = { features = ["scanner"] }`) depends on their crates instead:
/// `manifest`, its `native/Cargo.toml`, changed to, in `changes`.
fn upgrade(changes: &mut Changes, project: &Project, manifest: &mut DocumentMut) -> Result<(), Error> {
    let features: Vec<String> = dependency(manifest, BRIDGE)
        .and_then(|bridge| bridge.get("features"))
        .and_then(Item::as_array)
        .map(|features| features.iter().filter_map(|feature| feature.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    let modules: Vec<&str> = features
        .iter()
        .filter_map(|name| laranative_catalog::feature(name).filter(|feature| feature.module().is_some()))
        .map(|feature| feature.name)
        .collect();
    let former = FORMER_MODULE_CRATES.iter().any(|crate_name| dependency(manifest, crate_name).is_some());
    if modules.is_empty() && !former {
        return Ok(());
    }
    for name in &modules {
        set_dependency_feature(manifest, BRIDGE, name, false);
        if let Some(source) = own_source(project, manifest, name)? {
            set_plugin_dependency(manifest, &plugin_crate(name), Some(source.item(&project.native_dir())));
        }
    }
    let mut names = listed(manifest, "plugins");
    names.extend(modules.iter().map(|name| (*name).to_owned()));
    let required = listed(manifest, "required");
    set_listed(manifest, &names, &required);
    let change = if modules.is_empty() {
        "LaraNative's plugins are its own now, not Tauri's".to_owned()
    } else {
        format!("LaraNative's {} are crates of their own now", modules.join(", "))
    };
    changes.write(&native_manifest(project), manifest.to_string(), &change)
}

/// Take out the Tauri plugins LaraNative ran before its modules were its own: their native code
/// would be built into the app, and on Android it would start with the app's WebView.
fn forget_former_modules(manifest: &mut DocumentMut) {
    for crate_name in FORMER_MODULE_CRATES {
        set_mobile_dependency(manifest, crate_name, "", false);
        if let Some(dependencies) = manifest.get_mut("dependencies").and_then(Item::as_table_mut) {
            dependencies.remove(crate_name);
        }
    }
    drop_empty_mobile_dependencies(manifest);
}

/// Take out the mobile builds' dependencies, when there are none.
fn drop_empty_mobile_dependencies(manifest: &mut DocumentMut) {
    let empty = manifest
        .get("target")
        .and_then(|target| target.get(MOBILE))
        .and_then(|platform| platform.get("dependencies"))
        .and_then(Item::as_table)
        .is_some_and(Table::is_empty);
    if empty && let Some(platform) = manifest["target"][MOBILE].as_table_mut() {
        platform.remove("dependencies");
    }
}

pub(crate) fn native_manifest(project: &Project) -> PathBuf {
    project.native_dir().join("Cargo.toml")
}

/// Turn the cargo feature `feature` of the dependency `crate_name` on or off.
pub(crate) fn set_dependency_feature(manifest: &mut DocumentMut, crate_name: &str, feature: &str, on: bool) {
    let dependency = &mut manifest["dependencies"][crate_name];
    // `tauri-plugin-laranative = "0.1"` becomes a table, to have features...
    if let Some(version) = dependency.as_str().map(str::to_owned) {
        let mut table = InlineTable::new();
        table.insert("version", version.into());
        *dependency = value(table);
    }
    let Some(table) = dependency.as_table_like_mut() else { return };
    let mut features: BTreeSet<String> = table
        .get("features")
        .and_then(Item::as_array)
        .map(|features| features.iter().filter_map(|feature| feature.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    if on {
        features.insert(feature.to_owned());
    } else {
        features.remove(feature);
    }
    if features.is_empty() {
        table.remove("features");
    } else {
        let mut array = Array::new();
        for feature in &features {
            array.push(feature.as_str());
        }
        table.insert("features", value(array));
    }
    if let Some(inline) = dependency.as_inline_table_mut() {
        inline.fmt();
    }
}

/// Depend on `crate_name` in mobile builds, or not.
pub(crate) fn set_mobile_dependency(manifest: &mut DocumentMut, crate_name: &str, version: &str, on: bool) {
    if !manifest.contains_key("target") {
        let mut target = Table::new();
        target.set_implicit(true);
        manifest["target"] = Item::Table(target);
    }
    let target = &mut manifest["target"];
    if target.get(MOBILE).is_none() {
        let mut platform = Table::new();
        platform.set_implicit(true);
        target[MOBILE] = Item::Table(platform);
    }
    let dependencies = &mut target[MOBILE]["dependencies"];
    if dependencies.is_none() {
        *dependencies = Item::Table(Table::new());
    }
    let Some(dependencies) = dependencies.as_table_mut() else { return };
    if on {
        if !dependencies.contains_key(crate_name) {
            dependencies.insert(crate_name, value(version));
        }
    } else {
        dependencies.remove(crate_name);
    }
}

/// The plugins the app includes, for keeping its Android and iOS projects in step: from its
/// `native/Cargo.toml`, brought up to date in `changes` first.
fn included(changes: &mut Changes, project: &Project) -> Result<Vec<Plugin>, Error> {
    let mut manifest = changes.manifest(&native_manifest(project))?;
    upgrade(changes, project, &mut manifest)?;
    enabled_in(project, &manifest, &[])
}

/// Keep the Android project in step with the plugins the app includes: the permissions and the
/// additions to `<application>` in its manifest, the Maven libraries in its build, and push's
/// Firebase project. Does nothing until the Android project has been generated.
///
/// # Errors
///
/// Returns an error when a file can't be read or written, or a plugin's manifest can't be found.
pub fn sync_android(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let mut changes = Changes::new();
    let plugins = included(&mut changes, project)?;
    stage_android(&mut changes, project, &plugins)?;
    changes.commit(reporter)
}

/// [`sync_android`], in `changes`, for `plugins`.
fn stage_android(changes: &mut Changes, project: &Project, plugins: &[Plugin]) -> Result<(), Error> {
    let push = plugins.iter().any(|plugin| plugin.name() == "push");
    crate::push::stage_android(changes, project, push)?;
    let path = project.native_dir().join("gen/android/app/src/main/AndroidManifest.xml");
    let Some(text) = changes.text(&path)? else { return Ok(()) };

    let outside = remove_block(&text, BEGIN_ANDROID, END_ANDROID);
    let outside = remove_block(&outside, BEGIN_APPLICATION, END_APPLICATION);
    let permissions: BTreeSet<&str> = plugins
        .iter()
        .flat_map(|plugin| plugin.manifest.android.permissions.iter().map(String::as_str))
        .filter(|permission| !outside.contains(&format!("android:name=\"{permission}\"")))
        .collect();
    let block: String = permissions
        .iter()
        .map(|permission| format!("    <uses-permission android:name=\"{permission}\" />\n"))
        .collect();
    let block = format!("    {BEGIN_ANDROID}\n{block}    {END_ANDROID}\n");
    let Some(at) = outside.find("    <application").or_else(|| outside.find("<application")) else {
        return Err(Error::Manifest { path, message: "it has no <application>".to_owned() });
    };
    let updated = format!("{}{block}{}", &outside[..at], &outside[at..]);

    // ...what plugins add inside <application>, such as a key's <meta-data>...
    let mut application: String = plugins
        .iter()
        .map(|plugin| plugin.manifest.android.application.trim())
        .filter(|xml| !xml.is_empty())
        .map(|xml| xml.lines().map(|line| format!("        {}\n", line.trim_end())).collect::<String>())
        .collect();
    // ...and which plugin each `NativePlugin` class is, for the bridge's order.
    let mut classes: Vec<(&str, String)> = plugins
        .iter()
        .flat_map(|plugin| plugin.android_classes().into_iter().map(move |class| (plugin.name(), class)))
        .collect();
    classes.sort();
    if !classes.is_empty() {
        let classes: Vec<String> = classes.iter().map(|(name, class)| format!("{name}:{class}")).collect();
        application.push_str(&format!(
            "        <meta-data android:name=\"{PLUGIN_CLASSES}\" android:value=\"{}\" />\n",
            classes.join(",")
        ));
    }
    let updated = if application.is_empty() {
        updated
    } else {
        let opening = updated.find("<application").and_then(|at| updated[at..].find('>').map(|end| at + end + 1));
        let Some(opening) = opening else {
            return Err(Error::Manifest { path, message: "its <application> doesn't close".to_owned() });
        };
        format!(
            "{}\n        {BEGIN_APPLICATION}\n{application}        {END_APPLICATION}{}",
            &updated[..opening],
            &updated[opening..]
        )
    };
    changes.write(&path, updated, "permissions follow the app's plugins")?;

    let gradle = project.native_dir().join("gen/android/app/build.gradle.kts");
    if changes.text(&gradle)?.is_some() {
        stage_android_libraries(changes, &gradle, plugins)?;
    }
    Ok(())
}

/// Write the Maven libraries of `plugins` (those whose Android library isn't a Gradle project of
/// theirs) into the Gradle file at `path`, in a marked block of its dependencies. A plugin's own
/// Gradle project brings what it needs itself.
///
/// # Errors
///
/// Returns an error when the file can't be read or written, or has no `dependencies {` block.
pub(crate) fn write_android_libraries(path: &Path, plugins: &[Plugin], reporter: &dyn Reporter) -> Result<(), Error> {
    let mut changes = Changes::new();
    stage_android_libraries(&mut changes, path, plugins)?;
    changes.commit(reporter)
}

fn stage_android_libraries(changes: &mut Changes, path: &Path, plugins: &[Plugin]) -> Result<(), Error> {
    let path = path.to_owned();
    let text = changes.text(&path)?.ok_or_else(|| Error::Read {
        path: path.clone(),
        source: std::io::Error::new(std::io::ErrorKind::NotFound, "there's no such file"),
    })?;
    let libraries: BTreeSet<&str> =
        plugins.iter().filter_map(|plugin| plugin.manifest.android.library.as_deref()).collect();
    let outside = remove_block(&text, BEGIN_LIBRARIES, END_LIBRARIES);
    let block: String = libraries.iter().map(|library| format!("    implementation(\"{library}\")\n")).collect();
    let block = format!("    {BEGIN_LIBRARIES}\n{block}    {END_LIBRARIES}\n");
    let Some(at) = outside.find("\ndependencies {\n").map(|at| at + "\ndependencies {\n".len()) else {
        return Err(Error::Manifest { path, message: "it has no `dependencies {` block".to_owned() });
    };
    let updated = format!("{}{block}{}", &outside[..at], &outside[at..]);
    changes.write(&path, updated, "libraries follow the app's plugins")
}

/// Keep `native/Info.ios.plist`'s usage descriptions and other entries in step with the plugins the
/// app includes, and the Xcode project's entitlements, once it's been generated.
///
/// # Errors
///
/// Returns an error when a file can't be read or written, or a plugin's manifest can't be found.
pub fn sync_ios(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let mut changes = Changes::new();
    let plugins = included(&mut changes, project)?;
    stage_ios(&mut changes, project, &plugins)?;
    changes.commit(reporter)
}

/// [`sync_ios`], in `changes`, for `plugins`.
fn stage_ios(changes: &mut Changes, project: &Project, plugins: &[Plugin]) -> Result<(), Error> {
    let path = project.native_dir().join("Info.ios.plist");
    stage_ios_entitlements(changes, project, plugins)?;
    let text = changes.text(&path)?.unwrap_or_default();
    let text_or_empty = if text.is_empty() { EMPTY_PLIST.to_owned() } else { text.clone() };

    let outside = remove_block(&text_or_empty, BEGIN_IOS, END_IOS);
    let mut keys = BTreeSet::new();
    let mut block = String::new();
    for plugin in plugins {
        for (key, description) in &plugin.manifest.ios.usage {
            // The app's own wording, outside the block, wins...
            if outside.contains(&format!("<key>{key}</key>")) || !keys.insert(key.clone()) {
                continue;
            }
            block.push_str(&format!("    <key>{key}</key>\n    <string>{}</string>\n", escape_xml(description)));
        }
    }
    // Other entries, unless the app sets any of their keys itself...
    for entry in plugins.iter().map(|plugin| plugin.manifest.ios.plist.as_str()).filter(|entry| !entry.is_empty()) {
        let entry_keys: Vec<&str> = plist_keys(entry).collect();
        if entry_keys.iter().any(|key| outside.contains(&format!("<key>{key}</key>")) || keys.contains(*key)) {
            continue;
        }
        keys.extend(entry_keys.iter().map(|key| (*key).to_owned()));
        block.push_str(entry);
    }
    // ...and what every app explains, whether it uses it or not. The list of those it doesn't is
    // written even when it's empty, as Tauri adds to the Xcode project's own Info.plist, and takes
    // nothing away.
    let mut unused = String::new();
    for (key, description) in USAGE_IN_EVERY_APP {
        if outside.contains(&format!("<key>{key}</key>")) || keys.contains(*key) {
            continue;
        }
        block.push_str(&format!("    <key>{key}</key>\n    <string>{}</string>\n", escape_xml(description)));
        if USAGE_OF_PLUGINS.contains(key) {
            unused.push_str(&format!("        <string>{key}</string>\n"));
        }
    }
    block.push_str(&format!("    <key>{UNUSED_USAGE}</key>\n    <array>\n{unused}    </array>\n"));
    let Some(updated) = with_usage(&outside, &block) else {
        return Err(Error::Manifest { path, message: "it has no <dict>".to_owned() });
    };
    changes.write(&path, updated, "iOS asks with these descriptions")
}

/// An `Info.ios.plist` with nothing in it, as LaraNative makes one.
const EMPTY_PLIST: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n</dict>\n</plist>\n";

/// `outside`, a plist without LaraNative's block, with the block of `entries` at the top of its
/// `<dict>`: none when it has none.
fn with_usage(outside: &str, entries: &str) -> Option<String> {
    let block = format!("    {BEGIN_IOS}\n{entries}    {END_IOS}\n");
    let at = outside.find("<dict>")?;
    Some(format!(
        "{}\n{block}{}",
        &outside[..at + "<dict>".len()],
        outside[at + "<dict>".len()..].trim_start_matches('\n')
    ))
}

/// The keys of the plist XML `entry`.
fn plist_keys(entry: &str) -> impl Iterator<Item = &str> {
    entry.split("<key>").skip(1).filter_map(|rest| rest.split("</key>").next())
}

/// Keep the iOS app's entitlements in step with its plugins: push needs APNs's. Does nothing until
/// the Xcode project has been generated.
fn stage_ios_entitlements(changes: &mut Changes, project: &Project, plugins: &[Plugin]) -> Result<(), Error> {
    let Ok(targets) = std::fs::read_dir(project.native_dir().join("gen/apple")) else { return Ok(()) };
    for target in targets.filter_map(Result::ok).filter(|entry| entry.file_name().to_string_lossy().ends_with("_iOS")) {
        let Ok(files) = std::fs::read_dir(target.path()) else { continue };
        for path in files.filter_map(Result::ok).map(|entry| entry.path()) {
            if path.extension().is_none_or(|extension| extension != "entitlements") {
                continue;
            }
            let Ok(Some(text)) = changes.text(&path) else { continue };
            let outside = remove_block(&text, BEGIN_ENTITLEMENTS, END_ENTITLEMENTS);
            let mut keys = BTreeSet::new();
            let mut entries = String::new();
            for entry in
                plugins.iter().map(|plugin| plugin.manifest.ios.entitlements.as_str()).filter(|entry| !entry.is_empty())
            {
                let entry_keys: Vec<&str> = plist_keys(entry).collect();
                // The app's own, outside the block, win...
                if entry_keys.iter().any(|key| outside.contains(&format!("<key>{key}</key>")) || keys.contains(*key)) {
                    continue;
                }
                keys.extend(entry_keys);
                entries.push_str(entry);
            }
            let block = if entries.is_empty() {
                String::new()
            } else {
                format!("    {BEGIN_ENTITLEMENTS}\n{entries}    {END_ENTITLEMENTS}\n")
            };
            let Some(at) = outside.find("<dict>") else { continue };
            let updated = format!(
                "{}\n{block}{}",
                &outside[..at + "<dict>".len()],
                outside[at + "<dict>".len()..].trim_start_matches('\n')
            );
            changes.write(&path, updated, "entitlements follow the app's plugins")?;
        }
    }
    Ok(())
}

/// `text` without the lines from `begin` to `end`, inclusive.
pub(crate) fn remove_block(text: &str, begin: &str, end: &str) -> String {
    let (Some(start), Some(stop)) = (text.find(begin), text.find(end)) else { return text.to_owned() };
    let start = text[..start].rfind('\n').map_or(0, |newline| newline + 1);
    let stop = text[stop..].find('\n').map_or(text.len(), |newline| stop + newline + 1);
    format!("{}{}", &text[..start], &text[stop..])
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[lib]\nname = \"app\"\n[dependencies]\nlaravel-rust = \"0.7\"\n").unwrap();
        std::fs::create_dir_all(dir.path().join("native/gen/android/app/src/main")).unwrap();
        std::fs::write(
            dir.path().join("native/Cargo.toml"),
            "[package]\nname = \"demo-native\"\nversion = \"0.1.0\"\n\n[dependencies]\ntauri-plugin-laranative = { path = \"../laranative/crates/tauri-plugin-laranative\" }\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("native/tauri.conf.json"), "{}").unwrap();
        std::fs::write(
            dir.path().join("native/gen/android/app/src/main/AndroidManifest.xml"),
            "<manifest>\n    <uses-permission android:name=\"android.permission.INTERNET\" />\n    <uses-permission android:name=\"android.permission.CAMERA\" />\n\n    <application android:label=\"Demo\">\n    </application>\n</manifest>\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("native/gen/android/app/build.gradle.kts"),
            "plugins {\n    id(\"com.android.application\")\n}\n\ndependencies {\n    implementation(\"androidx.webkit:webkit:1.14.0\")\n}\n",
        )
        .unwrap();
        let project = Project::find(dir.path()).unwrap();
        (dir, project)
    }

    fn read(dir: &tempfile::TempDir, path: &str) -> String {
        std::fs::read_to_string(dir.path().join(path)).unwrap()
    }

    fn names(project: &Project) -> Vec<String> {
        enabled(project).unwrap().iter().map(|plugin| plugin.name().to_owned()).collect()
    }

    #[test]
    fn a_plugin_brings_its_crate_permissions_and_descriptions() {
        let (dir, project) = app();
        add(&project, &["biometrics".to_owned(), "scanner".to_owned()], &crate::events::ignore()).unwrap();
        add(&project, &["biometrics".to_owned()], &crate::events::ignore()).unwrap();

        // Each plugin's crate, from where the bridge comes from, in mobile builds...
        let manifest = read(&dir, "native/Cargo.toml");
        assert!(
            manifest.contains("laranative-plugin-biometrics = { path = \"../laranative/plugins/biometrics\" }"),
            "{manifest}"
        );
        assert!(
            manifest.contains("laranative-plugin-scanner = { path = \"../laranative/plugins/scanner\" }"),
            "{manifest}"
        );
        assert!(manifest.contains(&format!("[target.'{MOBILE}'.dependencies]")), "{manifest}");
        assert!(manifest.contains(r#"plugins = ["biometrics", "scanner"]"#), "{manifest}");
        assert!(!manifest.contains("features"), "{manifest}");
        assert_eq!(names(&project), ["scanner", "biometrics"]);
        // ...whose libraries come with them: none in the app's Gradle build.
        let gradle = read(&dir, "native/gen/android/app/build.gradle.kts");
        assert!(gradle.contains("dependencies {\n    // laranative:libraries"), "{gradle}");
        assert!(!gradle.contains("camera"), "{gradle}");

        // Permissions already declared aren't declared twice...
        let android = read(&dir, "native/gen/android/app/src/main/AndroidManifest.xml");
        assert!(android.contains("android.permission.USE_BIOMETRIC"), "{android}");
        assert_eq!(android.matches("android.permission.CAMERA").count(), 1, "{android}");
        assert!(android.find(BEGIN_ANDROID) < android.find("<application"), "{android}");
        let ios = read(&dir, "native/Info.ios.plist");
        assert!(
            ios.contains("<key>NSFaceIDUsageDescription</key>") && ios.contains("<key>NSCameraUsageDescription</key>"),
            "{ios}"
        );

        // ...and removing one takes away all it brought.
        remove(&project, &["scanner".to_owned()], &crate::events::ignore()).unwrap();
        let manifest = read(&dir, "native/Cargo.toml");
        assert!(manifest.contains("laranative-plugin-biometrics") && !manifest.contains("scanner"), "{manifest}");
        let ios = read(&dir, "native/Info.ios.plist");
        assert!(!ios.contains("The camera reads QR codes"), "{ios}");
        assert_eq!(ios.matches(BEGIN_IOS).count(), 1, "{ios}");
        remove(&project, &["biometrics".to_owned()], &crate::events::ignore()).unwrap();
        let manifest = read(&dir, "native/Cargo.toml");
        assert!(!manifest.contains("laranative-plugin") && !manifest.contains("[target"), "{manifest}");
    }

    #[test]
    fn push_brings_notifications_and_goes_with_them() {
        let (dir, project) = app();
        // An app from before the modules were LaraNative's own...
        let path = dir.path().join("native/Cargo.toml");
        let old = std::fs::read_to_string(&path).unwrap()
            + "\n[target.'cfg(any(target_os = \"android\", target_os = \"ios\"))'.dependencies]\ntauri-plugin-notifications = \"0.4.6\"\n";
        std::fs::write(&path, old).unwrap();
        std::fs::create_dir_all(dir.path().join("native/gen/apple/demo-native_iOS")).unwrap();
        let entitlements = dir.path().join("native/gen/apple/demo-native_iOS/demo-native_iOS.entitlements");
        std::fs::write(&entitlements, "<plist version=\"1.0\">\n<dict>\n</dict>\n</plist>\n").unwrap();

        add(&project, &["push".to_owned()], &crate::events::ignore()).unwrap();
        let manifest = std::fs::read_to_string(&path).unwrap();
        assert!(
            manifest.contains("laranative-plugin-push") && manifest.contains("laranative-plugin-notifications"),
            "{manifest}"
        );
        assert!(manifest.contains(r#"required = ["notifications"]"#), "{manifest}");
        assert!(!manifest.contains("tauri-plugin-notifications"), "{manifest}");
        let signed = std::fs::read_to_string(&entitlements).unwrap();
        assert!(signed.contains("<key>aps-environment</key>\n    <string>development</string>"), "{signed}");

        // Leaving out notifications leaves out push, which shows them...
        remove(&project, &["notifications".to_owned()], &crate::events::ignore()).unwrap();
        assert!(enabled(&project).unwrap().is_empty());
        assert!(!std::fs::read_to_string(&entitlements).unwrap().contains("aps-environment"));
        assert!(!std::fs::read_to_string(&path).unwrap().contains("laranative-plugin"));

        // ...and leaving out push leaves out the notifications it brought...
        add(&project, &["push".to_owned()], &crate::events::ignore()).unwrap();
        let removed = remove(&project, &["push".to_owned()], &crate::events::ignore()).unwrap();
        assert_eq!(removed.iter().map(Plugin::name).collect::<Vec<_>>(), ["push", "notifications"]);
        assert!(enabled(&project).unwrap().is_empty());
        let manifest = std::fs::read_to_string(&path).unwrap();
        assert!(!manifest.contains("laranative-plugin") && !manifest.contains("metadata"), "{manifest}");

        // ...but not those the app asked for itself, before or after.
        for order in [["notifications", "push"], ["push", "notifications"]] {
            for name in order {
                add(&project, &[name.to_owned()], &crate::events::ignore()).unwrap();
            }
            remove(&project, &["push".to_owned()], &crate::events::ignore()).unwrap();
            assert_eq!(names(&project), ["notifications"], "{order:?}");
            assert!(!read(&dir, "native/Cargo.toml").contains("required"), "{order:?}");
            remove(&project, &["notifications".to_owned()], &crate::events::ignore()).unwrap();
        }
    }

    /// The generated Android project's Gradle files, as Tauri makes them.
    fn gradle(dir: &tempfile::TempDir) {
        std::fs::write(
            dir.path().join("native/gen/android/build.gradle.kts"),
            "buildscript {\n    dependencies {\n        classpath(\"com.android.tools.build:gradle:8.11.0\")\n    }\n}\n",
        )
        .unwrap();
    }

    #[test]
    fn push_brings_its_firebase_project_and_takes_it_away() {
        let (dir, project) = app();
        gradle(&dir);
        std::fs::write(dir.path().join("native/google-services.json"), "{\"project_info\": {}}").unwrap();
        sync_android(&project, &crate::events::ignore()).unwrap();
        sync_ios(&project, &crate::events::ignore()).unwrap();
        let before = files(&dir);

        // With push, the Android build applies Google's plugin, with a copy of the file...
        add(&project, &["push".to_owned()], &crate::events::ignore()).unwrap();
        assert!(read(&dir, "native/gen/android/build.gradle.kts").contains("com.google.gms:google-services"));
        assert!(read(&dir, "native/gen/android/app/build.gradle.kts").contains("com.google.gms.google-services"));
        assert!(dir.path().join("native/gen/android/app/google-services.json").is_file());

        // ...and without it, it doesn't, though the app keeps its Firebase project's file.
        remove(&project, &["push".to_owned()], &crate::events::ignore()).unwrap();
        assert!(!read(&dir, "native/gen/android/build.gradle.kts").contains("google-services"));
        assert!(!read(&dir, "native/gen/android/app/build.gradle.kts").contains("google-services"));
        assert!(!dir.path().join("native/gen/android/app/google-services.json").exists());
        assert!(dir.path().join("native/google-services.json").is_file());
        sync_android(&project, &crate::events::ignore()).unwrap();
        assert!(!read(&dir, "native/gen/android/app/build.gradle.kts").contains("google-services"));
        assert_same(&before, &files(&dir));
    }

    #[test]
    fn an_app_whose_bridge_had_its_plugins_gets_their_crates() {
        let (dir, project) = app();
        let path = dir.path().join("native/Cargo.toml");
        std::fs::write(
            &path,
            "[package]\nname = \"demo-native\"\nversion = \"0.1.0\"\nmetadata = { laranative = { plugins = [\"camera\", \"maps\"] } }\n\n[dependencies]\ntauri-plugin-laranative = { version = \"0.1\", features = [\"maps\", \"video\"] }\n",
        )
        .unwrap();
        sync_android(&project, &crate::events::ignore()).unwrap();
        let manifest = std::fs::read_to_string(&path).unwrap();
        assert!(manifest.contains("tauri-plugin-laranative = { version = \"0.1\" }"), "{manifest}");
        assert!(
            manifest.contains("laranative-plugin-maps = \"0.1\"")
                && manifest.contains("laranative-plugin-video = \"0.1\""),
            "{manifest}"
        );
        assert!(manifest.contains(r#"plugins = ["camera", "maps", "video"]"#), "{manifest}");
        assert_eq!(names(&project), ["camera", "maps", "video"]);
    }

    /// Another's plugin, `battery-saver`, in a folder of its own.
    fn battery_saver(dir: &Path, manifest: &str) -> PathBuf {
        let plugin = dir.join("plugins/battery-saver");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("laranative-plugin.toml"), manifest).unwrap();
        std::fs::write(
            plugin.join("Cargo.toml"),
            "[package]\nname = \"laranative-plugin-battery-saver\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        plugin
    }

    #[test]
    fn anothers_plugin_comes_from_its_folder_and_goes() {
        let (dir, project) = app();
        let plugin = battery_saver(
            dir.path(),
            r#"
name = "battery-saver"
summary = "Whether the phone is saving its battery"
functions = ["BatterySaver.Status"]
requires = ["notifications"]

[android]
library = "com.example:battery-saver:1.0.0"
permissions = ["android.permission.WAKE_LOCK"]
application = '<meta-data android:name="com.example.KEY" android:value="1" />'

[ios]
plist = "    <key>UIRequiresPersistentWiFi</key>\n    <true/>\n"

[ios.usage]
NSMotionUsageDescription = "It counts steps."
"#,
        );
        let added = add(&project, &[plugin.display().to_string()], &crate::events::ignore()).unwrap();
        assert_eq!(added.iter().map(Plugin::name).collect::<Vec<_>>(), ["battery-saver", "notifications"]);
        assert_eq!(added[0].kind, Kind::Other);

        // Its crate, in the phone's build and the app's own, for its Rust API...
        let manifest = read(&dir, "native/Cargo.toml");
        assert!(
            manifest.contains("laranative-plugin-battery-saver = { path = \"../plugins/battery-saver\" }"),
            "{manifest}"
        );
        assert!(manifest.contains(r#"plugins = ["battery-saver", "notifications"]"#), "{manifest}");
        let app = read(&dir, "Cargo.toml");
        assert!(app.contains("laranative-plugin-battery-saver = { path = \"plugins/battery-saver\" }"), "{app}");
        // ...and all its manifest asks for.
        let android = read(&dir, "native/gen/android/app/src/main/AndroidManifest.xml");
        assert!(android.contains("android.permission.WAKE_LOCK"), "{android}");
        assert!(
            android.contains(&format!("<application android:label=\"Demo\">\n        {BEGIN_APPLICATION}\n        <meta-data android:name=\"com.example.KEY\" android:value=\"1\" />\n        <meta-data android:name=\"{PLUGIN_CLASSES}\" android:value=\"notifications:com.laranative.plugin.notifications.NotificationsPlugin\" />\n        {END_APPLICATION}\n    </application>")),
            "{android}"
        );
        let gradle = read(&dir, "native/gen/android/app/build.gradle.kts");
        assert!(gradle.contains("    implementation(\"com.example:battery-saver:1.0.0\")\n"), "{gradle}");
        let ios = read(&dir, "native/Info.ios.plist");
        assert!(
            ios.contains("<key>NSMotionUsageDescription</key>") && ios.contains("UIRequiresPersistentWiFi"),
            "{ios}"
        );
        assert_eq!(names(&project), ["notifications", "battery-saver"]);
        // Syncing again changes nothing...
        sync_android(&project, &crate::events::ignore()).unwrap();
        assert_eq!(read(&dir, "native/gen/android/app/src/main/AndroidManifest.xml"), android);

        // ...and leaving it out takes all of it away.
        remove(&project, &["battery-saver".to_owned()], &crate::events::ignore()).unwrap();
        assert!(!read(&dir, "native/Cargo.toml").contains("battery-saver"));
        assert!(!read(&dir, "Cargo.toml").contains("battery-saver"));
        let android = read(&dir, "native/gen/android/app/src/main/AndroidManifest.xml");
        assert!(
            !android.contains("WAKE_LOCK") && !android.contains("meta-data") && !android.contains(BEGIN_APPLICATION),
            "{android}"
        );
        assert!(!read(&dir, "native/gen/android/app/build.gradle.kts").contains("battery-saver"));
        let ios = read(&dir, "native/Info.ios.plist");
        assert!(!ios.contains("NSMotionUsageDescription") && !ios.contains("UIRequiresPersistentWiFi"), "{ios}");
        // ...with the notifications it brought, which nothing else requires.
        assert!(names(&project).is_empty());
    }

    #[test]
    fn a_plugin_that_isnt_one_is_refused() {
        let (dir, project) = app();
        let plugin = battery_saver(dir.path(), "name = \"camera\"\nsummary = \"Not LaraNative's\"\n");
        let error = add(&project, &[plugin.display().to_string()], &crate::events::ignore()).unwrap_err().to_string();
        assert!(error.contains("LaraNative's own names"), "{error}");
        let plugin = battery_saver(dir.path(), "name = \"battery\"\nsummary = \"Misnamed\"\n");
        let error = add(&project, &[plugin.display().to_string()], &crate::events::ignore()).unwrap_err().to_string();
        assert!(error.contains("laranative-plugin-battery"), "{error}");
        let error =
            add(&project, &[dir.path().display().to_string()], &crate::events::ignore()).unwrap_err().to_string();
        assert!(error.contains("isn't a LaraNative plugin"), "{error}");
    }

    #[test]
    fn the_example_plugin_adds_and_goes() {
        let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/battery-saver");
        if !example.is_dir() {
            return;
        }
        let (dir, project) = app();
        add(&project, &[example.display().to_string()], &crate::events::ignore()).unwrap();
        let plugins = enabled(&project).unwrap();
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].manifest.functions, ["BatterySaver.Status"]);
        assert!(read(&dir, "Cargo.toml").contains("laranative-plugin-battery-saver"));
        // The bridge on Android learns which plugin its class is...
        let android = read(&dir, "native/gen/android/app/src/main/AndroidManifest.xml");
        assert!(android.contains("battery-saver:com.example.batterysaver.BatterySaverPlugin"), "{android}");
        remove(&project, &["battery-saver".to_owned()], &crate::events::ignore()).unwrap();
        assert!(enabled(&project).unwrap().is_empty());
        assert!(!read(&dir, "native/Cargo.toml").contains("battery-saver"));
    }

    #[test]
    fn sync_is_the_apps_own_rust() {
        let (dir, project) = app();
        let app_manifest = dir.path().join("Cargo.toml");
        // An app without the crate yet is told how to get it...
        assert!(add(&project, &["sync".to_owned()], &crate::events::ignore()).is_err());

        std::fs::write(&app_manifest, std::fs::read_to_string(&app_manifest).unwrap() + "laranative = \"0.1\"\n")
            .unwrap();
        add(&project, &["sync".to_owned()], &crate::events::ignore()).unwrap();
        let manifest = std::fs::read_to_string(&app_manifest).unwrap();
        assert!(manifest.contains(r#"laranative = { version = "0.1", features = ["sync"] }"#), "{manifest}");
        // ...with nothing for the phone's shell to build, though it's listed with the rest.
        let native = read(&dir, "native/Cargo.toml");
        assert!(native.contains(r#"plugins = ["sync"]"#) && !native.contains("features"), "{native}");

        remove(&project, &["sync".to_owned()], &crate::events::ignore()).unwrap();
        let manifest = std::fs::read_to_string(&app_manifest).unwrap();
        assert!(manifest.contains(r#"laranative = { version = "0.1" }"#), "{manifest}");
        assert!(enabled(&project).unwrap().is_empty());
    }

    #[test]
    fn unknown_plugins_are_refused_with_the_list() {
        let (_dir, project) = app();
        let error = add(&project, &["teleport".to_owned()], &crate::events::ignore()).unwrap_err().to_string();
        assert!(error.contains("there's no `teleport` plugin") && error.contains("biometrics"), "{error}");
        let error = remove(&project, &["teleport".to_owned()], &crate::events::ignore()).unwrap_err().to_string();
        assert!(error.contains("there's no `teleport` plugin"), "{error}");
    }

    #[test]
    fn the_apps_own_descriptions_win() {
        let (dir, project) = app();
        std::fs::write(
            dir.path().join("native/Info.ios.plist"),
            "<plist version=\"1.0\">\n<dict>\n    <key>NSCameraUsageDescription</key>\n    <string>Scan tickets.</string>\n</dict>\n</plist>\n",
        )
        .unwrap();
        add(&project, &["scanner".to_owned()], &crate::events::ignore()).unwrap();
        let ios = read(&dir, "native/Info.ios.plist");
        assert_eq!(ios.matches("NSCameraUsageDescription").count(), 1, "{ios}");
        assert!(ios.contains("Scan tickets."), "{ios}");
    }

    /// The descriptions `ios` says are there for Apple alone.
    fn unused(ios: &str) -> Vec<&str> {
        let list = ios.split(&format!("<key>{UNUSED_USAGE}</key>")).nth(1).unwrap();
        list.split("</array>")
            .next()
            .unwrap()
            .split("<string>")
            .skip(1)
            .map(|key| &key[..key.find('<').unwrap()])
            .collect()
    }

    #[test]
    fn every_ios_app_explains_what_laranatives_own_code_can_ask() {
        let (dir, project) = app();
        sync_ios(&project, &crate::events::ignore()).unwrap();
        let ios = read(&dir, "native/Info.ios.plist");
        for (key, description) in USAGE_IN_EVERY_APP {
            let explained = format!("<key>{key}</key>\n    <string>{}</string>", escape_xml(description));
            assert_eq!(ios.matches(&explained).count(), 1, "{ios}");
        }
        // The calendar's screen is every app's; the camera and microphone are plugins'...
        assert_eq!(unused(&ios), USAGE_OF_PLUGINS);

        // ...whose own words take their place, and are used...
        add(&project, &["camera".to_owned()], &crate::events::ignore()).unwrap();
        let ios = read(&dir, "native/Info.ios.plist");
        assert_eq!(ios.matches("<key>NSCameraUsageDescription</key>").count(), 1, "{ios}");
        assert!(ios.contains("The camera takes the photos and videos you add."), "{ios}");
        assert!(unused(&ios).is_empty(), "{ios}");

        // ...as are the app's.
        remove(&project, &["camera".to_owned()], &crate::events::ignore()).unwrap();
        let own = "    <key>NSMicrophoneUsageDescription</key>\n    <string>Hum to search.</string>\n</dict>";
        std::fs::write(
            dir.path().join("native/Info.ios.plist"),
            read(&dir, "native/Info.ios.plist").replacen("</dict>", own, 1),
        )
        .unwrap();
        sync_ios(&project, &crate::events::ignore()).unwrap();
        let ios = read(&dir, "native/Info.ios.plist");
        assert_eq!(ios.matches("<key>NSMicrophoneUsageDescription</key>").count(), 1, "{ios}");
        assert!(ios.contains("Hum to search."), "{ios}");
        assert_eq!(unused(&ios), ["NSCameraUsageDescription"]);
    }

    #[test]
    fn background_work_brings_its_ios_task() {
        let (dir, project) = app();
        add(&project, &["background".to_owned()], &crate::events::ignore()).unwrap();
        let ios = read(&dir, "native/Info.ios.plist");
        assert!(ios.contains("<string>processing</string>"), "{ios}");
        assert!(ios.contains("<string>$(PRODUCT_BUNDLE_IDENTIFIER).laranative.background</string>"), "{ios}");

        // ...once, however often it's synced, and not at all once it's removed...
        add(&project, &["background".to_owned()], &crate::events::ignore()).unwrap();
        let ios = read(&dir, "native/Info.ios.plist");
        assert_eq!(ios.matches("BGTaskSchedulerPermittedIdentifiers").count(), 1, "{ios}");
        remove(&project, &["background".to_owned()], &crate::events::ignore()).unwrap();
        let ios = read(&dir, "native/Info.ios.plist");
        assert!(!ios.contains("BGTaskSchedulerPermittedIdentifiers") && !ios.contains("processing"), "{ios}");
    }

    /// Every file in the app, by its path in it, but for the plugins the tests write in `plugins/`.
    fn files(dir: &tempfile::TempDir) -> std::collections::BTreeMap<PathBuf, String> {
        fn walk(dir: &Path, top: &Path, files: &mut std::collections::BTreeMap<PathBuf, String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path == top.join("plugins") {
                    continue;
                }
                if path.is_dir() {
                    walk(&path, top, files);
                } else {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    files.insert(path.strip_prefix(top).unwrap().to_owned(), text);
                }
            }
        }
        let mut files = std::collections::BTreeMap::new();
        walk(dir.path(), dir.path(), &mut files);
        files
    }

    fn assert_same(
        before: &std::collections::BTreeMap<PathBuf, String>,
        after: &std::collections::BTreeMap<PathBuf, String>,
    ) {
        assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>());
        for (path, text) in before {
            assert_eq!(text, &after[path], "{} changed", path.display());
        }
    }

    #[test]
    fn a_change_that_fails_part_way_leaves_every_file_as_it_was() {
        let (dir, project) = app();
        gradle(&dir);
        add(&project, &["biometrics".to_owned()], &crate::events::ignore()).unwrap();
        let before = files(&dir);
        let fails = |specs: &[&str]| {
            let specs: Vec<String> = specs.iter().map(|spec| (*spec).to_owned()).collect();
            let error = add(&project, &specs, &crate::events::ignore()).unwrap_err().to_string();
            assert_same(&before, &files(&dir));
            error
        };

        // A plugin whose manifest doesn't hold together, after one that's fine...
        let bad = battery_saver(dir.path(), "name = \"battery-saver\"\nsummary = \"\"\nfunctions = [\"status\"]\n");
        assert!(fails(&["scanner", &bad.display().to_string()]).contains("function's name"));
        // ...a crate that isn't named after its plugin...
        std::fs::write(bad.join(manifest_file()), "name = \"battery-saver\"\nsummary = \"\"\n").unwrap();
        std::fs::write(bad.join("Cargo.toml"), "[package]\nname = \"battery\"\nversion = \"0.1.0\"\n").unwrap();
        assert!(fails(&["scanner", &bad.display().to_string()]).contains("named"));
        // ...one that registers what's LaraNative's...
        let plugin =
            battery_saver(dir.path(), "name = \"battery-saver\"\nsummary = \"\"\nfunctions = [\"Dialog.Toast\"]\n");
        assert!(fails(&["scanner", &plugin.display().to_string()]).contains("LaraNative's own"));
        // ...an app feature that the app's Cargo.toml can't have, with plugins that are fine...
        assert!(fails(&["scanner", "push", "sync"]).contains("`laranative` dependency"));
        // ...and an Android project the permissions can't go in, once Cargo.toml has changed.
        let android = dir.path().join("native/gen/android/app/src/main/AndroidManifest.xml");
        let manifest = std::fs::read_to_string(&android).unwrap();
        std::fs::write(&android, manifest.replace("<application", "<app")).unwrap();
        let before_android = files(&dir);
        let error = add(&project, &["scanner".to_owned()], &crate::events::ignore()).unwrap_err().to_string();
        assert!(error.contains("<application>"), "{error}");
        assert_same(&before_android, &files(&dir));
        let error = remove(&project, &["biometrics".to_owned()], &crate::events::ignore()).unwrap_err().to_string();
        assert!(error.contains("<application>"), "{error}");
        assert_same(&before_android, &files(&dir));
    }

    fn manifest_file() -> &'static str {
        laranative_catalog::manifest::FILE
    }

    #[test]
    fn two_plugins_cant_register_the_same_function() {
        let (dir, project) = app();
        let first = battery_saver(
            dir.path(),
            "name = \"battery-saver\"\nsummary = \"\"\nfunctions = [\"BatterySaver.Status\"]\ncomponents = [\"gauge\"]\n",
        );
        add(&project, &[first.display().to_string()], &crate::events::ignore()).unwrap();
        let second = dir.path().join("plugins/power");
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(
            second.join("Cargo.toml"),
            "[package]\nname = \"laranative-plugin-power\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let before = files(&dir);
        for claim in ["functions = [\"BatterySaver.Status\"]", "components = [\"gauge\"]"] {
            std::fs::write(second.join(manifest_file()), format!("name = \"power\"\nsummary = \"\"\n{claim}\n"))
                .unwrap();
            let error =
                add(&project, &[second.display().to_string()], &crate::events::ignore()).unwrap_err().to_string();
            assert!(error.contains("the plugin `battery-saver`'s"), "{error}");
            assert_same(&before, &files(&dir));
        }
        // ...nor two added together.
        std::fs::write(
            second.join(manifest_file()),
            "name = \"power\"\nsummary = \"\"\nevents = [\"Power\\\\Changed\"]\n",
        )
        .unwrap();
        remove(&project, &["battery-saver".to_owned()], &crate::events::ignore()).unwrap();
        std::fs::write(
            first.join(manifest_file()),
            "name = \"battery-saver\"\nsummary = \"\"\nevents = [\"Power\\\\Changed\"]\n",
        )
        .unwrap();
        let error =
            add(&project, &[first.display().to_string(), second.display().to_string()], &crate::events::ignore())
                .unwrap_err()
                .to_string();
        assert!(error.contains("`Power\\Changed`"), "{error}");
        assert!(enabled(&project).unwrap().is_empty());
    }

    #[test]
    fn adding_and_removing_leaves_nothing_behind() {
        let (dir, project) = app();
        gradle(&dir);
        std::fs::write(
            dir.path().join("Cargo.toml"),
            read(&dir, "Cargo.toml") + "laranative = { version = \"0.1\" }\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("native/gen/apple/demo-native_iOS")).unwrap();
        std::fs::write(
            dir.path().join("native/gen/apple/demo-native_iOS/demo-native_iOS.entitlements"),
            "<plist version=\"1.0\">\n<dict>\n</dict>\n</plist>\n",
        )
        .unwrap();
        // The app as it is once LaraNative has kept its projects in step, with no plugins...
        sync_android(&project, &crate::events::ignore()).unwrap();
        sync_ios(&project, &crate::events::ignore()).unwrap();
        let before = files(&dir);

        let plugin = battery_saver(
            dir.path(),
            "name = \"battery-saver\"\nsummary = \"\"\nrequires = [\"notifications\"]\n[android]\nlibrary = \"com.example:battery-saver:1.0.0\"\npermissions = [\"android.permission.WAKE_LOCK\"]\n[ios.usage]\nNSMotionUsageDescription = \"Steps.\"\n",
        );
        let all = ["camera", "scanner", "push", "sync", "background", "maps", &plugin.display().to_string()]
            .map(str::to_owned);
        add(&project, &all, &crate::events::ignore()).unwrap();
        assert_ne!(files(&dir), before);
        remove(
            &project,
            &["camera", "scanner", "push", "sync", "background", "maps", "battery-saver"].map(str::to_owned),
            &crate::events::ignore(),
        )
        .unwrap();
        assert_same(&before, &files(&dir));
    }

    #[test]
    fn paths_are_worked_out_without_the_disk() {
        assert_eq!(
            normal(Path::new("/a/native/../laranative/crates/bridge/../../plugins/./maps")),
            Path::new("/a/laranative/plugins/maps")
        );
    }
}
