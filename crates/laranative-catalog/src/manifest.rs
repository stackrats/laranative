//! A plugin's manifest, `laranative-plugin.toml`, at the top of its crate: the same file for
//! LaraNative's own plugins and anyone else's.
//!
//! ```toml
//! name = "battery-saver"
//! summary = "Whether the phone is saving its battery, and when that changes"
//! # The bridge functions it registers, the native events it sends, and the parts of native
//! # screens it draws, by node type...
//! functions = ["BatterySaver.Status"]
//! events = ["BatterySaver\\Changed"]
//! components = []
//! # ...and LaraNative's own plugins it builds on, which `laranative plugin add` adds with it.
//! requires = []
//!
//! [android]
//! # Its Android library: a Gradle project, a folder in the plugin...
//! project = "android"
//! # ...or one from Maven instead: library = "com.example:battery-saver:1.0.0"
//! # The permissions the app declares for it, and XML for the app manifest's <application>.
//! permissions = []
//! application = ""
//!
//! [ios]
//! # Its Swift package, a folder in the plugin, and the library product to link.
//! package = "ios"
//! product = "BatterySaver"
//! # Other Info.plist entries, and the entitlements it needs, as plist XML.
//! plist = ""
//! entitlements = ""
//!
//! [ios.usage]
//! # The usage descriptions iOS asks the owner with, by key.
//! ```
//!
//! The plugin's crate is `laranative-plugin-<name>`, whose build script is
//! `laranative_build::plugin()`. Its Android library registers its functions through
//! `com.laranative.bridge.NativePlugin`, found by `ServiceLoader`; its Swift package exports
//! `laranative_plugin_<name>` (with underscores for hyphens), which makes its `NativePlugin`.
//!
//! What a plugin registers is its own: none of its functions, events or components can be one of
//! LaraNative's, or another plugin's the app includes ([`Manifest::check_claims`]).

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::{Feature, Native};

/// The manifest's file name, at the top of the plugin's crate.
pub const FILE: &str = "laranative-plugin.toml";

/// A plugin's manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Its name in `laranative plugin add`: lowercase letters, digits and hyphens.
    pub name: String,
    /// What it does, for people.
    pub summary: String,
    /// The bridge functions it registers, such as `Scanner.Scan`.
    #[serde(default)]
    pub functions: Vec<String>,
    /// The native events it sends, such as `LaraNative\Notifications\NotificationTapped`.
    #[serde(default)]
    pub events: Vec<String>,
    /// The parts of native screens it draws, by the type of their nodes, such as `map`.
    #[serde(default)]
    pub components: Vec<String>,
    /// LaraNative's own plugins it builds on, which the app includes with it.
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub android: Android,
    #[serde(default)]
    pub ios: Ios,
}

/// What the plugin brings to Android apps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Android {
    /// Its Android library, a Gradle project: a folder in the plugin, which the plugin's build
    /// script hands to Tauri's, so the app's Gradle build includes it.
    pub project: Option<String>,
    /// Or its Android library from Maven, `group:artifact:version`, which `laranative plugin add`
    /// adds to the app's Gradle build.
    pub library: Option<String>,
    /// The permissions the app declares for it.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// XML for the app manifest's `<application>`, such as a `<meta-data>` with a key, besides
    /// what its library's own manifest brings.
    #[serde(default)]
    pub application: String,
}

/// What the plugin brings to iOS apps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ios {
    /// Its Swift package: a folder in the plugin. A package it needs from a URL, such as a
    /// vendor's SDK, is that package's own dependency.
    pub package: Option<String>,
    /// The package's library product, which the app's build links.
    pub product: Option<String>,
    /// The `Info.plist` usage descriptions it needs, by key, with what the app says by default
    /// when iOS asks the owner.
    #[serde(default)]
    pub usage: BTreeMap<String, String>,
    /// Other `Info.plist` entries it needs, as plist XML: keys and their values.
    #[serde(default)]
    pub plist: String,
    /// The entitlements it needs, as plist XML: keys and their values.
    #[serde(default)]
    pub entitlements: String,
}

