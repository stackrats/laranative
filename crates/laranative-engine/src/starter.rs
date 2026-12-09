//! The starter kit, `laranative new --starter`: a new app ready to build on, on native screens with
//! a tab bar (Tasks and Account), its tasks kept in the phone's SQLite and in step with the app's
//! own server once the phone signs in to it (`laranative::account`, `laranative::tables`, or
//! Laravel Go's `account` and `tables`), the server's side in the same app, and tests of each.
//! It's written over the skeleton once LaraNative's installed, from `templates/starter/rust` or
//! `templates/starter/go`, in place of the welcome screen.

use std::path::Path;

use include_dir::{Dir, DirEntry, include_dir};
use toml_edit::{Array, Item, Value};

use crate::Error;
use crate::events::{Event, Reporter};
use crate::project::Language;

static RUST: Dir = include_dir!("$CARGO_MANIFEST_DIR/templates/starter/rust");
static GO: Dir = include_dir!("$CARGO_MANIFEST_DIR/templates/starter/go");

/// The app's server, which phones sign in to: where the app's deployed.
pub const SERVER_URL: &str = "NATIVE_SERVER_URL";

/// The welcome screen and its test, which the kit's screens take the place of.
const RUST_WELCOME: [&str; 3] = ["src/http/handlers/welcome.rs", "tests/welcome.rs", "resources/views/.gitkeep"];

/// What the `server` feature adds for the kit: MySQL beside the skeleton's Postgres, and sending
/// push notifications.
const RUST_SERVER_FEATURES: [&str; 2] = ["laravel-rust/database-mysql", "laranative/push-server"];

/// Laravel Go's welcome screen and its test, which the kit's screens take the place of.
const GO_WELCOME: [&str; 2] = ["handlers/welcome/welcome.go", "tests/feature/welcome_test.go"];

/// The module the templates' Go imports the app's packages from, as Laravel's CLI names it.
const GO_MODULE: &str = "app";

/// The kit's migrations, in Laravel Go's list of them: the tasks' table, and LaraNative's.
const GO_MIGRATIONS: [(&str, &str); 2] = [
    ("2026_12_09_000000_create_tasks_table", "createTasksTable"),
    ("2026_12_09_000001_create_laranative_tables", "createLaranativeTables"),
];

/// Write the starter kit into `dir`, a new app in `language` on native screens, with LaraNative
/// installed.
///
/// # Errors
///
/// Returns an error when the app isn't the skeleton `laranative new` makes, or a file can't be
/// read or written.
pub fn add(dir: &Path, language: Language, reporter: &dyn Reporter) -> Result<(), Error> {
    reporter.report(Event::Step {
        title: "Adding the starter kit: Tasks and Account tabs, synced with the server".to_owned(),
    });
    match language {
        Language::Rust => rust(dir, reporter),
        Language::Go => go(dir, reporter),
    }
}

fn rust(dir: &Path, reporter: &dyn Reporter) -> Result<(), Error> {
    // The skeleton, as `laranative new` leaves it: on its welcome screen, with LaraNative installed...
    let routes = read(dir, "src/routes/web.rs")?;
    if !routes.contains("welcome::show") || !dir.join("src/http/handlers/welcome.rs").is_file() {
        return Err(unknown(dir, "src/routes/web.rs"));
    }
    let config = read(dir, "src/config/mod.rs")?;

    for path in crate::template::write(&RUST, dir, &[])? {
        reporter.report(Event::Created { path });
    }
    for file in RUST_WELCOME {
        remove(&dir.join(file))?;
    }
    write(dir, "src/config/mod.rs", &with_module(&config, "native"))?;

    let manifest = dir.join("Cargo.toml");
    let mut doc = crate::project::read_manifest(&manifest)?;
    with_server_features(&mut doc).ok_or_else(|| unknown(dir, "Cargo.toml"))?;
    std::fs::write(&manifest, doc.to_string()).map_err(|source| Error::Write { path: manifest.clone(), source })?;
    reporter.report(Event::Updated {
        path: manifest,
        change: "the `server` feature sends push notifications, and talks to MySQL too".to_owned(),
    });

    add_server_url(dir, Language::Rust, reporter)?;
    add_guidance(dir, Language::Rust)
}

