//! A new app that starts on native screens: its first route answers with a screen, which the
//! phone draws with Jetpack Compose and SwiftUI, and it has no web frontend. Laravel Rust's and
//! Laravel Go's skeletons come with Inertia and React; `laranative new` takes them out unless it's
//! asked for a frontend (`--vue` or `--react`): the pages, styles and packages, Vite and its type
//! check, the frontend's CI job, Inertia's middleware (Laravel Rust's), and the guidance for
//! coding agents about them. The welcome page becomes a welcome screen.

use std::path::Path;

use crate::Error;
use crate::events::{Event, Reporter};
use crate::project::Language;

const RUST_WELCOME: &str = include_str!("../templates/screens/rust/welcome.rs");
const RUST_WELCOME_TEST: &str = include_str!("../templates/screens/rust/welcome_test.rs");
const GO_WELCOME: &str = include_str!("../templates/screens/go/welcome.go");
const GO_WELCOME_TEST: &str = include_str!("../templates/screens/go/welcome_test.go");

/// The frontend's files: what's gone from a native app, wherever the skeleton has them.
const FRONTEND_DIRS: [&str; 4] = ["resources/js", "resources/css", "resources/images", "node_modules"];
const FRONTEND_FILES: [&str; 4] = ["package.json", "package-lock.json", "vite.config.ts", "tsconfig.json"];

/// Make the app in `dir`, a Laravel app in `language` as its skeleton made it, start on a native
/// screen, with no web frontend.
///
/// # Errors
///
/// Returns an error when a file can't be read, written or removed, or the skeleton isn't the one
/// this knows: its welcome handler, or (in Laravel Rust) its Inertia middleware, isn't where it was.
pub fn use_native(dir: &Path, language: Language, reporter: &dyn Reporter) -> Result<(), Error> {
    reporter.report(Event::Step { title: "Starting the app on a native screen".to_owned() });
    match language {
        Language::Rust => rust(dir)?,
        Language::Go => go(dir)?,
    }

    // The frontend the skeleton came with: its pages, styles, packages and build...
    for path in FRONTEND_DIRS {
        let path = dir.join(path);
        if path.is_dir() {
            std::fs::remove_dir_all(&path).map_err(|source| Error::Write { path, source })?;
        }
    }
    for path in FRONTEND_FILES {
        remove(&dir.join(path))?;
    }
    // ...its job in CI...
    let ci = ".github/workflows/ci.yml";
    if dir.join(ci).is_file() {
        edit(dir, ci, &|text| Some(without_job(text, "frontend")))?;
    }
    // ...and what coding agents read about it.
    let skill = dir.join(".agents/skills/inertia-frontend");
    if skill.is_dir() {
        std::fs::remove_dir_all(&skill).map_err(|source| Error::Write { path: skill, source })?;
    }
    for file in ["AGENTS.md", "CLAUDE.md"] {
        if dir.join(file).is_file() {
            edit(dir, file, &|text| Some(native_guidance(text, language)))?;
        }
    }
    Ok(())
}

/// Laravel Rust: the welcome screen and its test, and no Inertia: its middleware, and its root
/// view, which loaded the pages. The views folder stays, as the phone app carries it.
fn rust(dir: &Path) -> Result<(), Error> {
    if !dir.join("src/http/handlers/welcome.rs").is_file() {
        return Err(unknown(dir, "src/http/handlers/welcome.rs"));
    }
    edit(dir, "src/app.rs", &|text| without_inertia(text))?;
    edit(dir, "src/http/middleware/mod.rs", &|text| {
        let edited: String = text
            .lines()
            .filter(|line| {
                let line = line.trim();
                line != "mod handle_inertia_requests;"
                    && line != "pub use handle_inertia_requests::HandleInertiaRequests;"
            })
            .map(|line| format!("{line}\n"))
            .collect();
        let edited = edited.trim_start_matches('\n').replace("\n\n\n", "\n\n");
        (!edited.contains("inertia")).then_some(edited)
    })?;
    remove(&dir.join("src/http/middleware/handle_inertia_requests.rs"))?;
    remove(&dir.join("resources/views/app.html"))?;
    write(dir, "resources/views/.gitkeep", "")?;
    write(dir, "src/http/handlers/welcome.rs", RUST_WELCOME)?;
    write(dir, "tests/welcome.rs", RUST_WELCOME_TEST)
}

