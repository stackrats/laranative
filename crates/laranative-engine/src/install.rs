//! Adds LaraNative to a Laravel app: its phone app in `native/`, and LaraNative's API, which its
//! code calls: the `laranative` crate in a Laravel Rust app, `laranative.com/go` in a Laravel Go
//! app.

use std::path::{Component, Path, PathBuf};

use include_dir::{Dir, include_dir};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Value};

use crate::events::{Event, Reporter};
use crate::project::{Language, Project, read_manifest};
use crate::{Error, template};

static NATIVE: Dir = include_dir!("$CARGO_MANIFEST_DIR/templates/native");

/// A Laravel Go app's phone app: the Rust template's files, but these, which it has its own of.
static NATIVE_GO: Dir = include_dir!("$CARGO_MANIFEST_DIR/templates/native-go");
const GO_OWN: [&str; 4] = ["Cargo.toml.tmpl", "build.rs", "src/lib.rs.tmpl", "src/bin/dev.rs"];

/// A Laravel Go app's phone build: its `main` package, which builds the app as a library.
const GO_PHONE: &str = include_str!("../templates/go-phone/main.go");

/// Where the app gets the LaraNative crates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// From crates.io (and the Go module proxy for Go apps), at a version such as `0.1.0`
    /// (Rust crates use `major.minor`, while Go requires the full version).
    Registry { version: String },
    /// From a checkout of the LaraNative repository, while the crates aren't published.
    Path { repository: PathBuf },
}

/// Cargo's version requirement for `version`: `major.minor` (e.g., `"0.1.1"` becomes `"0.1"`),
/// keeping pre-release suffixes and already-short versions as written.
fn cargo_version(version: &str) -> &str {
    if version.contains('-') {
        return version;
    }
    match version.match_indices('.').nth(1) {
        Some((second_dot, _)) => &version[..second_dot],
        None => version,
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    /// The app's name on the phone, such as "Notes".
    pub name: String,
    /// The reverse-DNS app ID, such as `com.example.notes`. The stores make it permanent.
    pub identifier: String,
    pub source: Source,
}

/// What [`install`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub native_dir: PathBuf,
    /// The phone app's Cargo package, such as `notes-native`.
    pub native_package: String,
}

/// Add LaraNative to `project`.
///
/// # Errors
///
/// Returns an error when the app ID isn't valid, when `native/` already exists, or when a file
/// can't be read or written.
pub fn install(project: &Project, options: &Options, reporter: &dyn Reporter) -> Result<Installed, Error> {
    if project.language == Language::Go {
        return install_go(project, options, reporter);
    }
    validate_identifier(&options.identifier)?;
    let native_dir = project.native_dir();
    if native_dir.exists() {
        return Err(Error::AlreadyInstalled(native_dir));
    }

    let manifest = project.manifest();
    let mut doc = read_manifest(&manifest)?;
    let mut changes: Vec<String> = Vec::new();

    // Server-only features stay out of the phone app, which depends on the app without them...
    let phone_features = split_server_features(&mut doc, &manifest)?;
    if let Some(split) = &phone_features {
        changes.push(format!(
            "moved {} into a `server` feature, on by default, which the phone app leaves out",
            split.moved.join(", ")
        ));
    }

    reporter.report(Event::Step { title: format!("Writing the phone app into {}", native_dir.display()) });
    for path in template::write(
        &NATIVE,
        &native_dir,
        &values(project, options, &native_dir, phone_features.as_ref().map(|split| split.phone_defaults.as_slice())),
    )? {
        reporter.report(Event::Created { path });
    }

    reporter.report(Event::Step { title: "Adding LaraNative to the app".to_owned() });
    if add_laranative(&mut doc, &options.source, &project.dir) {
        changes.push("added the `laranative` dependency".to_owned());
    }
    if enable_feature(&mut doc, "laravel-rust", "database-sqlite", &manifest)? {
        changes.push(
            "enabled `laravel-rust`'s `database-sqlite` feature: the phone app keeps its data in SQLite".to_owned(),
        );
    }
    if project.workspace_root == project.dir && add_member(&mut doc, "native", &manifest)? {
        changes.push("made `native` a workspace member".to_owned());
    }
    if !changes.is_empty() {
        write_manifest(&manifest, &doc)?;
    }
    for change in changes {
        reporter.report(Event::Updated { path: manifest.clone(), change });
    }

    crate::config::add_to_env(project, &options.identifier, reporter)?;
    add_provider(project, reporter)?;
    join_workspace(project, reporter)?;
    leave_native_to_cargo(project, reporter)?;
    Ok(Installed { native_dir, native_package: project.native_package() })
}

/// What LaraNative's service provider is added as, to a Laravel Rust app's `src/app.rs`.
const PROVIDER: &str = "laranative::ServiceProvider";

/// Add LaraNative's service provider to the app, for its settings and the `laranative:*` commands in
/// the app's console, unless it has it. An app with providers of its own is told what to add.
fn add_provider(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let path = project.dir.join("src/app.rs");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
    match with_provider(&text) {
        Some(updated) => {
            std::fs::write(&path, updated).map_err(|source| Error::Write { path: path.clone(), source })?;
            reporter.report(Event::Updated {
                path,
                change: "added LaraNative's service provider: its settings, and the laranative:* commands".to_owned(),
            });
        }
        None if !text.contains(PROVIDER) => reporter.report(Event::Warning {
            message: format!(
                "add `providers.add({PROVIDER});` to the app's providers in src/app.rs, for LaraNative's settings and \
                 the laranative:* commands"
            ),
        }),
        None => {}
    }
    Ok(())
}

