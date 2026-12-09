//! The links that open the app: `laranative links add https://example.com`.
//!
//! A link to the app's website opens the app at the same path, instead of the browser, once the
//! website says the app may (Android's App Links, iOS's Universal Links). A link in the app's own
//! scheme, such as `myapp://waypoints/3`, opens it too, with no website, though any app can claim a
//! scheme.
//!
//! The links live in `native/tauri.conf.json`, under `plugins.deep-link.mobile`, from which Tauri's
//! deep-link plugin writes the Android intent filters and the iOS associated domains at build
//! time. Having any turns on what reads them: the plugin's crate, which Android builds only link
//! for apps that depend on it directly, and the runtime's `links` feature, which opens the app at
//! the link's path.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use toml_edit::DocumentMut;

use crate::Error;
use crate::events::{Event, Reporter};
use crate::plugins::{native_manifest, set_dependency_feature, set_mobile_dependency};
use crate::project::{Project, read_manifest};

const DEEP_LINK: &str = "tauri-plugin-deep-link";
const DEEP_LINK_VERSION: &str = "2.6";
const RUNTIME: &str = "laranative-runtime";

/// A link that opens the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// Links to a website, under `path` (`/` for all of it).
    Website { host: String, path: String },
    /// Links in the app's own URL scheme.
    Scheme(String),
}

impl Link {
    /// Read a link as `laranative links add` takes it: `https://example.com`, `example.com/open`,
    /// or `myapp://`.
    ///
    /// # Errors
    ///
    /// A message for people when it's neither.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let with_scheme = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
        let url = url::Url::parse(&with_scheme).map_err(|error| format!("`{text}` isn't a link: {error}"))?;
        match url.scheme() {
            "https" => {
                let host = url
                    .host_str()
                    .filter(|host| host.contains('.'))
                    .ok_or_else(|| format!("`{text}` needs a domain the app's website is at, such as example.com"))?;
                if url.port().is_some() || url.query().is_some() || !url.username().is_empty() {
                    return Err(format!("`{text}` should be a domain and a path, without a port or query"));
                }
                Ok(Self::Website { host: host.to_ascii_lowercase(), path: url.path().trim_end_matches('/').to_owned() })
            }
            "http" => Err(format!("`{text}`: phones only open https links in apps")),
            scheme => {
                if url.host_str().is_some_and(|host| !host.is_empty()) || !matches!(url.path(), "" | "/") {
                    return Err(format!("`{text}`: give the scheme alone, as `{scheme}://`"));
                }
                Ok(Self::Scheme(scheme.to_owned()))
            }
        }
    }

    fn from_config(entry: &Value) -> Option<Self> {
        let schemes: Vec<&str> = entry["scheme"].as_array()?.iter().filter_map(Value::as_str).collect();
        if schemes.contains(&"https") {
            let host = entry["host"].as_str()?.to_owned();
            let path = entry["pathPrefix"].as_array().and_then(|prefixes| prefixes.first()).and_then(Value::as_str);
            return Some(Self::Website { host, path: path.unwrap_or_default().to_owned() });
        }
        schemes.first().map(|scheme| Self::Scheme((*scheme).to_owned()))
    }

    fn to_config(&self) -> Value {
        match self {
            Self::Website { host, path } if path.is_empty() => {
                json!({ "scheme": ["https"], "host": host, "appLink": true })
            }
            Self::Website { host, path } => {
                json!({ "scheme": ["https"], "host": host, "pathPrefix": [path], "appLink": true })
            }
            Self::Scheme(scheme) => json!({ "scheme": [scheme], "appLink": false }),
        }
    }
}

impl std::fmt::Display for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Website { host, path } => write!(f, "https://{host}{path}"),
            Self::Scheme(scheme) => write!(f, "{scheme}://"),
        }
    }
}

/// The links that open the app.
///
/// # Errors
///
/// Returns an error when `native/tauri.conf.json` can't be read.
pub fn list(project: &Project) -> Result<Vec<Link>, Error> {
    let config = read_config(&config_path(project))?;
    Ok(entries(&config).iter().filter_map(Link::from_config).collect())
}

/// Let `links` open the app.
///
/// # Errors
///
/// Returns an error for something that isn't a link, when LaraNative isn't installed, or a file
/// can't be read or written.
pub fn add(project: &Project, links: &[String], reporter: &dyn Reporter) -> Result<Vec<Link>, Error> {
    change(project, links, true, reporter)
}