/// Laravel Go: the kit's screens, handlers and tests, in the app's own module, and its settings,
/// listener, migrations and MySQL in the skeleton's lists of them.
fn go(dir: &Path, reporter: &dyn Reporter) -> Result<(), Error> {
    // The skeleton, as `laranative new --go` leaves it: on its welcome screen, with LaraNative
    // installed...
    let routes = read(dir, "routes/web.go")?;
    if !routes.contains("welcome.Show") || !dir.join(GO_WELCOME[0]).is_file() {
        return Err(unknown(dir, "routes/web.go"));
    }
    let module = read(dir, "go.mod")?
        .lines()
        .find_map(|line| line.trim().strip_prefix("module ").map(|module| module.trim().to_owned()))
        .ok_or_else(|| unknown(dir, "go.mod"))?;
    // ...whose lists the kit adds to are as the skeleton has them, before anything's written.
    if !is_skeleton_services(&read(dir, "services/services.go")?) {
        return Err(unknown(dir, "services/services.go"));
    }
    let edits = [
        (
            "listeners/listeners.go",
            "the tasks sync as the phone comes back online",
            with_listener as fn(&str) -> Option<String>,
        ),
        ("database/migrations/migrations.go", "the tasks' table, and LaraNative's", with_migrations),
        ("bootstrap/app.go", "the server talks to MySQL too", with_mysql),
    ];
    let mut edited = Vec::new();
    for (file, change, edit) in edits {
        edited.push((file, change, edit(&read(dir, file)?).ok_or_else(|| unknown(dir, file))?));
    }

    for path in write_go(&GO, dir, &module)? {
        reporter.report(Event::Created { path });
    }
    for file in GO_WELCOME {
        remove(&dir.join(file))?;
    }
    // (The welcome screen's folder, now empty.)
    let _ = std::fs::remove_dir(dir.join("handlers/welcome"));
    for (file, change, text) in edited {
        write(dir, file, &text)?;
        reporter.report(Event::Updated { path: dir.join(file), change: change.to_owned() });
    }

    add_server_url(dir, Language::Go, reporter)?;
    add_guidance(dir, Language::Go)?;
    tidy(dir, reporter)
}

/// `go mod tidy`, for what the kit's imports bring, such as MySQL's driver: in an app whose
/// modules Go has resolved (it has a `go.sum`), when there's Go to run it.
fn tidy(dir: &Path, reporter: &dyn Reporter) -> Result<(), Error> {
    if !dir.join("go.sum").is_file() {
        return Ok(());
    }
    match crate::toolchain::go() {
        Some(go) => crate::process::run(&go.to_string_lossy(), &["mod", "tidy"], dir, &[], reporter),
        None => {
            reporter.report(Event::Warning {
                message: "there's no Go to run `go mod tidy` with: run it once Go is installed (https://go.dev/dl)"
                    .to_owned(),
            });
            Ok(())
        }
    }
}

/// Write the Go templates in `templates` into `dir`, a Laravel Go app whose module is `module`:
/// their imports of the app's packages are the module's. Returns the files written, in order.
fn write_go(templates: &Dir<'_>, dir: &Path, module: &str) -> Result<Vec<std::path::PathBuf>, Error> {
    let mut written = Vec::new();
    for entry in templates.entries() {
        match entry {
            DirEntry::Dir(templates) => written.extend(write_go(templates, dir, module)?),
            DirEntry::File(file) => {
                let path = dir.join(file.path());
                let text = String::from_utf8_lossy(file.contents());
                let text = if module == GO_MODULE || path.extension().is_none_or(|extension| extension != "go") {
                    text.into_owned()
                } else {
                    text.replace(&format!("\"{GO_MODULE}/"), &format!("\"{module}/"))
                };
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|source| Error::Write { path: parent.to_owned(), source })?;
                }
                std::fs::write(&path, text).map_err(|source| Error::Write { path: path.clone(), source })?;
                written.push(path);
            }
        }
    }
    Ok(written)
}

/// Whether `text` is the skeleton's `services/services.go`, with no services yet: the kit's has
/// the phone app's settings.
fn is_skeleton_services(text: &str) -> bool {
    text.contains("type Services struct{}") && text.contains("return Services{}")
}

/// `listeners/listeners.go` with the listener that syncs the synced tables as the phone comes back
/// online, and in the background: `None` when it isn't the skeleton's list.
fn with_listener(text: &str) -> Option<String> {
    if text.contains("tables.Listener()") {
        return Some(text.to_owned());
    }
    const LISTENER: &str =
        "\t// The synced tables sync as the phone comes back online, and in the background.\n\ttables.Listener(),";
    let text = with_go_import(text, "laranative.com/go/tables")?;
    with_entries(&text, "var All = []laravel.Listener{", &[LISTENER.to_owned()])
}