/// `app`, an app's `src/app.rs`, with LaraNative's provider after `Application::configure()`;
/// `None` when it has it, has providers of its own, or isn't configured that way.
fn with_provider(app: &str) -> Option<String> {
    if app.contains(PROVIDER) || app.contains(".with_providers(") {
        return None;
    }
    let at = app.find("Application::configure()")? + "Application::configure()".len();
    Some(format!(
        "{}\n        // LaraNative: its settings, and the laranative:* commands in the app's console...\n        \
         .with_providers(|providers| {{\n            providers.add({PROVIDER});\n        }}){}",
        &app[..at],
        &app[at..]
    ))
}

/// Keep the frontend's linter and formatter (Vite+) out of `native/`, the phone app's Rust, which
/// Cargo formats.
fn leave_native_to_cargo(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let path = project.dir.join("vite.config.ts");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
    let mut changed = String::with_capacity(text.len() + 32);
    let mut rest = text.as_str();
    while let Some(at) = rest.find("ignorePatterns: [") {
        let start = at + "ignorePatterns: [".len();
        let list = &rest[start..rest[start..].find(']').map_or(rest.len(), |end| start + end)];
        changed.push_str(&rest[..start]);
        if !list.contains("'native/**'") {
            changed.push_str("'native/**', ");
        }
        rest = &rest[start..];
    }
    changed.push_str(rest);
    if changed != text {
        std::fs::write(&path, changed).map_err(|source| Error::Write { path: path.clone(), source })?;
        reporter.report(Event::Updated { path, change: "Vite+ leaves `native/` to Cargo".to_owned() });
    }
    Ok(())
}

/// An app inside a larger workspace: its phone app joins that workspace, and so does a Laravel
/// Rust app itself, if it hasn't yet, such as one just made there (Cargo builds no package that's
/// below a workspace without being one of its members).
fn join_workspace(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    if project.workspace_root != project.dir {
        let root = project.workspace_root.join("Cargo.toml");
        let mut root_doc = read_manifest(&root)?;
        let mut members = Vec::new();
        if project.language == Language::Rust {
            members.push(relative_path(&project.workspace_root, &project.dir));
        }
        members.push(relative_path(&project.workspace_root, &project.native_dir()));
        let mut added = Vec::new();
        for member in members {
            if add_member(&mut root_doc, &member, &root)? {
                added.push(format!("`{member}`"));
            }
        }
        if !added.is_empty() {
            write_manifest(&root, &root_doc)?;
            reporter.report(Event::Updated {
                path: root,
                change: format!("made {} workspace members", added.join(" and ")),
            });
        }
    }
    Ok(())
}

/// Add LaraNative to a Laravel Go app: its phone app, which loads the app as a library; the phone
/// build's `main` package, `phone/main.go`; and LaraNative for Go in `go.mod`.
fn install_go(project: &Project, options: &Options, reporter: &dyn Reporter) -> Result<Installed, Error> {
    validate_identifier(&options.identifier)?;
    let native_dir = project.native_dir();
    if native_dir.exists() {
        return Err(Error::AlreadyInstalled(native_dir));
    }
    let go_mod = project.dir.join("go.mod");
    let module = project
        .go_module()
        .ok_or_else(|| Error::Manifest { path: go_mod.clone(), message: "it has no `module` line".to_owned() })?;

    reporter.report(Event::Step { title: format!("Writing the phone app into {}", native_dir.display()) });
    let values = go_values(project, options, &native_dir);
    let written = template::write_except(&NATIVE, &native_dir, &values, &GO_OWN)?;
    for path in written.into_iter().chain(template::write(&NATIVE_GO, &native_dir, &values)?) {
        reporter.report(Event::Created { path });
    }

    let phone = project.dir.join("phone/main.go");
    if !phone.exists() {
        let main = GO_PHONE.replace("\"app/bootstrap\"", &format!("\"{module}/bootstrap\""));
        std::fs::create_dir_all(project.dir.join("phone"))
            .map_err(|source| Error::Write { path: project.dir.join("phone"), source })?;
        std::fs::write(&phone, main).map_err(|source| Error::Write { path: phone.clone(), source })?;
        reporter.report(Event::Created { path: phone });
    }

    reporter.report(Event::Step { title: "Adding LaraNative for Go to the app".to_owned() });
    require_laranative_go(project, &options.source, reporter)?;
    crate::config::add_to_env(project, &options.identifier, reporter)?;
    join_workspace(project, reporter)?;
    leave_native_to_cargo(project, reporter)?;
    Ok(Installed { native_dir, native_package: project.native_package() })
}

fn go_requirement(app_dir: &Path, source: &Source) -> (String, Option<PathBuf>) {
    match source {
        Source::Registry { version } => {
            let version = if version.matches('.').count() == 1 { format!("{version}.0") } else { version.clone() };
            (format!("\nrequire laranative.com/go v{version}\n"), None)
        }
        Source::Path { repository } => {
            let go = repository.join("go");
            let replace = relative_path(app_dir, &go);
            (format!("\nrequire laranative.com/go v0.0.0\n\nreplace laranative.com/go => {replace}\n"), Some(go))
        }
    }
}