impl Manifest {
    /// Read a manifest from `text`, and check it.
    ///
    /// # Errors
    ///
    /// Returns what's wrong with it, for people.
    pub fn parse(text: &str) -> Result<Self, String> {
        let manifest: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        manifest.check()?;
        Ok(manifest)
    }

    /// Read the manifest of the plugin in `dir`.
    ///
    /// # Errors
    ///
    /// Returns what's wrong, for people: no manifest there, or one that doesn't read.
    pub fn read(dir: &Path) -> Result<Self, String> {
        let path = dir.join(FILE);
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("{} isn't a LaraNative plugin: it has no {FILE} ({error})", dir.display()))?;
        Self::parse(&text).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// What a feature in the catalog would say as a manifest: LaraNative's own plugins, and the
    /// features in every app, which the tooling treats alike.
    pub fn of(feature: &Feature) -> Self {
        let module = feature.module();
        Self {
            name: feature.name.to_owned(),
            summary: feature.summary.to_owned(),
            functions: feature.functions.iter().map(|&function| function.to_owned()).collect(),
            events: module
                .map(|module| module.events.iter().map(|&event| event.to_owned()).collect())
                .unwrap_or_default(),
            components: module
                .map(|module| module.components.iter().map(|&component| component.to_owned()).collect())
                .unwrap_or_default(),
            requires: module.and_then(|module| module.requires).map(str::to_owned).into_iter().collect(),
            android: Android {
                project: module.map(|_| "android".to_owned()),
                library: None,
                permissions: feature.android_permissions.iter().map(|&permission| permission.to_owned()).collect(),
                application: String::new(),
            },
            ios: Ios {
                package: module.filter(|module| module.ios).map(|_| "ios".to_owned()),
                product: None,
                usage: feature.ios_usage.iter().map(|&(key, text)| (key.to_owned(), text.to_owned())).collect(),
                plist: feature.ios_plist.to_owned(),
                entitlements: feature.ios_entitlements.to_owned(),
            },
        }
    }

    /// Its crate: `laranative-plugin-<name>`, which is also its Android library's Gradle project.
    pub fn crate_name(&self) -> String {
        crate::plugin_crate(&self.name)
    }

    /// The C function its Swift package exports, which makes its `NativePlugin`:
    /// `laranative_plugin_<name>`, with underscores for hyphens.
    pub fn ios_entry(&self) -> String {
        format!("laranative_plugin_{}", self.name.replace('-', "_"))
    }

    fn check(&self) -> Result<(), String> {
        let named = self.name.starts_with(|c: char| c.is_ascii_lowercase())
            && self.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !self.name.ends_with('-');
        if !named {
            return Err(format!(
                "its name `{}` must be lowercase letters, digits and hyphens, starting with a letter",
                self.name
            ));
        }
        if let Some(function) = self.functions.iter().find(|function| !is_function_name(function)) {
            return Err(format!("`{function}` isn't a function's name, such as `BatterySaver.Status`"));
        }
        if let Some(component) = self.components.iter().find(|component| !is_component_name(component)) {
            return Err(format!("`{component}` isn't a component's name: lowercase letters, digits and hyphens"));
        }
        if self.android.project.is_some() && self.android.library.is_some() {
            return Err("[android] has a project or a library, not both".to_owned());
        }
        if let Some(library) = &self.android.library
            && library.split(':').filter(|part| !part.is_empty()).count() != 3
        {
            return Err(format!("[android] library `{library}` isn't Maven coordinates, `group:artifact:version`"));
        }
        if self.ios.package.is_some() && self.ios.product.is_none() {
            return Err("[ios] names its package's library product, as `product`".to_owned());
        }
        for (what, text) in [("android.application", &self.android.application), ("ios.plist", &self.ios.plist)] {
            if text.contains("<!--") {
                return Err(format!("{what} can't hold XML comments"));
            }
        }
        Ok(())
    }