/// `database/migrations/migrations.go` with the kit's migrations: `None` when it isn't the
/// skeleton's list.
fn with_migrations(text: &str) -> Option<String> {
    let entries: Vec<String> = GO_MIGRATIONS
        .iter()
        .filter(|(name, _)| !text.contains(&format!("\"{name}\"")))
        .map(|(name, run)| format!("\t{{Name: \"{name}\", Run: {run}}},"))
        .collect();
    with_entries(text, "var All = []db.Migration{", &entries)
}

/// `bootstrap/app.go` with MySQL's driver beside Postgres's: `None` when the skeleton's drivers
/// aren't as it has them.
fn with_mysql(text: &str) -> Option<String> {
    if text.contains("mysql.Driver") {
        return Some(text.to_owned());
    }
    const POSTGRES: &str = "\t\"go.laravel.com/db/postgres\"\n";
    const DRIVERS: &str = "[]db.Driver{postgres.Driver}";
    const BOTH: &str = "[]db.Driver{postgres.Driver, mysql.Driver}";
    (text.contains(POSTGRES) && text.contains(DRIVERS)).then(|| {
        let imported = text.replacen(POSTGRES, &format!("\t\"go.laravel.com/db/mysql\"\n{POSTGRES}"), 1);
        imported.replacen(DRIVERS, BOTH, 1)
    })
}

/// `text`, a Go file, with `entries` (lines, without their line breaks) at the end of the list
/// that `opener` starts and a `}` alone on its line ends: `None` when there's no such list.
fn with_entries(text: &str, opener: &str, entries: &[String]) -> Option<String> {
    let start = text.find(opener)? + opener.len();
    if entries.is_empty() {
        return Some(text.to_owned());
    }
    let lines = entries.join("\n");
    // An empty list, `{}`...
    if let Some(rest) = text[start..].strip_prefix('}') {
        return Some(format!("{}\n{lines}\n}}{rest}", &text[..start]));
    }
    let end = start + text[start..].find("\n}")?;
    Some(format!("{}\n{lines}{}", &text[..end], &text[end..]))
}

/// `text`, a Go file, importing `path` too: in a group of its own, at the end of the file's
/// imports. `None` when it has no imports to add to.
fn with_go_import(text: &str, path: &str) -> Option<String> {
    let quoted = format!("\"{path}\"");
    if text.contains(&quoted) {
        return Some(text.to_owned());
    }
    if let Some(start) = text.find("\nimport (\n") {
        let end = start + text[start..].find("\n)")?;
        return Some(format!("{}\n\n\t{quoted}{}", &text[..end], &text[end..]));
    }
    // One import, on its line, becomes a list of them...
    let start = text.find("\nimport ")? + 1;
    let end = start + text[start..].find('\n')?;
    let single = text[start..end].strip_prefix("import ")?;
    Some(format!("{}import (\n\t{single}\n\n\t{quoted}\n){}", &text[..start], &text[end..]))
}

/// `src/config/mod.rs` with `pub mod {name};`, among the others in order, as `cargo fmt` keeps
/// them.
fn with_module(text: &str, name: &str) -> String {
    let module = |line: &str| {
        let line = line.trim();
        line.strip_prefix("pub ").unwrap_or(line).strip_prefix("mod ")?.strip_suffix(';').map(str::to_owned)
    };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if lines.iter().any(|line| module(line).as_deref() == Some(name)) {
        return text.to_owned();
    }
    let at = lines
        .iter()
        .position(|line| module(line).is_some_and(|other| other.as_str() > name))
        .or_else(|| lines.iter().rposition(|line| module(line).is_some()).map(|last| last + 1))
        .unwrap_or(lines.len());
    lines.insert(at, format!("pub mod {name};"));
    lines.join("\n") + "\n"
}

/// The app's `server` feature, which `laranative install` made of Laravel Rust's server-only
/// features, with the kit's: `None` when there's no such feature.
fn with_server_features(doc: &mut toml_edit::DocumentMut) -> Option<()> {
    let server = doc.get_mut("features")?.as_table_like_mut()?.get_mut("server")?.as_array_mut()?;
    for feature in RUST_SERVER_FEATURES {
        if !server.iter().any(|existing| existing.as_str() == Some(feature)) {
            server.push(feature);
        }
    }
    // One feature to a line, as there are several now...
    let features: Vec<String> = server.iter().filter_map(Value::as_str).map(str::to_owned).collect();
    let mut array = Array::from_iter(features);
    for value in array.iter_mut() {
        value.decor_mut().set_prefix("\n    ");
    }
    array.set_trailing("\n");
    array.set_trailing_comma(true);
    *doc.get_mut("features")?.as_table_like_mut()?.get_mut("server")? = Item::Value(Value::Array(array));
    Some(())
}