/// Require `laranative.com/go` in the app's `go.mod`: a checkout's, while it isn't published, or
/// the published version. Then `go mod tidy`, when there's Go to run it.
fn require_laranative_go(project: &Project, source: &Source, reporter: &dyn Reporter) -> Result<(), Error> {
    let path = project.dir.join("go.mod");
    let text = std::fs::read_to_string(&path).map_err(|source| Error::Read { path: path.clone(), source })?;
    if text.contains("laranative.com/go") {
        return Ok(());
    }
    let (addition, checkout) = go_requirement(&project.dir, source);
    std::fs::write(&path, format!("{}\n{addition}", text.trim_end()))
        .map_err(|source| Error::Write { path: path.clone(), source })?;
    reporter.report(Event::Updated {
        path: path.clone(),
        change: "requires LaraNative for Go, `laranative.com/go`".to_owned(),
    });

    // `go mod tidy` adds what LaraNative for Go brings to go.sum. A checkout that isn't there, as in
    // tests, has nothing to add...
    if checkout.is_some_and(|go| !go.is_dir()) {
        return Ok(());
    }
    match crate::toolchain::go() {
        Some(go) => crate::process::run(&go.to_string_lossy(), &["mod", "tidy"], &project.dir, &[], reporter),
        None => {
            reporter.report(Event::Warning {
                message: "there's no Go to run `go mod tidy` with: run it once Go is installed (https://go.dev/dl)"
                    .to_owned(),
            });
            Ok(())
        }
    }
}

fn go_values(project: &Project, options: &Options, native_dir: &Path) -> Vec<(&'static str, String)> {
    let mut values = values(project, options, native_dir, None);
    values.retain(|(name, _)| !matches!(*name, "runtime_dependency" | "app_dependency"));
    let features = "default-features = false, features = [\"tauri\", \"library\"]";
    let runtime = match &options.source {
        Source::Registry { version } => {
            let version = cargo_version(version);
            format!("laranative-runtime = {{ version = \"{version}\", {features} }}")
        }
        Source::Path { repository } => format!(
            "laranative-runtime = {{ path = \"{}\", {features} }}",
            relative_path(native_dir, &repository.join("crates/laranative-runtime"))
        ),
    };
    // A Laravel Go app has no Cargo.toml: its phone app is a workspace of its own, unless the app
    // is in a larger one, which it joins...
    let workspace = if project.workspace_root == project.dir {
        "\n# A workspace of its own: the Laravel Go app has no Cargo.toml.\n[workspace]\n".to_owned()
    } else {
        String::new()
    };
    values.extend([("runtime_dependency", runtime), ("workspace", workspace)]);
    values
}

/// Check `identifier` is a reverse-DNS name Android and iOS both accept, such as
/// `com.example.notes`.
///
/// # Errors
///
/// Returns [`Error::InvalidIdentifier`] with the reason.
/// Give an app installed before its template had them the files that keep its phone builds quick,
/// writing only what's missing: a `capabilities` folder, which Tauri's build watches (Cargo
/// rebuilds the app's library on every build while it's missing), and `.cargo/config.toml`, which
/// optimizes the libraries the app uses in its debug builds for phones.
///
/// # Errors
///
/// Returns an error when a file can't be written.
pub fn add_missing_build_files(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let native = project.native_dir();
    let missing = [
        (!native.join("capabilities").is_dir()).then_some("capabilities/README.md"),
        (!native.join(".cargo/config.toml").exists()).then_some(".cargo/config.toml"),
    ];
    for name in missing.into_iter().flatten() {
        let Some(file) = NATIVE.get_file(name) else { continue };
        let path = native.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| Error::Write { path: parent.to_owned(), source })?;
        }
        std::fs::write(&path, file.contents()).map_err(|source| Error::Write { path: path.clone(), source })?;
        reporter.report(Event::Created { path });
    }
    Ok(())
}

pub fn validate_identifier(identifier: &str) -> Result<(), Error> {
    let invalid = |reason| Err(Error::InvalidIdentifier { identifier: identifier.to_owned(), reason });

    let segments: Vec<&str> = identifier.split('.').collect();
    if segments.len() < 2 {
        return invalid("it needs at least two parts, as in `com.example.notes`");
    }
    for segment in segments {
        let mut chars = segment.chars();
        if !chars.next().is_some_and(|first| first.is_ascii_lowercase()) {
            return invalid("each part must start with a lowercase letter");
        }
        if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) {
            return invalid("use only lowercase letters and digits: iOS takes no underscores, and Android no hyphens");
        }
        if JAVA_KEYWORDS.contains(&segment) {
            return invalid("a part is a Java keyword, which Android can't use in a package name");
        }
    }
    Ok(())
}

const JAVA_KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "false",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "null",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "true",
    "try",
    "void",
    "volatile",
    "while",
];