    /// Check that what this plugin, someone else's, registers is its own: none of its functions,
    /// events or components is LaraNative's, or one of `others`' (the other plugins the app
    /// includes, or adds with it).
    ///
    /// # Errors
    ///
    /// Returns the first that's another's, and whose it is, for people.
    pub fn check_claims<'a>(&self, others: impl IntoIterator<Item = &'a Self>) -> Result<(), String> {
        let own = |what: &str, name: &str| {
            Err(format!("the plugin `{}` registers {what} `{name}`, which is one of LaraNative's own", self.name))
        };
        if let Some(function) = self.functions.iter().find(|function| crate::is_own_function(function)) {
            return own("the function", function);
        }
        if let Some(event) = self.events.iter().find(|event| crate::is_own_event(event)) {
            return own("the event", event);
        }
        if let Some(component) = self.components.iter().find(|component| crate::is_own_component(component)) {
            return own("the component", component);
        }
        for other in others.into_iter().filter(|other| other.name != self.name) {
            let claimed = [
                ("the function", &self.functions, &other.functions),
                ("the event", &self.events, &other.events),
                ("the component", &self.components, &other.components),
            ];
            for (what, mine, theirs) in claimed {
                if let Some(name) = mine.iter().find(|name| theirs.contains(name)) {
                    return Err(format!(
                        "the plugin `{}` registers {what} `{name}`, which is the plugin `{}`'s",
                        self.name, other.name
                    ));
                }
            }
        }
        Ok(())
    }

    /// Whether it's one of the features every app has, LaraNative's own plugins aside.
    pub fn is_builtin(&self) -> bool {
        crate::feature(&self.name).is_some_and(|feature| matches!(feature.native, Native::Builtin))
    }
}