/// Stop `links` opening the app.
///
/// # Errors
///
/// As [`add`].
pub fn remove(project: &Project, links: &[String], reporter: &dyn Reporter) -> Result<Vec<Link>, Error> {
    change(project, links, false, reporter)
}

fn change(project: &Project, links: &[String], include: bool, reporter: &dyn Reporter) -> Result<Vec<Link>, Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    let changed =
        links.iter().map(|link| Link::parse(link)).collect::<Result<Vec<_>, _>>().map_err(Error::Toolchain)?;

    let path = config_path(project);
    let mut config = read_config(&path)?;
    let mut current: Vec<Link> = entries(&config).iter().filter_map(Link::from_config).collect();
    for link in &changed {
        current.retain(|existing| existing != link);
        if include {
            current.push(link.clone());
        }
    }
    set_entries(&mut config, &current);
    write(&path, &format!("{}\n", pretty(&config)))?;

    // The plugin's crate and the runtime's feature, while there are any...
    let manifest_path = native_manifest(project);
    let mut manifest: DocumentMut = read_manifest(&manifest_path)?;
    let any = !current.is_empty();
    set_mobile_dependency(&mut manifest, DEEP_LINK, DEEP_LINK_VERSION, any);
    // `tauri::generate_context!` writes the plugins' config as JSON, in the app's crate...
    if any && manifest["dependencies"].get("serde_json").is_none() {
        manifest["dependencies"]["serde_json"] = toml_edit::value("1");
    }
    if manifest["dependencies"].get(RUNTIME).is_some() {
        set_dependency_feature(&mut manifest, RUNTIME, "links", any);
    }
    write(&manifest_path, &manifest.to_string())?;

    reporter.report(Event::Updated {
        path,
        change: format!(
            "{} {}",
            if include { "opens the app for" } else { "no longer opens it for" },
            changed.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
        ),
    });
    Ok(current)
}

fn config_path(project: &Project) -> PathBuf {
    project.native_dir().join("tauri.conf.json")
}

fn read_config(path: &Path) -> Result<Value, Error> {
    let text = std::fs::read_to_string(path).map_err(|source| Error::Read { path: path.to_owned(), source })?;
    serde_json::from_str(&text)
        .map_err(|error| Error::Manifest { path: path.to_owned(), message: format!("not JSON: {error}") })
}

fn entries(config: &Value) -> Vec<Value> {
    config.pointer("/plugins/deep-link/mobile").and_then(Value::as_array).cloned().unwrap_or_default()
}

fn set_entries(config: &mut Value, links: &[Link]) {
    let Some(config) = config.as_object_mut() else { return };
    let plugins = config.entry("plugins").or_insert_with(|| Value::Object(Map::new()));
    let Some(plugins) = plugins.as_object_mut() else { return };
    if links.is_empty() {
        if let Some(deep_link) = plugins.get_mut("deep-link").and_then(Value::as_object_mut) {
            deep_link.remove("mobile");
            if deep_link.is_empty() {
                plugins.remove("deep-link");
            }
        }
        if plugins.is_empty() {
            config.remove("plugins");
        }
        return;
    }
    let deep_link = plugins.entry("deep-link").or_insert_with(|| Value::Object(Map::new()));
    if let Some(deep_link) = deep_link.as_object_mut() {
        deep_link.insert("mobile".to_owned(), Value::Array(links.iter().map(Link::to_config).collect()));
    }
}

/// JSON as `tauri.conf.json` is written, and as Vite+ formats it: four spaces, objects open, and
/// arrays of plain values on one line when they fit in 120 columns.
pub(crate) fn pretty(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, 0, 0);
    out
}