fn values(
    project: &Project,
    options: &Options,
    native_dir: &Path,
    phone_features: Option<&[String]>,
) -> Vec<(&'static str, String)> {
    // The name lands in TOML, JSON and Rust strings, so keep it to characters none of them escape...
    let name: String = options.name.chars().filter(|c| !matches!(c, '"' | '\\') && !c.is_control()).collect();

    let (runtime, plugin, build) = match &options.source {
        Source::Registry { version } => {
            let version = cargo_version(version);
            (
                format!("laranative-runtime = {{ version = \"{version}\", features = [\"tauri\"] }}"),
                format!("tauri-plugin-laranative = \"{version}\""),
                format!("laranative-build = \"{version}\""),
            )
        }
        Source::Path { repository } => (
            format!(
                "laranative-runtime = {{ path = \"{}\", features = [\"tauri\"] }}",
                relative_path(native_dir, &repository.join("crates/laranative-runtime"))
            ),
            format!(
                "tauri-plugin-laranative = {{ path = \"{}\" }}",
                relative_path(native_dir, &repository.join("crates/tauri-plugin-laranative"))
            ),
            format!(
                "laranative-build = {{ path = \"{}\" }}",
                relative_path(native_dir, &repository.join("crates/laranative-build"))
            ),
        ),
    };

    // An app with no web frontend starts on its first route's native screen, and can build with
    // no WebView at all (`--native-only`); one with a frontend opens its pages in the WebView...
    let native = !project.dir.join("package.json").is_file();
    let (start, native_only) = if native {
        (
            "    start: \"/\",\n    native_only: true,\n".to_owned(),
            "# `--native-only`: no WebView: the views, for screen templates, and public's files without the frontend's build.\nnative-only = []\n".to_owned(),
        )
    } else {
        (String::new(), String::new())
    };

    vec![
        ("product_name", name),
        ("start", start),
        ("native_only_feature", native_only),
        ("identifier", options.identifier.clone()),
        ("version", project.version.clone()),
        ("native_package", project.native_package()),
        ("native_lib", format!("{}_native_lib", project.package.replace('-', "_"))),
        ("app_dependency", app_dependency(&project.package, phone_features)),
        ("runtime_dependency", runtime),
        ("plugin_dependency", plugin),
        ("build_dependency", build),
    ]
}

fn add_laranative(doc: &mut DocumentMut, source: &Source, app_dir: &Path) -> bool {
    let Some(dependencies) = doc.get_mut("dependencies").and_then(Item::as_table_like_mut) else { return false };
    if dependencies.contains_key("laranative") {
        return false;
    }

    let dependency = match source {
        Source::Registry { version } => Value::from(cargo_version(version)),
        Source::Path { repository } => {
            let mut table = InlineTable::new();
            table.insert("path", Value::from(relative_path(app_dir, &repository.join("crates/laranative"))));
            Value::InlineTable(table)
        }
    };
    dependencies.insert("laranative", Item::Value(dependency));
    true
}

/// Laravel Rust's features that only a server uses: other databases, Redis, Amazon's queues
/// and mail, telemetry, Reverb. A phone app built with them is tens of megabytes larger.
const SERVER_FEATURES: &[&str] =
    &["database-mysql", "database-postgres", "redis", "sqs", "ses", "opentelemetry", "reverb"];

/// What [`split_server_features`] moved.
struct ServerSplit {
    /// Laravel Rust's features now behind the app's `server` feature.
    moved: Vec<String>,
    /// The app's other default features, which the phone app keeps.
    phone_defaults: Vec<String>,
}

