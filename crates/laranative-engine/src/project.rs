//! Recognises a Laravel app, Rust's or Go's, and the Cargo workspace its phone app is in.

use std::path::{Path, PathBuf};

use toml_edit::DocumentMut;

use crate::Error;

/// The language a Laravel app is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    /// Laravel Rust: a package that depends on `laravel-rust`, with its library named `app`.
    Rust,
    /// Laravel Go: a `go.mod` that requires `go.laravel.com`. Its phone app, in `native/`, is Rust
    /// all the same, and loads the app as a library.
    Go,
}

/// A Laravel app: Laravel Rust's, or Laravel Go's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// The app's directory, with its `Cargo.toml` or `go.mod`.
    pub dir: PathBuf,
    /// The app's Cargo package name, such as `notes`; a Laravel Go app's, from its directory.
    pub package: String,
    pub version: String,
    /// The directory of the Cargo workspace's root `Cargo.toml`: the app's own, unless it's a
    /// member of a larger workspace.
    pub workspace_root: PathBuf,
    pub language: Language,
}

impl Project {
    /// Find the app that `start` is in or below.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotALaravelApp`] when no `Cargo.toml` from `start` up depends on
    /// `laravel-rust` and no `go.mod` requires `go.laravel.com`, and [`Error::Manifest`] when a
    /// Laravel Rust app's library isn't named `app`.
    pub fn find(start: &Path) -> Result<Self, Error> {
        let start = start.canonicalize().map_err(|source| Error::Read { path: start.to_owned(), source })?;

        for dir in start.ancestors() {
            if is_laravel_go(dir) {
                return Ok(Self {
                    package: package_name(dir),
                    version: "0.1.0".to_owned(),
                    workspace_root: workspace_root(dir)?,
                    dir: dir.to_owned(),
                    language: Language::Go,
                });
            }
            let manifest = dir.join("Cargo.toml");
            if !manifest.is_file() {
                continue;
            }

            let doc = read_manifest(&manifest)?;
            let Some(package) =
                doc.get("package").and_then(|package| package.get("name")).and_then(|name| name.as_str())
            else {
                continue;
            };
            if !depends_on(&doc, "laravel-rust") {
                continue;
            }

            let library = doc.get("lib").and_then(|lib| lib.get("name")).and_then(|name| name.as_str());
            if library != Some("app") {
                return Err(Error::Manifest {
                    path: manifest,
                    message: "the app's library must be named `app` (`[lib] name = \"app\"`), as the Laravel Rust skeleton names it".to_owned(),
                });
            }

            let version = doc
                .get("package")
                .and_then(|package| package.get("version"))
                .and_then(|version| version.as_str())
                .unwrap_or("0.1.0")
                .to_owned();

            return Ok(Self {
                package: package.to_owned(),
                version,
                workspace_root: workspace_root(dir)?,
                dir: dir.to_owned(),
                language: Language::Rust,
            });
        }

        Err(Error::NotALaravelApp(start))
    }

    pub fn manifest(&self) -> PathBuf {
        self.dir.join("Cargo.toml")
    }

    /// Where the phone app lives: `native/` beside the app's code.
    pub fn native_dir(&self) -> PathBuf {
        self.dir.join("native")
    }

    pub fn is_installed(&self) -> bool {
        self.native_dir().join("Cargo.toml").is_file()
    }

    /// The phone app's Cargo package, such as `notes-native`.
    pub fn native_package(&self) -> String {
        format!("{}-native", self.package)
    }

    /// The app's `APP_NAME`, from `.env` or else `.env.example`, unless it's the skeleton's
    /// placeholder "Laravel".
    pub fn app_name(&self) -> Option<String> {
        [".env", ".env.example"].iter().find_map(|file| {
            let text = std::fs::read_to_string(self.dir.join(file)).ok()?;
            let name = text.lines().find_map(|line| line.trim().strip_prefix("APP_NAME="))?;
            let name = name.trim().trim_matches('"').trim_matches('\'');
            (!name.is_empty() && name != "Laravel").then(|| name.to_owned())
        })
    }
}

/// Whether `dir` is a Laravel Go app: its `go.mod` requires `go.laravel.com`.
fn is_laravel_go(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("go.mod")).is_ok_and(|go_mod| {
        go_mod
            .lines()
            .any(|line| line.trim_start().trim_start_matches("require").trim_start().starts_with("go.laravel.com "))
    })
}

fn has_go(dir: &Path) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| {
        let path = entry.path();
        if path.is_dir() { has_go(&path) } else { path.extension().is_some_and(|extension| extension == "go") }
    })
}

/// Whether `path` is a Laravel Go app's code, which builds into the app: Go, or `go.mod`.
pub fn is_go_code(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "go")
        || path.file_name().is_some_and(|name| name == "go.mod" || name == "go.sum")
}

/// A package name for an app that has none, from its directory: `hello-go`, `my-app`.
fn package_name(dir: &Path) -> String {
    let name = dir.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let name = name.trim_matches('-').to_owned();
    if name.is_empty() { "app".to_owned() } else { name }
}

impl Project {
    /// The folders a Laravel Go app's Go code is in: each at its root with Go in it, but its
    /// phone app, packages and data.
    pub fn go_dirs(&self) -> Vec<PathBuf> {
        let skipped = ["native", "node_modules", "public", "storage", "target", "vendor"];
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                path.is_dir() && !skipped.contains(&name.as_str()) && !name.starts_with('.') && has_go(path)
            })
            .collect();
        dirs.sort();
        dirs
    }

    /// A Laravel Go app's module, from `go.mod`: what its phone build imports it as.
    pub fn go_module(&self) -> Option<String> {
        let go_mod = std::fs::read_to_string(self.dir.join("go.mod")).ok()?;
        go_mod.lines().find_map(|line| line.trim().strip_prefix("module ").map(|module| module.trim().to_owned()))
    }
}

pub(crate) fn read_manifest(path: &Path) -> Result<DocumentMut, Error> {
    let text = std::fs::read_to_string(path).map_err(|source| Error::Read { path: path.to_owned(), source })?;
    text.parse()
        .map_err(|error: toml_edit::TomlError| Error::Toml { path: path.to_owned(), message: error.to_string() })
}

fn depends_on(doc: &DocumentMut, name: &str) -> bool {
    doc.get("dependencies")
        .and_then(|dependencies| dependencies.as_table_like())
        .is_some_and(|dependencies| dependencies.contains_key(name))
}

/// The nearest directory from `dir` up whose `Cargo.toml` declares a `[workspace]`, or `dir`.
fn workspace_root(dir: &Path) -> Result<PathBuf, Error> {
    for candidate in dir.ancestors() {
        let manifest = candidate.join("Cargo.toml");
        if manifest.is_file() && read_manifest(&manifest)?.get("workspace").is_some() {
            return Ok(candidate.to_owned());
        }
    }
    Ok(dir.to_owned())
}