/// `NATIVE_SERVER_URL` in `.env` and `.env.example`: the server on this computer, `APP_URL`, while
/// developing, until it's set to where the app's deployed.
fn add_server_url(dir: &Path, language: Language, reporter: &dyn Reporter) -> Result<(), Error> {
    for file in [".env", ".env.example"] {
        let path = dir.join(file);
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let env = crate::config::parse_env(&text);
        if env.contains_key(SERVER_URL) {
            continue;
        }
        let here = env.get("APP_URL").filter(|url| !url.is_empty()).map_or("http://localhost:8000", String::as_str);
        std::fs::write(&path, format!("{}\n{}", text.trim_end(), server_url_lines(here, language)))
            .map_err(|source| Error::Write { path: path.clone(), source })?;
        reporter.report(Event::Updated { path, change: format!("{SERVER_URL}: the server phones sign in to") });
    }
    Ok(())
}

fn server_url_lines(here: &str, language: Language) -> String {
    let serve = match language {
        Language::Rust => "cargo run",
        Language::Go => "go run . serve",
    };
    format!(
        "\n# The app's server, which the phone app signs in to and syncs its tasks with: where this app\n\
         # is deployed, such as https://example.com. NATIVE_* settings are built into the phone app.\n\
         # While developing, it's the server on this computer (`{serve}`), which the Android\n\
         # emulator reaches at 10.0.2.2; for a phone, use your computer's address on the network.\n\
         {SERVER_URL}={here}\n"
    )
}

/// The guidance for coding agents, in `AGENTS.md` and `CLAUDE.md`, about the kit.
fn add_guidance(dir: &Path, language: Language) -> Result<(), Error> {
    for file in ["AGENTS.md", "CLAUDE.md"] {
        if let Ok(text) = std::fs::read_to_string(dir.join(file)) {
            write(dir, file, &guidance(&text, language))?;
        }
    }
    Ok(())
}

/// Where the kit's pieces are in an app, for the guidance for coding agents.
struct Pieces {
    welcome: &'static str,
    tasks: &'static str,
    account: &'static str,
    tables: &'static str,
    changed: &'static str,
    api: &'static str,
    push: &'static str,
    settings: &'static str,
    tests: &'static str,
}

const RUST_PIECES: Pieces = Pieces {
    welcome: "src/http/handlers/welcome.rs",
    tasks: "src/http/handlers/tasks.rs",
    account: "src/http/handlers/account.rs",
    tables: "laranative::tables",
    changed: "tables::changed(\"tasks\")",
    api: "`src/routes/api.rs` and `src/http/handlers/api.rs`",
    push: "push tokens behind the `server` feature",
    settings: "`src/config/native.rs`",
    tests: "`tests/screens.rs`, `tests/phone.rs` (a phone of the test's own) and `tests/server.rs` (two phones \
            syncing)",
};

const GO_PIECES: Pieces = Pieces {
    welcome: "handlers/welcome/welcome.go",
    tasks: "handlers/tasks/tasks.go",
    account: "handlers/account/account.go",
    tables: "laranative.com/go/tables",
    changed: "tables.ChangedHere(ctx, \"tasks\")",
    api: "`routes/api.go` and `handlers/api/api.go`",
    push: "push tokens",
    settings: "`services.From(ctx).Native`, in `services/services.go`",
    tests: "`tests/feature/screens_test.go`, `tests/feature/server_test.go` (two phones syncing) and \
            `tests/phone/phone_test.go` (a phone of the test's own), which need a database: `DATABASE_URL`, \
            Postgres or MySQL",
};

/// The guidance for coding agents, about the kit: its first screen, and where it all is.
fn guidance(text: &str, language: Language) -> String {
    let pieces = match language {
        Language::Rust => &RUST_PIECES,
        Language::Go => &GO_PIECES,
    };
    let text = text.replace(&format!("`{}` is the first", pieces.welcome), &format!("`{}` is the first", pieces.tasks));
    if text.contains("## The starter kit") || text.trim_start().starts_with('@') {
        return text;
    }
    format!(
        "{}\n\n## The starter kit\n\n\
         - Two tabs, from `resources/views/layouts/app.html`: Tasks (`{}`, `resources/views/tasks.html`) and \
         Account (`{}`, `resources/views/account.html`).\n\
         - Tasks are kept in the phone's SQLite and, once it signs in, in step with the server (`{}`): a row is \
         known by its `uuid`, is deleted by setting `deleted_at`, and `{}` follows each change.\n\
         - The server's side is the same app: {} (tokens, the tasks' sync, {}). The phone signs in to \
         `NATIVE_SERVER_URL` ({}), which LaraNative builds into the phone app with `.env`'s other \
         `NATIVE_*` settings.\n\
         - Tests: {}.\n",
        text.trim_end(),
        pieces.tasks,
        pieces.account,
        pieces.tables,
        pieces.changed,
        pieces.api,
        pieces.push,
        pieces.settings,
        pieces.tests,
    )
}