fn write_value(out: &mut String, value: &Value, indent: usize, column: usize) {
    let pad = |depth: usize| " ".repeat(depth);
    match value {
        Value::Object(map) if !map.is_empty() => {
            out.push_str("{\n");
            for (index, (key, item)) in map.iter().enumerate() {
                let key = Value::String(key.clone()).to_string();
                out.push_str(&format!("{}{key}: ", pad(indent + 4)));
                write_value(out, item, indent + 4, indent + 4 + key.len() + 2);
                out.push_str(if index + 1 < map.len() { ",\n" } else { "\n" });
            }
            out.push_str(&format!("{}}}", pad(indent)));
        }
        Value::Array(items) if !items.is_empty() => {
            let plain = items.iter().all(|item| !item.is_object() && !item.is_array());
            let inline = format!("[{}]", items.iter().map(Value::to_string).collect::<Vec<_>>().join(", "));
            // The comma after it counts too...
            if plain && column + inline.len() < 120 {
                out.push_str(&inline);
                return;
            }
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                out.push_str(&pad(indent + 4));
                write_value(out, item, indent + 4, indent + 4);
                out.push_str(if index + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&format!("{}]", pad(indent)));
        }
        other => out.push_str(&other.to_string()),
    }
}

fn write(path: &Path, text: &str) -> Result<(), Error> {
    std::fs::write(path, text).map_err(|source| Error::Write { path: path.to_owned(), source })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_websites_or_schemes() {
        let website = |host: &str, path: &str| Link::Website { host: host.into(), path: path.into() };
        assert_eq!(Link::parse("https://Example.com/").unwrap(), website("example.com", ""));
        assert_eq!(Link::parse("example.com/open/").unwrap(), website("example.com", "/open"));
        assert_eq!(Link::parse("waypoint://").unwrap(), Link::Scheme("waypoint".into()));
        assert!(Link::parse("http://example.com").unwrap_err().contains("https"));
        assert!(Link::parse("https://example.com:8443").is_err());
        assert!(Link::parse("https://localhost").is_err());
        assert!(Link::parse("waypoint://waypoints/3").is_err());
        assert_eq!(website("example.com", "/open").to_string(), "https://example.com/open");
    }

    fn app() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[lib]\nname = \"app\"\n[dependencies]\nlaravel-rust = \"0.1\"\n").unwrap();
        std::fs::create_dir_all(dir.path().join("native")).unwrap();
        std::fs::write(
            dir.path().join("native/Cargo.toml"),
            "[package]\nname = \"demo-native\"\nversion = \"0.1.0\"\n\n[dependencies]\nlaranative-runtime = { version = \"0.1\", features = [\"tauri\"] }\ntauri-plugin-laranative = \"0.1\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("native/tauri.conf.json"),
            "{\n    \"productName\": \"Demo\",\n    \"identifier\": \"com.example.demo\",\n    \"plugins\": {}\n}\n",
        )
        .unwrap();
        let project = Project::find(dir.path()).unwrap();
        (dir, project)
    }

    #[test]
    fn links_bring_the_plugin_and_go_with_the_last() {
        let (dir, project) = app();
        let ignore = crate::events::ignore();
        add(&project, &["example.com".into(), "demo://".into()], &ignore).unwrap();
        add(&project, &["https://example.com".into()], &ignore).unwrap();
        assert_eq!(
            list(&project).unwrap(),
            [Link::Scheme("demo".into()), Link::Website { host: "example.com".into(), path: String::new() }]
        );

        let config: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("native/tauri.conf.json")).unwrap()).unwrap();
        assert_eq!(config["identifier"], "com.example.demo");
        assert_eq!(
            config["plugins"]["deep-link"]["mobile"],
            json!([
                { "scheme": ["demo"], "appLink": false },
                { "scheme": ["https"], "host": "example.com", "appLink": true },
            ])
        );
        let manifest = std::fs::read_to_string(dir.path().join("native/Cargo.toml")).unwrap();
        assert!(manifest.contains(r#"features = ["links", "tauri"]"#), "{manifest}");
        assert!(manifest.contains(r#"tauri-plugin-deep-link = "2.6""#), "{manifest}");
        assert!(manifest.contains(r#"serde_json = "1""#), "{manifest}");

        remove(&project, &["demo://".into(), "example.com".into()], &ignore).unwrap();
        assert!(list(&project).unwrap().is_empty());
        let config = std::fs::read_to_string(dir.path().join("native/tauri.conf.json")).unwrap();
        assert!(!config.contains("deep-link") && !config.contains("plugins"), "{config}");
        let manifest = std::fs::read_to_string(dir.path().join("native/Cargo.toml")).unwrap();
        assert!(!manifest.contains("links") && !manifest.contains("deep-link"), "{manifest}");
    }
}