/// A node type: lowercase letters, digits and hyphens, starting with a letter.
fn is_component_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `Feature.Function`: letters and digits, a dot between.
fn is_function_name(name: &str) -> bool {
    let mut parts = name.split('.');
    let word = |part: Option<&str>| {
        part.is_some_and(|part| {
            part.starts_with(|c: char| c.is_ascii_uppercase()) && part.chars().all(|c| c.is_ascii_alphanumeric())
        })
    };
    word(parts.next()) && word(parts.next()) && parts.next().is_none()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::FEATURES;

    /// The repository's `plugins/`, where LaraNative's own are: none in a published crate.
    fn plugins() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins")
    }

    #[test]
    fn each_of_laranatives_plugins_is_its_manifest() {
        if !plugins().is_dir() {
            return;
        }
        for feature in FEATURES.iter().filter(|feature| feature.module().is_some()) {
            let dir = plugins().join(feature.name);
            let manifest = Manifest::read(&dir).unwrap_or_else(|error| panic!("{error}"));
            let catalog = Manifest::of(feature);
            // What the catalog doesn't hold, the manifest has: where its code is...
            assert_eq!(
                Manifest {
                    android: Android { application: String::new(), ..manifest.android.clone() },
                    ios: Ios { product: None, ..manifest.ios.clone() },
                    ..manifest.clone()
                },
                catalog,
                "plugins/{}/{FILE} and laranative-catalog disagree",
                feature.name
            );
            assert!(dir.join("android").is_dir(), "plugins/{} has no Android library", feature.name);
            assert_eq!(dir.join("ios/Package.swift").is_file(), manifest.ios.package.is_some(), "{}", feature.name);
            // Its Android class is where the bridge's order of plugins expects it...
            let services = std::fs::read_to_string(
                dir.join("android/src/main/resources/META-INF/services/com.laranative.bridge.NativePlugin"),
            )
            .unwrap();
            let classes: Vec<&str> =
                services.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).collect();
            assert_eq!(classes, [feature.android_class().unwrap()], "plugins/{}", feature.name);
            // ...and its crate is named after it.
            let cargo = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
            assert!(cargo.contains(&format!("name = \"{}\"", manifest.crate_name())), "{cargo}");
            assert!(cargo.contains(&format!("links = \"{}\"", manifest.crate_name())), "{cargo}");
        }
        // Each folder there is one of the catalog's...
        for entry in std::fs::read_dir(plugins()).unwrap().flatten().filter(|entry| entry.path().is_dir()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(
                crate::feature(&name).and_then(Feature::module).is_some(),
                "plugins/{name} isn't in laranative-catalog's FEATURES"
            );
        }
    }

    #[test]
    fn a_manifest_says_what_it_needs() {
        let manifest = Manifest::parse(
            r#"
name = "battery-saver"
summary = "Whether the phone is saving its battery"
functions = ["BatterySaver.Status"]
events = ["BatterySaver\\Changed"]

[android]
project = "android"
permissions = ["android.permission.WAKE_LOCK"]

[ios]
package = "ios"
product = "BatterySaver"

[ios.usage]
NSMotionUsageDescription = "Steps count."
"#,
        )
        .unwrap();
        assert_eq!(manifest.crate_name(), "laranative-plugin-battery-saver");
        assert_eq!(manifest.ios_entry(), "laranative_plugin_battery_saver");
        assert_eq!(manifest.events, ["BatterySaver\\Changed"]);
        assert_eq!(manifest.ios.usage["NSMotionUsageDescription"], "Steps count.");
        assert!(!manifest.is_builtin());
    }

    #[test]
    fn a_manifest_that_doesnt_hold_together_is_refused() {
        let refused = |text: &str| Manifest::parse(text).unwrap_err();
        assert!(refused("name = \"Battery\"\nsummary = \"\"").contains("lowercase"));
        assert!(refused("name = \"a\"\nsummary = \"\"\nfunctions = [\"status\"]").contains("function's name"));
        assert!(
            refused("name = \"a\"\nsummary = \"\"\n[android]\nproject = \"android\"\nlibrary = \"a:b:1\"")
                .contains("not both")
        );
        assert!(refused("name = \"a\"\nsummary = \"\"\n[ios]\npackage = \"ios\"").contains("product"));
        assert!(refused("name = \"a\"\nsummary = \"\"\ncolour = \"red\"").contains("colour"));
    }

    #[test]
    fn a_plugin_claims_only_what_no_one_else_has() {
        let plugin =
            |text: &str| Manifest::parse(&format!("name = \"battery-saver\"\nsummary = \"\"\n{text}")).unwrap();
        let mine = plugin(
            "functions = [\"BatterySaver.Status\"]\nevents = [\"BatterySaver\\\\Changed\"]\ncomponents = [\"gauge\"]",
        );
        assert_eq!(mine.check_claims([]), Ok(()));
        // LaraNative's own functions, events and nodes are its own...
        for text in [
            "functions = [\"Dialog.Toast\"]",
            "functions = [\"Scanner.Scan\"]",
            "functions = [\"View.Show\"]",
            "events = [\"LaraNative\\\\Notifications\\\\NotificationTapped\"]",
            "components = [\"map\"]",
            "components = [\"text\"]",
        ] {
            let error = plugin(text).check_claims([]).unwrap_err();
            assert!(error.contains("LaraNative's own"), "{text}: {error}");
        }
        // ...and another plugin's are that plugin's.
        let mut other = plugin("components = [\"gauge\"]");
        other.name = "dials".to_owned();
        let error = mine.check_claims([&other]).unwrap_err();
        assert!(error.contains("`gauge`, which is the plugin `dials`'s"), "{error}");
        // The plugin itself, already in the app, is no other.
        assert_eq!(mine.check_claims([&mine]), Ok(()));
        assert!(
            Manifest::parse("name = \"a\"\nsummary = \"\"\ncomponents = [\"Gauge\"]")
                .unwrap_err()
                .contains("component")
        );
    }

    #[test]
    fn the_catalogs_features_read_as_manifests() {
        let scanner = Manifest::of(crate::feature("scanner").unwrap());
        assert_eq!(scanner.android.project.as_deref(), Some("android"));
        assert_eq!(scanner.ios.package.as_deref(), Some("ios"));
        assert!(Manifest::of(crate::feature("maps").unwrap()).ios.package.is_none());
        assert!(Manifest::of(crate::feature("camera").unwrap()).is_builtin());
        assert_eq!(Manifest::of(crate::feature("push").unwrap()).requires, ["notifications"]);
    }
}