/// Laravel Go: the welcome screen and its test. Inertia's middleware stays, with no error page of
/// its own, as its root view is embedded with the app's views.
fn go(dir: &Path) -> Result<(), Error> {
    if !dir.join("handlers/welcome/welcome.go").is_file() {
        return Err(unknown(dir, "handlers/welcome/welcome.go"));
    }
    if dir.join("bootstrap/app.go").is_file() {
        edit(dir, "bootstrap/app.go", &|text| {
            let kept: String = text
                .lines()
                .filter(|line| line.trim() != "ErrorPage: \"Error\",")
                .map(|line| format!("{line}\n"))
                .collect();
            // (`Share`, alone now, lined up as gofmt has it.)
            Some(kept.replace("Share:     share,", "Share: share,"))
        })?;
    }
    write(dir, "handlers/welcome/welcome.go", GO_WELCOME)?;
    if dir.join("tests/feature/welcome_test.go").is_file() {
        write(dir, "tests/feature/welcome_test.go", GO_WELCOME_TEST)?;
    }
    Ok(())
}

/// `src/app.rs` without Inertia: its import, and its middleware in the web group, so the group's
/// next middleware comes first.
fn without_inertia(text: &str) -> Option<String> {
    const APPEND: &str = "web.append(inertia::middleware(HandleInertiaRequests))";
    let start = text.find(APPEND)?;
    let rest = &text[start + APPEND.len()..];
    let next = rest.trim_start().strip_prefix(".append(")?;
    let edited = format!("{}web.append({next}", &text[..start])
        .replace("use laravel::{Application, inertia, model};", "use laravel::{Application, model};")
        .replace(
            "use crate::http::middleware::{HandleInertiaRequests, example_middleware};",
            "use crate::http::middleware::example_middleware;",
        );
    (!edited.contains("inertia") && !edited.contains("HandleInertiaRequests")).then_some(edited)
}

/// A GitHub Actions workflow without its job `name`.
fn without_job(text: &str, name: &str) -> String {
    let header = format!("    {name}:");
    let mut kept = Vec::new();
    let mut skipping = false;
    for line in text.lines() {
        if line == header {
            skipping = true;
            continue;
        }
        // The next job, or anything at the workflow's own level, ends it...
        let indent = line.len() - line.trim_start().len();
        if skipping && !line.trim().is_empty() && indent <= 4 {
            skipping = false;
        }
        if !skipping {
            kept.push(line);
        }
    }
    kept.join("\n").trim_end().to_owned() + "\n"
}

/// The skeleton's guidance for coding agents, about native screens rather than Inertia's pages. A
/// file that only imports another, as `CLAUDE.md`'s `@AGENTS.md` does, gets it from that one.
fn native_guidance(text: &str, language: Language) -> String {
    if text.trim_start().starts_with('@') {
        return text.to_owned();
    }
    let (screen, handler) = match language {
        Language::Rust => ("`laranative::view::Screen`", "`src/http/handlers/welcome.rs`"),
        Language::Go => ("`view.NewScreen` (`laranative.com/go/view`)", "`handlers/welcome/welcome.go`"),
    };
    let mut lines: Vec<String> = text
        .lines()
        .filter(|line| {
            !line.contains("resources/js") && !line.contains("npm run") && !line.contains("inertia-frontend")
        })
        .map(|line| {
            let line = line.replace(" (including `HandleInertiaRequests`)", "");
            match line.find(" with an Inertia + ") {
                Some(at) if line.ends_with("frontend.") => format!(
                    "{} with native screens: its routes answer with {screen}, which the phone draws with \
                     Jetpack Compose and SwiftUI.",
                    &line[..at]
                ),
                _ => line,
            }
        })
        .collect();
    lines.push(String::new());
    lines.push("## Native screens".to_owned());
    lines.push(String::new());
    lines.push(format!(
        "- A route answers with {screen}, as it would with a page: {handler} is the first. A tap on \
         one is a request to the app's routes, and the redirect that follows decides what shows."
    ));
    lines.push(
        "- Read LaraNative's guide rather than guess: https://laranative.com/llms.txt lists its pages, each as \
         Markdown. Start with https://laranative.com/docs/native-screens.md."
            .to_owned(),
    );
    lines.push(
        match language {
            Language::Rust => {
                "- A phone sends forms as JSON, so tests do too: `app.post(\"/notes\").json(json!({ .. }))`, not \
                 `.form(..)`, and a form that fails is a `422`. Check screens with `assert_screen`, from \
                 `laranative::testing::AssertScreen`: https://laranative.com/docs/testing.md."
            }
            Language::Go => {
                "- A phone sends forms as JSON, so tests do too, and a form that fails is a `422`: \
                 https://laranative.com/docs/testing.md."
            }
        }
        .to_owned(),
    );
    lines.join("\n") + "\n"
}