fn unknown(dir: &Path, file: &str) -> Error {
    Error::Manifest {
        path: dir.join(file),
        message: "the app isn't the skeleton `laranative new` makes, so the starter kit can't be added to it"
            .to_owned(),
    }
}

fn read(dir: &Path, file: &str) -> Result<String, Error> {
    let path = dir.join(file);
    std::fs::read_to_string(&path).map_err(|source| Error::Read { path, source })
}

fn write(dir: &Path, file: &str, contents: &str) -> Result<(), Error> {
    let path = dir.join(file);
    std::fs::write(&path, contents).map_err(|source| Error::Write { path, source })
}

/// Remove `path`, if it's there.
fn remove(path: &Path) -> Result<(), Error> {
    match std::fs::remove_file(path) {
        Err(source) if source.kind() != std::io::ErrorKind::NotFound => {
            Err(Error::Write { path: path.to_owned(), source })
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events;

    /// A Laravel Rust app as `laranative new` leaves it before the kit: on its welcome screen, with
    /// LaraNative installed.
    fn rust_app(dir: &Path) {
        for (file, contents) in [
            (
                "Cargo.toml",
                "[package]\nname = \"my-app\"\n\n[dependencies]\nlaravel-rust = { version = \"0.1\", features = [\"database-sqlite\"] }\nlaranative = \"0.1\"\n\n[features]\ndefault = [\"server\"]\nserver = [\"laravel-rust/database-postgres\", \"laravel-rust/redis\", \"laravel-rust/sqs\"]\n",
            ),
            ("build.rs", "fn main() {}\n"),
            ("src/config/mod.rs", "mod cors;\nmod database;\npub mod services;\n"),
            ("src/routes/web.rs", "route.get(\"/\", welcome::show);\n"),
            ("src/http/handlers/mod.rs", "pub mod welcome;\n"),
            ("src/http/handlers/welcome.rs", "Screen::new(\"Welcome\")"),
            ("tests/welcome.rs", ""),
            ("resources/views/.gitkeep", ""),
            (".env", "APP_NAME=\"My App\"\nAPP_URL=http://localhost:8000\nNATIVE_APP_ID=com.example.myapp\n"),
            (".env.example", "APP_NAME=Laravel\nNATIVE_APP_ID=com.example.myapp\n"),
            (
                "AGENTS.md",
                "# App\n\n## Native screens\n\n- A route answers with `laranative::view::Screen`, as it would with a page: `src/http/handlers/welcome.rs` is the first.\n",
            ),
            ("CLAUDE.md", "@AGENTS.md\n"),
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
    }

    #[test]
    fn the_kit_takes_the_welcome_screens_place() {
        let dir = tempfile::tempdir().unwrap();
        rust_app(dir.path());
        add(dir.path(), Language::Rust, &events::ignore()).unwrap();
        let read = |file: &str| std::fs::read_to_string(dir.path().join(file)).unwrap();

        // Its screens, a layout with the tab bar, and their handlers and routes, in place of the
        // welcome screen...
        for gone in RUST_WELCOME {
            assert!(!dir.path().join(gone).exists(), "{gone} is still there");
        }
        assert!(read("resources/views/layouts/app.html").contains("<tab-bar>"));
        assert!(read("resources/views/tasks.html").contains("{% for task in tasks %}"));
        assert!(read("resources/views/account.html").contains("old('email')"));
        let web = read("src/routes/web.rs");
        assert!(web.contains("route.get(\"/\", tasks::index);") && !web.contains("welcome"), "{web}");
        assert_eq!(read("src/http/handlers/mod.rs"), "pub mod account;\npub mod api;\npub mod tasks;\n");
        assert!(read("src/routes/api.rs").contains("Authenticate::via::<api::DeviceTokens>()"));

        // ...the tasks' table and LaraNative's, the seeded user, and the tests...
        assert!(dir.path().join("database/migrations/2026_12_09_000000_create_tasks_table.rs").is_file());
        assert!(read("database/migrations/2026_12_09_000001_create_laranative_tables.rs").contains("tables::migrate"));
        assert!(read("database/seeders/mod.rs").contains("test@example.com"));
        for test in ["tests/screens.rs", "tests/phone.rs", "tests/server.rs"] {
            assert!(dir.path().join(test).is_file(), "no {test}");
        }

        // ...the server's address, built in from `.env`...
        assert_eq!(read("src/config/mod.rs"), "mod cors;\nmod database;\npub mod native;\npub mod services;\n");
        for env in [".env", ".env.example"] {
            let env = read(env);
            assert!(env.contains("NATIVE_APP_ID=com.example.myapp\n\n# The app's server"), "{env}");
            assert!(env.ends_with("\nNATIVE_SERVER_URL=http://localhost:8000\n"), "{env}");
        }

        // ...and the server's features: MySQL too, and push notifications.
        let manifest = read("Cargo.toml");
        assert!(
            manifest.contains(
                "server = [\n    \"laravel-rust/database-postgres\",\n    \"laravel-rust/redis\",\n    \"laravel-rust/sqs\",\n    \"laravel-rust/database-mysql\",\n    \"laranative/push-server\",\n]"
            ),
            "{manifest}"
        );
        let agents = read("AGENTS.md");
        assert!(agents.contains("`src/http/handlers/tasks.rs` is the first."), "{agents}");
        assert!(agents.contains("## The starter kit\n\n- Two tabs"), "{agents}");
        assert_eq!(read("CLAUDE.md"), "@AGENTS.md\n");
    }

    #[test]
    fn the_kit_goes_on_a_new_app_only() {
        let dir = tempfile::tempdir().unwrap();
        rust_app(dir.path());
        std::fs::write(dir.path().join("src/routes/web.rs"), "route.get(\"/\", posts::index);\n").unwrap();
        let error = add(dir.path(), Language::Rust, &events::ignore()).unwrap_err();
        assert!(error.to_string().contains("isn't the skeleton `laranative new` makes"), "{error}");
        assert!(!dir.path().join("src/http/handlers/tasks.rs").exists());
    }

    #[test]
    fn the_settings_module_goes_in_among_the_others() {
        assert_eq!(
            with_module("mod cors;\npub mod services;\n", "native"),
            "mod cors;\npub mod native;\npub mod services;\n"
        );
        assert_eq!(with_module("mod cors;\n\nuse x;\n", "native"), "mod cors;\npub mod native;\n\nuse x;\n");
        assert_eq!(with_module("pub mod native;\n", "native"), "pub mod native;\n");
        assert_eq!(with_module("", "native"), "pub mod native;\n");
    }

    /// Laravel Go's skeleton's list of listeners.
    const GO_LISTENERS: &str = "package listeners\n\nimport laravel \"go.laravel.com\"\n\nvar All = []laravel.Listener{\n\tlaravel.Listen(HandleExample),\n}\n";

    /// Laravel Go's skeleton's list of migrations.
    const GO_MIGRATION_LIST: &str = "package migrations\n\nimport \"go.laravel.com/db\"\n\nvar All = []db.Migration{\n\t{Name: \"0001_01_01_000000_create_users_table\", Run: createUsersTable},\n\t{Name: \"0001_01_01_000002_create_jobs_table\", Run: createJobsTable},\n}\n";

    /// A Laravel Go app as `laranative new --go` leaves it before the kit: on its welcome screen,
    /// with LaraNative installed, in `module`.
    fn go_app(dir: &Path, module: &str) {
        for (file, contents) in [
            ("go.mod", format!("module {module}\n\ngo 1.27\n\nrequire go.laravel.com v0.2.0\n")),
            (
                "routes/web.go",
                format!("package routes\n\nimport \"{module}/handlers/welcome\"\n\nfunc Web() {{\n\troute.Get(\"/\", welcome.Show)\n}}\n"),
            ),
            ("routes/api.go", "package routes\n\nfunc API() {}\n".to_owned()),
            ("handlers/welcome/welcome.go", "view.NewScreen(\"Welcome\")".to_owned()),
            ("tests/feature/welcome_test.go", "func TestTheWelcomeScreenIsNative(t *testing.T) {}\n".to_owned()),
            ("tests/feature/api_test.go", "func TestTheAPIReportsLaravelsVersion(t *testing.T) {}\n".to_owned()),
            (
                "services/services.go",
                "package services\n\ntype Services struct{}\n\nfunc New(env *config.Env, app *laravel.App) Services {\n\treturn Services{}\n}\n".to_owned(),
            ),
            ("listeners/listeners.go", GO_LISTENERS.to_owned()),
            ("database/migrations/migrations.go", GO_MIGRATION_LIST.to_owned()),
            (
                "bootstrap/app.go",
                "import (\n\t\"go.laravel.com/db\"\n\t\"go.laravel.com/db/postgres\"\n)\n\n\t\tDrivers:    []db.Driver{postgres.Driver},\n".to_owned(),
            ),
            (".env", "APP_NAME=\"My App\"\nAPP_URL=http://localhost:8000\nNATIVE_APP_ID=com.example.myapp\n".to_owned()),
            (".env.example", "APP_NAME=Laravel\nAPP_URL=http://localhost:8000\nNATIVE_APP_ID=com.example.myapp\n".to_owned()),
            (
                "AGENTS.md",
                "# App\n\n## Native screens\n\n- A route answers with `view.NewScreen` (`laranative.com/go/view`), as it would with a page: `handlers/welcome/welcome.go` is the first.\n".to_owned(),
            ),
            ("CLAUDE.md", "@AGENTS.md\n".to_owned()),
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
    }

    #[test]
    fn the_go_kit_takes_the_welcome_screens_place() {
        let dir = tempfile::tempdir().unwrap();
        go_app(dir.path(), "app");
        add(dir.path(), Language::Go, &events::ignore()).unwrap();
        let read = |file: &str| std::fs::read_to_string(dir.path().join(file)).unwrap();

        // Its screens, as Go templates, a layout with the tab bar, and their handlers and routes,
        // in place of the welcome screen...
        for gone in GO_WELCOME.into_iter().chain(["handlers/welcome"]) {
            assert!(!dir.path().join(gone).exists(), "{gone} is still there");
        }
        assert!(read("resources/views/layouts/app.html").contains("<tab-bar>"));
        assert!(read("resources/views/tasks.html").contains("{{range .Tasks}}"));
        assert!(read("resources/views/account.html").contains("value=\"{{old \"email\"}}\""));
        let web = read("routes/web.go");
        assert!(web.contains("route.Get(\"/\", tasks.Index)") && !web.contains("welcome"), "{web}");
        assert!(read("routes/api.go").contains("route.Middleware(api.DeviceTokens)"));
        assert!(read("handlers/account/account.go").contains("\t\"app/handlers/tasks\"\n"));

        // ...the tasks' table and LaraNative's, in the list of migrations, and the listener that
        // syncs them...
        assert!(dir.path().join("database/migrations/2026_12_09_000000_create_tasks_table.go").is_file());
        assert!(
            read("database/migrations/2026_12_09_000001_create_laranative_tables.go").contains("tables.Migrate(ctx)")
        );
        assert!(read("database/migrations/migrations.go").ends_with(
            "\t{Name: \"0001_01_01_000002_create_jobs_table\", Run: createJobsTable},\n\
             \t{Name: \"2026_12_09_000000_create_tasks_table\", Run: createTasksTable},\n\
             \t{Name: \"2026_12_09_000001_create_laranative_tables\", Run: createLaranativeTables},\n}\n"
        ));
        assert_eq!(
            read("listeners/listeners.go"),
            "package listeners\n\nimport (\n\tlaravel \"go.laravel.com\"\n\n\t\"laranative.com/go/tables\"\n)\n\n\
             var All = []laravel.Listener{\n\tlaravel.Listen(HandleExample),\n\
             \t// The synced tables sync as the phone comes back online, and in the background.\n\
             \ttables.Listener(),\n}\n"
        );

        // ...the server on MySQL too, the tests, and the skeleton's test of its API, which stays...
        let bootstrap = read("bootstrap/app.go");
        assert!(bootstrap.contains("\t\"go.laravel.com/db/mysql\"\n\t\"go.laravel.com/db/postgres\"\n"), "{bootstrap}");
        assert!(bootstrap.contains("[]db.Driver{postgres.Driver, mysql.Driver}"), "{bootstrap}");
        for test in [
            "tests/feature/screens_test.go",
            "tests/feature/server_test.go",
            "tests/phone/phone_test.go",
            "tests/feature/api_test.go",
        ] {
            assert!(dir.path().join(test).is_file(), "no {test}");
        }

        // ...and the server's address, built in from `.env`, which the app's services read.
        assert!(read("services/services.go").contains("env.String(\"NATIVE_SERVER_URL\", \"\")"));
        for env in [".env", ".env.example"] {
            let env = read(env);
            assert!(env.contains("NATIVE_APP_ID=com.example.myapp\n\n# The app's server"), "{env}");
            assert!(env.contains("on this computer (`go run . serve`)"), "{env}");
            assert!(env.ends_with("\nNATIVE_SERVER_URL=http://localhost:8000\n"), "{env}");
        }
        let agents = read("AGENTS.md");
        assert!(agents.contains("`handlers/tasks/tasks.go` is the first."), "{agents}");
        assert!(agents.contains("## The starter kit\n\n- Two tabs"), "{agents}");
        assert!(agents.contains("`tables.ChangedHere(ctx, \"tasks\")` follows each change"), "{agents}");
        assert!(agents.contains("(`services.From(ctx).Native`, in `services/services.go`)"), "{agents}");
        assert_eq!(read("CLAUDE.md"), "@AGENTS.md\n");
    }

    #[test]
    fn the_go_kit_imports_the_apps_own_packages() {
        let dir = tempfile::tempdir().unwrap();
        go_app(dir.path(), "example.com/notes");
        add(dir.path(), Language::Go, &events::ignore()).unwrap();
        let account = std::fs::read_to_string(dir.path().join("handlers/account/account.go")).unwrap();
        assert!(account.contains("\t\"example.com/notes/handlers/tasks\"\n"), "{account}");
        assert!(!account.contains("\"app/"), "{account}");
        // (The views' and LaraNative's own paths stay as they are.)
        assert!(account.contains("\t\"laranative.com/go/account\"\n"), "{account}");
    }

    #[test]
    fn the_go_kit_goes_on_a_new_app_only() {
        // An app on screens of its own...
        let dir = tempfile::tempdir().unwrap();
        go_app(dir.path(), "app");
        std::fs::write(dir.path().join("routes/web.go"), "route.Get(\"/\", posts.Index)\n").unwrap();
        let error = add(dir.path(), Language::Go, &events::ignore()).unwrap_err();
        assert!(error.to_string().contains("isn't the skeleton `laranative new` makes"), "{error}");
        assert!(!dir.path().join("handlers/tasks/tasks.go").exists());

        // ...or with services, or lists, that aren't the skeleton's: nothing's written.
        for (file, contents) in [
            ("services/services.go", "type Services struct{ Stripe Stripe }\n"),
            ("listeners/listeners.go", "var All = listen()\n"),
            ("bootstrap/app.go", "Drivers: drivers(),\n"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            go_app(dir.path(), "app");
            std::fs::write(dir.path().join(file), contents).unwrap();
            let error = add(dir.path(), Language::Go, &events::ignore()).unwrap_err();
            assert!(error.to_string().contains(file), "{error}");
            assert!(!dir.path().join("handlers/tasks/tasks.go").exists(), "{file}");
            assert!(dir.path().join(GO_WELCOME[0]).is_file(), "{file}");
        }
    }

    #[test]
    fn the_kits_go_goes_in_among_the_skeletons() {
        // Each edit leaves what's there already...
        let listeners = with_listener(GO_LISTENERS).unwrap();
        assert_eq!(with_listener(&listeners).unwrap(), listeners);
        let migrations = with_migrations(GO_MIGRATION_LIST).unwrap();
        assert_eq!(with_migrations(&migrations).unwrap(), migrations);
        assert_eq!(
            with_mysql("[]db.Driver{postgres.Driver, mysql.Driver}").unwrap(),
            "[]db.Driver{postgres.Driver, mysql.Driver}"
        );

        // ...goes into a list of imports, or an empty list...
        assert_eq!(
            with_go_import("package x\n\nimport (\n\t\"context\"\n)\n\nvar x = 1\n", "laranative.com/go/tables")
                .unwrap(),
            "package x\n\nimport (\n\t\"context\"\n\n\t\"laranative.com/go/tables\"\n)\n\nvar x = 1\n"
        );
        assert_eq!(
            with_entries("var All = []db.Migration{}\n", "var All = []db.Migration{", &["\t{Name: \"x\"},".to_owned()])
                .unwrap(),
            "var All = []db.Migration{\n\t{Name: \"x\"},\n}\n"
        );

        // ...and says so when there's nothing to go into.
        assert_eq!(with_go_import("package x\n", "laranative.com/go/tables"), None);
        assert_eq!(with_entries("package x\n", "var All = []db.Migration{", &[]), None);
        assert_eq!(with_mysql("Drivers: []db.Driver{sqlite.Driver},\n"), None);
    }

    #[test]
    fn the_server_url_is_left_to_the_app_when_it_has_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".env"), "APP_NAME=Notes\nNATIVE_SERVER_URL=https://example.com\n").unwrap();
        add_server_url(dir.path(), Language::Go, &events::ignore()).unwrap();
        let env = std::fs::read_to_string(dir.path().join(".env")).unwrap();
        assert_eq!(env, "APP_NAME=Notes\nNATIVE_SERVER_URL=https://example.com\n");
    }
}