/// Move `laravel-rust`'s server-only features into the app's own `server` feature, on by default,
/// so `cargo run` on a server keeps them and the phone app, which depends on the app without its
/// default features, leaves them out. `None` when there was nothing to move.
fn split_server_features(doc: &mut DocumentMut, manifest: &Path) -> Result<Option<ServerSplit>, Error> {
    let unexpected = |message: &str| Error::Manifest { path: manifest.to_owned(), message: message.to_owned() };
    let Some(features) = doc
        .get_mut("dependencies")
        .and_then(Item::as_table_like_mut)
        .and_then(|dependencies| dependencies.get_mut("laravel-rust"))
        .and_then(Item::as_table_like_mut)
        .and_then(|laravel| laravel.get_mut("features"))
        .and_then(Item::as_array_mut)
    else {
        return Ok(None);
    };

    let moved: Vec<String> = features
        .iter()
        .filter_map(Value::as_str)
        .filter(|feature| SERVER_FEATURES.contains(feature))
        .map(str::to_owned)
        .collect();
    if moved.is_empty() {
        return Ok(None);
    }
    features.retain(|feature| feature.as_str().is_none_or(|feature| !SERVER_FEATURES.contains(&feature)));

    if doc.get("features").is_none() {
        doc["features"] = toml_edit::table();
    }
    let table = doc["features"].as_table_like_mut().ok_or_else(|| unexpected("`features` isn't a table"))?;
    let defaults: Vec<String> = table
        .get("default")
        .and_then(Item::as_array)
        .map(|defaults| {
            defaults
                .iter()
                .filter_map(Value::as_str)
                .filter(|feature| *feature != "server")
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut default = Array::from_iter(defaults.iter().map(String::as_str));
    default.push("server");
    table.insert("default", Item::Value(Value::Array(default)));
    table.insert(
        "server",
        Item::Value(Value::Array(Array::from_iter(moved.iter().map(|feature| format!("laravel-rust/{feature}"))))),
    );
    Ok(Some(ServerSplit { moved, phone_defaults: defaults }))
}

/// The phone app's dependency on the app: without its `server` feature, when it has one.
fn app_dependency(package: &str, phone_features: Option<&[String]>) -> String {
    match phone_features {
        None => format!("{package} = {{ path = \"..\" }}"),
        Some([]) => format!(
            "# Not the app's `server` feature: phones need no other databases, Redis or SQS.\n{package} = {{ path = \"..\", default-features = false }}"
        ),
        Some(features) => format!(
            "# Not the app's `server` feature: phones need no other databases, Redis or SQS.\n{package} = {{ path = \"..\", default-features = false, features = [{}] }}",
            features.iter().map(|feature| format!("\"{feature}\"")).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// Turn on `feature` of the dependency `name`, however the dependency is written.
fn enable_feature(doc: &mut DocumentMut, name: &str, feature: &str, manifest: &Path) -> Result<bool, Error> {
    let unexpected = |message: String| Error::Manifest { path: manifest.to_owned(), message };

    let dependency = doc
        .get_mut("dependencies")
        .and_then(Item::as_table_like_mut)
        .and_then(|dependencies| dependencies.get_mut(name))
        .ok_or_else(|| unexpected(format!("no `{name}` dependency")))?;

    // `name = "0.1"` becomes `name = { version = "0.1", features = [..] }`...
    if let Some(version) = dependency.as_str().map(str::to_owned) {
        let mut table = InlineTable::new();
        table.insert("version", Value::from(version));
        table.insert("features", Value::Array(Array::from_iter([feature])));
        *dependency = Item::Value(Value::InlineTable(table));
        return Ok(true);
    }

    let table =
        dependency.as_table_like_mut().ok_or_else(|| unexpected(format!("`{name}` isn't a version or a table")))?;
    match table.get_mut("features") {
        Some(features) => {
            let features =
                features.as_array_mut().ok_or_else(|| unexpected(format!("`{name}`'s features aren't a list")))?;
            if features.iter().any(|existing| existing.as_str() == Some(feature)) {
                return Ok(false);
            }
            features.push(feature);
        }
        None => {
            table.insert("features", Item::Value(Value::Array(Array::from_iter([feature]))));
        }
    }
    Ok(true)
}

/// Whether the workspace member `pattern` is `member`, or a glob such as `examples/*` that has it.
fn covers(pattern: &str, member: &str) -> bool {
    let pattern = pattern.trim_end_matches('/');
    pattern == member
        || pattern
            .strip_suffix("/*")
            .is_some_and(|parent| member.rsplit_once('/').is_some_and(|(directory, _)| directory == parent))
}

fn add_member(doc: &mut DocumentMut, member: &str, manifest: &Path) -> Result<bool, Error> {
    if doc.get("workspace").is_none() {
        doc["workspace"] = toml_edit::table();
    }
    let workspace = doc["workspace"].as_table_like_mut().ok_or_else(|| Error::Manifest {
        path: manifest.to_owned(),
        message: "`workspace` isn't a table".to_owned(),
    })?;

    match workspace.get_mut("members").and_then(Item::as_array_mut) {
        Some(members)
            if members.iter().any(|existing| existing.as_str().is_some_and(|existing| covers(existing, member))) =>
        {
            Ok(false)
        }
        Some(members) => {
            // A list written one member per line gets the new one on its own line too...
            let multiline = members.iter().any(|existing| {
                existing.decor().prefix().and_then(|prefix| prefix.as_str()).is_some_and(|prefix| prefix.contains('\n'))
            });
            if multiline {
                members.push_formatted(Value::from(member).decorated("\n    ", ""));
                members.set_trailing_comma(true);
                members.set_trailing("\n");
            } else {
                members.push(member);
            }
            Ok(true)
        }
        None => {
            workspace.insert("members", Item::Value(Value::Array(Array::from_iter([member]))));
            Ok(true)
        }
    }
}

fn write_manifest(path: &Path, doc: &DocumentMut) -> Result<(), Error> {
    std::fs::write(path, doc.to_string()).map_err(|source| Error::Write { path: path.to_owned(), source })
}

/// [`relative`] for two paths on this machine, after resolving symbolic links in both, so they
/// compare as the same places: the app's directory is resolved when it's found, and on macOS the
/// temporary folder, `/var`, is a link to `/private/var`.
pub(crate) fn relative_path(from: &Path, to: &Path) -> String {
    relative(&resolved(from), &resolved(to))
}

/// `path` with symbolic links resolved as far as it exists; the rest, not made yet, as it is.
pub(crate) fn resolved(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            return rest.iter().rev().fold(plain(real), |path, part| path.join(part));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return path.to_owned(),
        }
    }
}

/// Windows resolves `C:\…` to `\\?\C:\…`, which Cargo manifests don't want: the plain form of it.
fn plain(path: PathBuf) -> PathBuf {
    if cfg!(windows)
        && let Some(rest) = path.to_str().and_then(|text| text.strip_prefix(r"\\?\"))
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return PathBuf::from(rest);
    }
    path
}

/// `to` as a path from the directory `from`, with forward slashes, as Cargo manifests write them.
/// Paths that share nothing but the filesystem root stay absolute: `../../../home/…` helps nobody.
fn relative(from: &Path, to: &Path) -> String {
    let from: Vec<Component<'_>> = from.components().collect();
    let to: Vec<Component<'_>> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if common <= 1
        && from.len() > 1
        && to.first().is_some_and(|first| matches!(first, Component::RootDir | Component::Prefix(_)))
    {
        let path: PathBuf = to.iter().collect();
        return path.to_string_lossy().replace('\\', "/");
    }

    let parts: Vec<String> = std::iter::repeat_n("..".to_owned(), from.len() - common)
        .chain(to[common..].iter().map(|part| part.as_os_str().to_string_lossy().into_owned()))
        .collect();
    if parts.is_empty() { ".".to_owned() } else { parts.join("/") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_provider_goes_after_configure_once() {
        let app = "pub fn configure() -> ApplicationBuilder {\n    Application::configure()\n        .with_routing(|routing, _| {})\n}\n";
        let added = with_provider(app).unwrap();
        assert!(
            added.contains(
                "Application::configure()\n        // LaraNative: its settings, and the laranative:* commands in the app's console...\n        .with_providers(|providers| {\n            providers.add(laranative::ServiceProvider);\n        })\n        .with_routing("
            ),
            "{added}"
        );
        assert_eq!(with_provider(&added), None);
        assert_eq!(with_provider("Application::configure().with_providers(|providers| {})"), None);
    }
    use crate::events;

    const APP: &str = r#"[package]
name = "demo"
version = "0.2.0"
edition = "2024"

[lib]
name = "app"

[dependencies]
laravel-rust = { version = "0.4", features = ["database-postgres", "redis"] }
serde = "1"
"#;

    fn app(dir: &Path, manifest: &str) -> Project {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), manifest).unwrap();
        std::fs::write(dir.join(".env.example"), "APP_NAME=Laravel\n").unwrap();
        Project::find(dir).unwrap()
    }

    fn options(source: Source) -> Options {
        Options { name: "Demo \"App\"".to_owned(), identifier: "com.example.demo".to_owned(), source }
    }

    #[test]
    fn an_app_with_web_pages_opens_them_in_the_webview() {
        let dir = tempfile::tempdir().unwrap();
        let project = app(dir.path(), APP);
        std::fs::write(dir.path().join("package.json"), "{}").unwrap();
        install(&project, &options(Source::Registry { version: "0.1".to_owned() }), &events::ignore()).unwrap();

        let lib = std::fs::read_to_string(project.native_dir().join("src/lib.rs")).unwrap();
        assert!(lib.contains("    framework: app::configure(),\n}"), "{lib}");
        assert!(!lib.contains("start:") && !lib.contains("native_only"), "{lib}");
        let native = std::fs::read_to_string(project.native_dir().join("Cargo.toml")).unwrap();
        assert!(!native.contains("native-only"), "{native}");
    }

    #[test]
    fn installs_into_a_standalone_app() {
        let dir = tempfile::tempdir().unwrap();
        let project = app(dir.path(), APP);
        assert_eq!(project.app_name(), None);

        let installed =
            install(&project, &options(Source::Registry { version: "0.1".to_owned() }), &events::ignore()).unwrap();
        assert_eq!(installed.native_package, "demo-native");

        let native = std::fs::read_to_string(project.native_dir().join("Cargo.toml")).unwrap();
        assert!(native.contains("name = \"demo-native\""), "{native}");
        assert!(native.contains("name = \"demo_native_lib\""), "{native}");
        // The phone app leaves out the server's features: PostgreSQL and Redis here...
        assert!(native.contains("demo = { path = \"..\", default-features = false }"), "{native}");
        assert!(native.contains("laranative-runtime = { version = \"0.1\", features = [\"tauri\"] }"), "{native}");
        assert!(native.contains("version = \"0.2.0\""), "{native}");

        let manifest = std::fs::read_to_string(project.manifest()).unwrap();
        assert!(
            manifest.contains(r#"laravel-rust = { version = "0.4", features = ["database-sqlite"] }"#),
            "{manifest}"
        );
        assert!(
            manifest.contains(r#"default = ["server"]"#)
                && manifest.contains(r#"server = ["laravel-rust/database-postgres", "laravel-rust/redis"]"#),
            "{manifest}"
        );

        // With no web frontend, it starts on `/`'s native screen, and can build with no WebView...
        let lib = std::fs::read_to_string(project.native_dir().join("src/lib.rs")).unwrap();
        assert!(
            lib.contains("    framework: app::configure(),\n    start: \"/\",\n    native_only: true,\n}"),
            "{lib}"
        );
        assert!(native.contains("\nnative-only = []\n"), "{native}");

        let config = std::fs::read_to_string(project.native_dir().join("tauri.conf.json")).unwrap();
        assert!(config.contains("\"identifier\": \"com.example.demo\""), "{config}");
        assert!(config.contains("\"productName\": \"Demo App\""), "{config}");
        assert!(project.native_dir().join(".gitignore").is_file());
        assert!(project.native_dir().join("icons/icon.png").is_file());
        // ...and what keeps its phone builds quick, from the template's hidden folder too...
        assert!(project.native_dir().join("capabilities/README.md").is_file());
        let cargo = std::fs::read_to_string(project.native_dir().join(".cargo/config.toml")).unwrap();
        assert!(cargo.contains("[profile.dev.package.\"*\"]\nopt-level = 1"), "{cargo}");
        assert!(project.native_dir().join("src/main.rs").is_file());

        let manifest = std::fs::read_to_string(project.manifest()).unwrap();
        assert!(manifest.contains("laranative = \"0.1\""), "{manifest}");
        assert!(manifest.contains("[workspace]\nmembers = [\"native\"]"), "{manifest}");
        assert!(manifest.contains("serde = \"1\""), "the rest of the manifest is kept: {manifest}");

        let again = install(&project, &options(Source::Registry { version: "0.1".to_owned() }), &events::ignore());
        assert!(matches!(again, Err(Error::AlreadyInstalled(_))));
    }

    #[test]
    fn an_app_in_a_larger_workspace_joins_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[workspace]\nmembers = [\"apps/demo\"]\n").unwrap();
        let project = app(
            &dir.path().join("apps/demo"),
            &APP.replace(
                r#"laravel-rust = { version = "0.4", features = ["database-postgres", "redis"] }"#,
                "laravel-rust.workspace = true",
            ),
        );
        let repository = dir.path().join("laranative");

        install(&project, &options(Source::Path { repository: repository.clone() }), &events::ignore()).unwrap();

        let root = std::fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
        assert!(root.contains(r#"members = ["apps/demo", "apps/demo/native"]"#), "{root}");
        let manifest = std::fs::read_to_string(project.manifest()).unwrap();
        assert!(!manifest.contains("[workspace]"), "{manifest}");
        assert!(manifest.contains(r#"laranative = { path = "../../laranative/crates/laranative" }"#), "{manifest}");
        assert!(manifest.contains("database-sqlite"), "{manifest}");
        let native = std::fs::read_to_string(project.native_dir().join("Cargo.toml")).unwrap();
        assert!(native.contains(r#"path = "../../../laranative/crates/laranative-runtime""#), "{native}");
    }

    #[test]
    fn a_new_app_in_a_larger_workspace_joins_it_too() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[workspace]\nmembers = [\"crates/*\"]\n").unwrap();
        let project = app(&dir.path().join("examples/demo"), APP);

        install(&project, &options(Source::Path { repository: dir.path().join("laranative") }), &events::ignore())
            .unwrap();

        let root = std::fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
        assert!(root.contains(r#"members = ["crates/*", "examples/demo", "examples/demo/native"]"#), "{root}");
        assert!(covers("examples/*", "examples/demo") && !covers("examples/*", "examples/demo/native"));
    }

    #[test]
    fn vite_plus_leaves_native_to_cargo_once() {
        let dir = tempfile::tempdir().unwrap();
        let config = "lint: {\n    ignorePatterns: ['public/**', 'storage/**'],\n},\nfmt: {\n    ignorePatterns: ['**/*.md'],\n},\n";
        std::fs::write(dir.path().join("vite.config.ts"), config).unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[lib]\nname = \"app\"\n[dependencies]\nlaravel-rust = \"0.4\"\n").unwrap();
        let project = Project::find(dir.path()).unwrap();

        leave_native_to_cargo(&project, &crate::events::ignore()).unwrap();
        leave_native_to_cargo(&project, &crate::events::ignore()).unwrap();

        let written = std::fs::read_to_string(dir.path().join("vite.config.ts")).unwrap();
        assert_eq!(written, config.replace("ignorePatterns: [", "ignorePatterns: ['native/**', "), "{written}");
    }

    #[test]
    fn installs_into_a_laravel_go_app() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("hello");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("go.mod"), "module example.com/hello\n\ngo 1.27\n\nrequire go.laravel.com v0.4.0\n")
            .unwrap();
        std::fs::create_dir_all(app.join("bootstrap")).unwrap();
        let project = Project::find(&app.join("bootstrap")).unwrap();
        assert_eq!(project.language, Language::Go);
        assert_eq!((project.package.as_str(), project.native_package().as_str()), ("hello", "hello-native"));

        let checkout = dir.path().join("laranative");
        install(&project, &options(Source::Path { repository: checkout }), &events::ignore()).unwrap();

        let cargo = std::fs::read_to_string(project.native_dir().join("Cargo.toml")).unwrap();
        assert!(cargo.contains(r#"laranative-runtime = { path = "../../laranative/crates/laranative-runtime", default-features = false, features = ["tauri", "library"] }"#), "{cargo}");
        assert!(
            cargo.contains(r#"laranative-build = { path = "../../laranative/crates/laranative-build" }"#),
            "{cargo}"
        );
        assert!(cargo.contains("\n[workspace]\n"), "its own workspace: {cargo}");
        assert!(!cargo.contains("{{"), "{cargo}");
        let library = std::fs::read_to_string(project.native_dir().join("src/lib.rs")).unwrap();
        assert!(library.contains("laranative_runtime::app! {"), "{library}");
        assert!(library.contains("laranative_runtime::built_library!()"), "{library}");
        assert!(
            std::fs::read_to_string(project.native_dir().join("build.rs"))
                .unwrap()
                .contains("laranative_build::go_app()")
        );
        assert!(
            std::fs::read_to_string(project.native_dir().join("src/bin/dev.rs")).unwrap().contains("built_library!()")
        );
        // ...with the Rust template's shared files...
        for shared in
            ["tauri.conf.json", "capabilities/README.md", ".cargo/config.toml", "src/main.rs", "icons/icon.png"]
        {
            assert!(project.native_dir().join(shared).is_file(), "{shared}");
        }

        let phone = std::fs::read_to_string(app.join("phone/main.go")).unwrap();
        assert!(phone.contains(r#""example.com/hello/bootstrap""#), "{phone}");
        let go_mod = std::fs::read_to_string(app.join("go.mod")).unwrap();
        assert!(go_mod.contains("require laranative.com/go v0.0.0"), "{go_mod}");
        assert!(go_mod.contains("replace laranative.com/go => ../laranative/go"), "{go_mod}");

        let again = install(&project, &options(Source::Registry { version: "0.1".to_owned() }), &events::ignore());
        assert!(matches!(again, Err(Error::AlreadyInstalled(_))));
    }

    #[test]
    fn registry_install_keeps_go_patch_version_and_uses_major_minor_for_cargo() {
        assert_eq!(cargo_version("0.1.1"), "0.1");
        assert_eq!(cargo_version("0.1"), "0.1");
        assert_eq!(cargo_version("0.1.0-alpha.1"), "0.1.0-alpha.1");

        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("hello");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::write(
            app_dir.join("go.mod"),
            "module example.com/hello\n\ngo 1.27\n\nrequire go.laravel.com v0.4.0\n",
        )
        .unwrap();
        let project = Project::find(&app_dir).unwrap();
        let source = Source::Registry { version: "0.1.1".to_owned() };
        // `go_values` writes Cargo deps at major.minor...
        let values = go_values(&project, &options(source.clone()), &project.native_dir());
        let runtime = values.iter().find(|(k, _)| *k == "runtime_dependency").map(|(_, v)| v.as_str()).unwrap();
        let build = values.iter().find(|(k, _)| *k == "build_dependency").map(|(_, v)| v.as_str()).unwrap();
        assert!(runtime.contains("version = \"0.1\""), "{runtime}");
        assert_eq!(build, "laranative-build = \"0.1\"");
        // ...while `go.mod` gets the exact patch version (v0.1.1).
        let (addition, checkout) = go_requirement(&project.dir, &source);
        assert_eq!(addition, "\nrequire laranative.com/go v0.1.1\n");
        assert!(checkout.is_none());
        let (short, _) = go_requirement(&project.dir, &Source::Registry { version: "0.1".to_owned() });
        assert_eq!(short, "\nrequire laranative.com/go v0.1.0\n");
    }

    #[test]
    fn an_older_app_gets_the_build_files_it_lacks_and_keeps_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let project = app(dir.path(), APP);
        install(&project, &options(Source::Registry { version: "0.1".to_owned() }), &events::ignore()).unwrap();
        std::fs::remove_dir_all(project.native_dir().join("capabilities")).unwrap();
        std::fs::write(project.native_dir().join(".cargo/config.toml"), "# the app's own\n").unwrap();

        add_missing_build_files(&project, &events::ignore()).unwrap();
        assert!(project.native_dir().join("capabilities/README.md").is_file());
        assert_eq!(
            std::fs::read_to_string(project.native_dir().join(".cargo/config.toml")).unwrap(),
            "# the app's own\n"
        );

        std::fs::remove_dir_all(project.native_dir().join(".cargo")).unwrap();
        add_missing_build_files(&project, &events::ignore()).unwrap();
        assert!(
            std::fs::read_to_string(project.native_dir().join(".cargo/config.toml")).unwrap().contains("opt-level = 1")
        );
    }

    #[test]
    fn app_ids_are_checked_before_anything_is_written() {
        for (identifier, reason) in [
            ("notes", "at least two parts"),
            ("com.Example.notes", "lowercase letter"),
            ("com.example.my-notes", "no hyphens"),
            ("com.example.my_notes", "no underscores"),
            ("com.example.native", "Java keyword"),
        ] {
            let error = validate_identifier(identifier).unwrap_err().to_string();
            assert!(error.contains(reason), "{identifier}: {error}");
        }
        assert!(validate_identifier("com.laranative.notes2").is_ok());
    }

    #[test]
    fn relative_paths_are_written_as_cargo_expects() {
        assert_eq!(relative(Path::new("/a/b/native"), Path::new("/a/x/crates/y")), "../../x/crates/y");
        assert_eq!(relative(Path::new("/a"), Path::new("/a")), ".");
        assert_eq!(
            relative(Path::new("/tmp/app/native"), Path::new("/home/me/laranative/crates/y")),
            "/home/me/laranative/crates/y"
        );
    }

    /// As on macOS, where the app's directory comes resolved, through `/private/var`, and the
    /// LaraNative checkout as given, through the `/var` link to it.
    #[cfg(unix)]
    #[test]
    fn paths_through_a_symbolic_link_are_still_relative() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir_all(real.join("app/native")).unwrap();
        std::os::unix::fs::symlink(&real, dir.path().join("link")).unwrap();

        let app = real.join("app/native").canonicalize().unwrap();
        let checkout = dir.path().join("link/laranative");
        assert_eq!(relative_path(&app, &checkout.join("crates/y")), "../../laranative/crates/y");
    }
}