fn unknown(dir: &Path, file: &str) -> Error {
    Error::Manifest {
        path: dir.join(file),
        message: "the skeleton isn't the one LaraNative knows, so it can't start on a native screen: pass --vue or \
                  --react for a web frontend"
            .to_owned(),
    }
}

/// Change `file` in `dir` with `change`, which returns `None` when the file isn't as expected.
fn edit(dir: &Path, file: &str, change: &dyn Fn(&str) -> Option<String>) -> Result<(), Error> {
    let path = dir.join(file);
    let text = std::fs::read_to_string(&path).map_err(|source| Error::Read { path: path.clone(), source })?;
    let changed = change(&text).ok_or_else(|| unknown(dir, file))?;
    std::fs::write(&path, changed).map_err(|source| Error::Write { path, source })
}

fn write(dir: &Path, file: &str, contents: &str) -> Result<(), Error> {
    let path = dir.join(file);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Write { path: parent.to_owned(), source })?;
    }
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

    /// Laravel Rust's skeleton, as far as this changes it.
    fn rust_skeleton(dir: &Path) {
        let files = [
            ("package.json", "{}"),
            ("package-lock.json", "{}"),
            ("vite.config.ts", ""),
            ("tsconfig.json", "{}"),
            ("resources/js/app.tsx", ""),
            ("resources/js/pages/Welcome.tsx", ""),
            ("resources/css/app.css", ""),
            ("resources/images/sky.webp", ""),
            ("resources/views/app.html", "{{ vite(\"resources/js/app.tsx\") }}"),
            ("public/favicon.ico", ""),
            (
                "src/app.rs",
                "use laravel::foundation::ApplicationBuilder;\nuse laravel::{Application, inertia, model};\n\nuse crate::http::middleware::{HandleInertiaRequests, example_middleware};\n\npub fn configure() -> ApplicationBuilder {\n    Application::configure().with_middleware(|middleware, _| {\n        middleware.web(|web| {\n            web.append(inertia::middleware(HandleInertiaRequests))\n                .append(example_middleware);\n        });\n    })\n}\n",
            ),
            (
                "src/http/middleware/mod.rs",
                "mod handle_inertia_requests;\n\nuse laravel::http::{Next, middleware};\nuse laravel::prelude::*;\n\npub use handle_inertia_requests::HandleInertiaRequests;\n\n#[middleware]\npub async fn example_middleware(request: Request, next: Next) -> Response {\n    next.run(request).await\n}\n",
            ),
            ("src/http/middleware/handle_inertia_requests.rs", "pub struct HandleInertiaRequests;\n"),
            ("src/http/handlers/welcome.rs", "inertia::render(\"Welcome\", props! {})"),
            ("tests/welcome.rs", "app.get(\"/\").await.assert_ok();"),
            (".agents/skills/inertia-frontend/SKILL.md", "React"),
            (
                "AGENTS.md",
                "This is a full-stack Laravel for Rust application with an Inertia + React + TypeScript + Tailwind frontend.\n\n- `src/http/middleware/` — Application middleware (including `HandleInertiaRequests`).\n- `resources/js/pages/` — Inertia React page components.\n- Run tests: `cargo test`\n- Typecheck frontend: `npm run types:check`\n- `inertia-frontend` — Building Inertia v3 + React pages.\n",
            ),
            (
                ".github/workflows/ci.yml",
                "name: CI\n\njobs:\n    rust:\n        name: Rust\n        steps:\n            - run: cargo test\n\n    frontend:\n        name: Frontend\n        steps:\n            - run: npm ci\n\n            - run: npm run build\n",
            ),
        ];
        for (file, contents) in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
    }

    #[test]
    fn a_laravel_rust_skeleton_starts_on_a_native_screen() {
        let dir = tempfile::tempdir().unwrap();
        rust_skeleton(dir.path());
        use_native(dir.path(), Language::Rust, &events::ignore()).unwrap();
        let read = |file: &str| std::fs::read_to_string(dir.path().join(file)).unwrap();

        // No frontend...
        for gone in [
            "package.json",
            "package-lock.json",
            "vite.config.ts",
            "tsconfig.json",
            "resources/js",
            "resources/css",
            "resources/images",
            "resources/views/app.html",
            "src/http/middleware/handle_inertia_requests.rs",
            ".agents/skills/inertia-frontend",
        ] {
            assert!(!dir.path().join(gone).exists(), "{gone} is still there");
        }
        // ...but the folders the phone app carries...
        assert!(dir.path().join("resources/views/.gitkeep").is_file());
        assert!(dir.path().join("public/favicon.ico").is_file());

        // ...no Inertia...
        let app = read("src/app.rs");
        assert!(app.contains("use laravel::{Application, model};"), "{app}");
        assert!(app.contains("use crate::http::middleware::example_middleware;"), "{app}");
        assert!(app.contains("web.append(example_middleware);"), "{app}");
        assert!(!app.contains("inertia"), "{app}");
        let middleware = read("src/http/middleware/mod.rs");
        assert!(!middleware.contains("inertia"), "{middleware}");
        assert!(middleware.starts_with("use laravel::http::{Next, middleware};"), "{middleware}");

        // ...and a welcome screen, with its test.
        assert!(read("src/http/handlers/welcome.rs").contains("Screen::new(\"Welcome\")"));
        assert!(read("tests/welcome.rs").contains("laranative::view::CONTENT_TYPE"));
        let ci = read(".github/workflows/ci.yml");
        assert!(ci.contains("cargo test") && !ci.contains("npm") && !ci.contains("frontend:"), "{ci}");
        let agents = read("AGENTS.md");
        assert!(agents.contains("with native screens: its routes answer with `laranative::view::Screen`"), "{agents}");
        assert!(agents.contains("- `src/http/middleware/` — Application middleware.\n"), "{agents}");
        assert!(agents.contains("- Run tests: `cargo test`"), "{agents}");
        assert!(!agents.contains("npm") && !agents.contains("resources/js") && !agents.contains("Inertia"), "{agents}");
    }

    #[test]
    fn a_skeleton_it_doesnt_know_is_left_for_a_web_frontend() {
        let dir = tempfile::tempdir().unwrap();
        rust_skeleton(dir.path());
        std::fs::write(dir.path().join("src/app.rs"), "pub fn configure() {}\n").unwrap();
        let error = use_native(dir.path(), Language::Rust, &events::ignore()).unwrap_err();
        assert!(error.to_string().contains("--vue or --react"), "{error}");
    }

    #[test]
    fn a_laravel_go_skeleton_starts_on_a_native_screen() {
        let dir = tempfile::tempdir().unwrap();
        for (file, contents) in [
            ("package.json", "{}"),
            ("resources/js/app.tsx", ""),
            ("resources/views/app.html", "{{vite \"resources/js/app.tsx\"}}"),
            ("handlers/welcome/welcome.go", "inertia.Render(\"Welcome\", nil)"),
            ("tests/feature/welcome_test.go", "AssertInertia(\"Welcome\")"),
            (
                "AGENTS.md",
                "This is a full-stack Laravel for Go application with an Inertia + React + TypeScript + Tailwind frontend.\n",
            ),
            ("CLAUDE.md", "@AGENTS.md\n"),
            (
                "bootstrap/app.go",
                "\t\t\tm.Web.Append(inertia.Middleware{\n\t\t\t\tShare:     share,\n\t\t\t\tErrorPage: \"Error\",\n\t\t\t})\n",
            ),
        ] {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        use_native(dir.path(), Language::Go, &events::ignore()).unwrap();
        let read = |file: &str| std::fs::read_to_string(dir.path().join(file)).unwrap();

        assert!(read("handlers/welcome/welcome.go").contains("view.NewScreen(\"Welcome\")"));
        assert!(read("tests/feature/welcome_test.go").contains("view.ContentType"));
        let bootstrap = read("bootstrap/app.go");
        assert!(!bootstrap.contains("ErrorPage") && bootstrap.contains("\t\t\t\tShare: share,\n"), "{bootstrap}");
        // Go embeds the views, so its root view stays...
        assert!(dir.path().join("resources/views/app.html").is_file());
        assert!(!dir.path().join("package.json").exists() && !dir.path().join("resources/js").exists());
        // ...and the guidance for coding agents is in AGENTS.md, which CLAUDE.md imports.
        assert!(read("AGENTS.md").contains("## Native screens\n\n- A route answers with `view.NewScreen`"));
        assert!(!read("AGENTS.md").contains("AssertScreen"));
        assert_eq!(read("CLAUDE.md"), "@AGENTS.md\n");
    }
}
