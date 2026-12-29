//! Updates over the air: `laranative updates on https://example.com/updates`, then `laranative
//! updates publish`.
//!
//! An update replaces the web files, views and language files a release build carries, `public/`,
//! `resources/views/` and `lang/`, on the phones that have it. The code compiled into the app stays
//! as it is: routes, models, migrations and native features only change with a build from the stores.
//!
//! Turning updates on makes the key that signs them, kept outside the app as its upload key is,
//! writes `native/updates.json`, and turns on the runtime's `updates` feature. From then on each
//! release build is written down there, with a digest of the code compiled into it, so
//! [`publish`] can tell when the pages it's about to publish were written for other code than the
//! phones have. What it publishes is a folder of static files, for any web server: their shape is
//! [`laranative_catalog::updates`]'s, which the phone shares.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use laranative_catalog::updates::{Config, Release};
use laranative_catalog::updates::{
    FILE, File, LANG, LANG_IN_BUILD, Manifest, PUBLIC, Phone, SigningKey, TRY, TRY_IN_BUILD, VIEWS, check_url,
    is_loopback, is_public_key, manifest_name, sha256,
};
use toml_edit::DocumentMut;

use crate::events::{Event, Reporter};
use crate::install::resolved;
use crate::plugins::{native_manifest, set_dependency_feature};
use crate::project::{Language, Project, read_manifest};
use crate::{Error, android, frontend, signing};

const RUNTIME: &str = "laranative-runtime";

/// Names the file the signing key is in, instead of `~/.laranative/keys/<app id>/updates.key`: for
/// CI, which has it as a secret.
pub const KEY_VARIABLE: &str = "LARANATIVE_UPDATES_KEY";

/// Where updates are published to unless told otherwise, in `native/`, and kept out of Git.
const OUTPUT: &str = "updates";

/// Files a computer leaves in folders, which are nobody's web files.
const LITTER: [&str; 3] = [".DS_Store", "Thumbs.db", "desktop.ini"];

/// The platform a release was built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Android,
    Ios,
}

/// What to publish, and where.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// The build number it's for; the newest release's when `None`.
    pub build: Option<u32>,
    /// The folder to write it to; `native/updates` when `None`.
    pub to: Option<PathBuf>,
    /// Publish it for a build with other code compiled in, or one that isn't written down.
    pub force: bool,
}

/// An update that's ready for the web server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub build: u32,
    /// The version of the app it's for, when the build is written down.
    pub version: Option<String>,
    /// The folder to put on the web server.
    pub dir: PathBuf,
    /// Where phones look for it.
    pub url: String,
    /// How many files the update has, and their size together.
    pub files: usize,
    pub bytes: u64,
    /// How many of them weren't in the folder yet.
    pub added: usize,
    /// It's as it was last published: nothing was written.
    pub unchanged: bool,
}

/// The app's updates, for `laranative updates`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub config: Config,
    /// Where the signing key is, when it's on this computer.
    pub key: Option<PathBuf>,
}

/// The app's updates; `None` when they're off.
///
/// # Errors
///
/// Returns an error when LaraNative isn't installed, or `native/updates.json` can't be read.
pub fn status(project: &Project) -> Result<Option<Status>, Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    let Some(config) = read(project)? else { return Ok(None) };
    let key = key_path(project).ok().filter(|path| path.is_file());
    Ok(Some(Status { config, key }))
}

/// Have the app's release builds look for updates at `url`, a folder on a web server. An app that
/// has updates on already looks there from its next build, with the key it has.
///
/// # Errors
///
/// Returns an error for a URL phones can't look at, when LaraNative isn't installed, or a file
/// can't be read or written.
pub fn on(project: &Project, url: &str, reporter: &dyn Reporter) -> Result<Status, Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    turn_on(project, url, &key_path(project)?, reporter)
}

fn turn_on(project: &Project, url: &str, path: &Path, reporter: &dyn Reporter) -> Result<Status, Error> {
    let url = url.trim().trim_end_matches('/');
    check_url(url).map_err(Error::Toolchain)?;

    let mut config = read(project)?.unwrap_or_default();
    if path.is_file() {
        let key = read_key(path)?.public();
        if !config.key.is_empty() && config.key != key {
            return Err(other_key(project, path));
        }
        config.key = key;
    } else if config.key.is_empty() {
        config.key = create_key(path, reporter)?;
    }
    // (Turned on somewhere else, the app keeps the key its phones know: it's that computer's.)
    url.clone_into(&mut config.url);
    let change = format!("release builds look for updates at {url}");
    write(project, &config, &change, reporter)?;
    set_feature(project, true)?;
    Ok(Status { config, key: Some(path.to_owned()).filter(|path| path.is_file()) })
}

/// Stop the app's builds looking for updates. Its key stays, as phones with the builds made while
/// they were on still look.
///
/// # Errors
///
/// Returns an error when LaraNative isn't installed, or a file can't be read or written.
pub fn off(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    let path = config_path(project);
    match std::fs::remove_file(&path) {
        Ok(()) => reporter.report(Event::Updated { path, change: "removed: updates are off".to_owned() }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(source) => return Err(Error::Write { path, source }),
    }
    set_feature(project, false)
}

/// Publish the app's web files, views and language files, as they are now, for the phones with a
/// release build: build the frontend, and write the update to a folder for the web server, signed.
///
/// # Errors
///
/// Returns an error when updates are off, the code compiled into the build isn't what's here now
/// (unless forced), the signing key isn't on this computer or isn't the app's, the frontend doesn't
/// build, or a file can't be read or written.
pub fn publish(project: &Project, options: &Options, reporter: &dyn Reporter) -> Result<Published, Error> {
    publish_with(project, &key_path(project)?, options, reporter)
}

fn publish_with(project: &Project, key: &Path, options: &Options, reporter: &dyn Reporter) -> Result<Published, Error> {
    let publisher = Publisher::of(project, key, options)?;
    if !options.force {
        check_code(project, publisher.phone.build, &publisher.release)?;
    }
    if !publisher.release.native_only {
        frontend::build(project, reporter)?;
    }
    reporter.report(Event::Step { title: format!("Publishing an update for build {}", publisher.phone.build) });
    let carried = carried(project, &publisher.release, reporter)?;
    if carried.is_empty() {
        return Err(Error::Toolchain("there are no web files, views or translations here to publish".to_owned()));
    }
    publisher.publish(carried, reporter)
}

/// Send the phones with a release build back to the files it was built with.
///
/// # Errors
///
/// As [`publish`], without the code or the frontend mattering.
pub fn revert(project: &Project, options: &Options, reporter: &dyn Reporter) -> Result<Published, Error> {
    let publisher = Publisher::of(project, &key_path(project)?, options)?;
    reporter.report(Event::Step {
        title: format!("Taking build {} back to the files it was built with", publisher.phone.build),
    });
    publisher.publish(Vec::new(), reporter)
}

/// What a debug build is told, for it to take updates when this computer's environment asks
/// (`LARANATIVE_TRY_UPDATES=1`).
pub(crate) fn try_env() -> Option<(&'static str, OsString)> {
    std::env::var_os(TRY).map(|value| (TRY_IN_BUILD, value))
}

/// What a build is told when the app has language files, for its first ones to build it again.
pub(crate) fn translations_env(project: &Project) -> Option<(&'static str, OsString)> {
    project.dir.join(LANG).is_dir().then(|| (LANG_IN_BUILD, "1".into()))
}

/// Write down that the app was built for `platform`, for updates to be published for it, if it has
/// them on. `code` is [`compiled`]'s digest, from before it was built.
///
/// # Errors
///
/// Returns an error when `native/updates.json` or `tauri.conf.json` can't be read or written.
pub(crate) fn record(
    project: &Project,
    platform: Platform,
    native_only: bool,
    code: Option<String>,
    reporter: &dyn Reporter,
) -> Result<(), Error> {
    let (Some(code), Some(mut config)) = (code, read(project)?) else { return Ok(()) };
    let conf = tauri_conf(project)?;
    let Some(build) = laranative_catalog::updates::build_number(&conf) else { return Ok(()) };
    let release = config.builds.entry(build).or_default();
    let before = release.clone();
    let built = match platform {
        Platform::Android => &mut release.android,
        Platform::Ios => &mut release.ios,
    };
    let rebuilt = built.as_ref().is_some_and(|built| *built != code);
    *built = Some(code);
    release.version = conf.get("version").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
    release.native_only = native_only;
    // (Both platforms' phones get the update, so one built with an older LaraNative keeps them out.)
    let other = match platform {
        Platform::Android => &before.ios,
        Platform::Ios => &before.android,
    };
    release.translations = takes_translations(project) && (other.is_none() || before.translations);
    if *release == before {
        return Ok(());
    }
    if rebuilt {
        reporter.report(Event::Warning {
            message: format!(
                "Build {build} was built before, with other code in it. If that one went out, its phones shouldn't \
                 have updates made for this one: give this its own number (`laranative version patch`, or `build`), \
                 build it again, and put native/{FILE} back as it was"
            ),
        });
    }
    write(project, &config, &format!("build {build} can have updates"), reporter)
}

/// A digest of the code that's compiled into the app, as it is now, if it has updates on: what its
/// pages count on being there. A change to it needs a new build, and a change to anything else
/// doesn't.
pub(crate) fn compiled_if_on(project: &Project, reporter: &dyn Reporter) -> Result<Option<String>, Error> {
    let Some(config) = read(project)? else { return Ok(None) };
    if is_loopback(&config.url) {
        reporter.report(Event::Warning {
            message: format!(
                "This release looks for updates at {}, which is the phone itself: that's for trying them. For the \
                 stores, run `laranative updates on` with where they'll be, and build it again",
                config.url
            ),
        });
    }
    compiled(project).map(Some)
}

/// Whether the app's LaraNative takes language files in an update: the first that does is the one
/// after 0.3.0, by the version its `Cargo.lock` has. (A Laravel Go app has its own compiled in.)
fn takes_translations(project: &Project) -> bool {
    let native = project.native_dir();
    let Some(lock) = native.ancestors().map(|dir| dir.join("Cargo.lock")).find(|lock| lock.is_file()) else {
        return false;
    };
    project.language == Language::Rust
        && std::fs::read_to_string(lock)
            .ok()
            .and_then(|lock| locked_version(&lock, RUNTIME))
            .is_some_and(|version| version > (0, 3, 0))
}

/// The version of the crate `name` in `lock`, a `Cargo.lock`.
fn locked_version(lock: &str, name: &str) -> Option<(u64, u64, u64)> {
    let mut lines = lock.lines();
    // (Cargo writes a package's version straight after its name.)
    lines.find(|line| line.strip_prefix("name = ").is_some_and(|found| found.trim_matches('"') == name))?;
    let version = lines.next()?.strip_prefix("version = ")?.trim_matches('"');
    let mut parts = version.split(['.', '-', '+']).map(|part| part.parse().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

fn compiled(project: &Project) -> Result<String, Error> {
    let is_code = |path: &Path| {
        path.extension().is_some_and(|extension| ["rs", "go", "sql"].iter().any(|code| extension == *code))
    };
    let mut files = Vec::new();
    match project.language {
        Language::Rust => {
            files.extend([project.dir.join("Cargo.toml"), project.dir.join("build.rs")]);
            collect(&project.dir.join("src"), &mut files)?;
            // (Beside a database, which isn't code.)
            let mut database = Vec::new();
            collect(&project.dir.join("database"), &mut database)?;
            files.extend(database.into_iter().filter(|path| is_code(path)));
        }
        Language::Go => {
            files.extend([project.dir.join("go.mod"), project.dir.join("go.sum")]);
            for entry in std::fs::read_dir(&project.dir).into_iter().flatten().flatten() {
                files.extend(Some(entry.path()).filter(|path| path.is_file() && is_code(path)));
            }
            let mut packages = Vec::new();
            for dir in project.go_dirs() {
                collect(&dir, &mut packages)?;
            }
            files.extend(packages.into_iter().filter(|path| is_code(path)));
            // Go embeds the app's views and language files...
            collect(&project.dir.join(VIEWS), &mut files)?;
            collect(&project.dir.join(LANG), &mut files)?;
        }
    }
    let native = project.native_dir();
    files.extend([native.join("Cargo.toml"), native.join("build.rs")]);
    collect(&native.join("src"), &mut files)?;
    collect(&native.join("capabilities"), &mut files)?;

    let mut digests = BTreeSet::new();
    for path in files.iter().filter(|path| path.is_file() && !is_test(project, path)) {
        // (Git on Windows may check out the same code with other line endings.)
        let code = read_file(path)?;
        let code: Vec<u8> = code
            .iter()
            .enumerate()
            .filter(|(at, byte)| !(**byte == b'\r' && code.get(at + 1) == Some(&b'\n')))
            .map(|(_, byte)| *byte)
            .collect();
        digests.insert(format!("{} {}\n", relative(&project.dir, path), sha256(&code)));
    }
    let digest = sha256(digests.into_iter().collect::<String>().as_bytes());
    Ok(digest[..16].to_owned())
}

/// Whether `path` is a Go test, which isn't in the app.
fn is_test(project: &Project, path: &Path) -> bool {
    project.language == Language::Go
        && path.file_name().is_some_and(|name| name.to_string_lossy().ends_with("_test.go"))
}

/// What publishes updates for a release build: its key, and where they go.
struct Publisher {
    key: SigningKey,
    phone: Phone,
    release: Release,
    dir: PathBuf,
    /// The folder is LaraNative's own, in `native/`.
    is_own: bool,
}

impl Publisher {
    /// The publisher for the build `options` say, with the key at `path`.
    fn of(project: &Project, path: &Path, options: &Options) -> Result<Self, Error> {
        let (config, key) = ready(project, path)?;
        let (build, release) = release(project, &config, options)?;
        let dir = options.to.clone().unwrap_or_else(|| project.native_dir().join(OUTPUT));
        if resolved(&dir).starts_with(resolved(&project.dir.join(PUBLIC))) {
            return Err(Error::Toolchain(format!(
                "`{}` is in the app's own public folder, so each update, and each release, would carry the ones \
                 before it: publish to another folder, and copy that to the web server",
                dir.display()
            )));
        }
        Ok(Self {
            key,
            phone: Phone { app: android::identifier(project)?, build, url: config.url, key: config.key },
            release,
            dir,
            is_own: options.to.is_none(),
        })
    }

    /// Publish an update with the files `carried`: where each goes in the app, and where it is now.
    /// With none, it's word to go back to the app's own.
    fn publish(&self, carried: Vec<(String, PathBuf)>, reporter: &dyn Reporter) -> Result<Published, Error> {
        let mut files = Vec::new();
        for (path, source) in &carried {
            files.push(File::new(path.as_str(), &read_file(source)?));
        }
        let mut manifest = Manifest {
            app: self.phone.app.clone(),
            build: self.phone.build,
            created: now(),
            built_in: files.is_empty(),
            files,
        };
        manifest.check().map_err(|error| Error::Toolchain(format!("this can't be an update: {error}")))?;

        // Its files first, and then what names them, for a web server that serves the folder as it
        // is...
        make_dir(&self.dir)?;
        if self.is_own {
            // Made here, for a web server: none of it is for Git.
            write_file(&self.dir.join(".gitignore"), b"*\n")?;
        }
        let mut added = 0;
        for (file, (_, source)) in manifest.files.iter().zip(&carried) {
            added += usize::from(self.add(file, source)?);
        }

        let path = self.dir.join(manifest_name(self.phone.build));
        let last = std::fs::read(&path).ok().and_then(|text| Manifest::open(&text, &self.phone).ok());
        let mut unchanged = false;
        if let Some((_, last)) = last {
            unchanged = last.files == manifest.files && last.built_in == manifest.built_in;
            // A phone never goes back to an older one, even if this computer's clock did...
            manifest.created = manifest.created.max(last.created.saturating_add(1));
        }
        if !unchanged {
            write_file(&path, manifest.sign(&self.key).as_bytes())?;
            reporter.report(Event::Created { path });
        }
        Ok(Published {
            build: self.phone.build,
            version: Some(self.release.version.clone()).filter(|version| !version.is_empty()),
            dir: self.dir.clone(),
            url: self.phone.manifest_url(),
            files: manifest.files.len(),
            bytes: manifest.files.iter().map(|file| file.size).sum(),
            added,
            unchanged,
        })
    }

    /// Put `file` in the folder, from `source`, if it isn't there yet.
    fn add(&self, file: &File, source: &Path) -> Result<bool, Error> {
        let target = self.dir.join(file.address());
        if std::fs::metadata(&target).is_ok_and(|metadata| metadata.len() == file.size) {
            return Ok(false);
        }
        let contents = read_file(source)?;
        if !file.holds(&contents) {
            return Err(Error::Toolchain(format!(
                "`{}` changed while it was being published: is the frontend being built somewhere else too? Publish \
                 again once that's done",
                source.display()
            )));
        }
        make_dir(&self.dir.join("files"))?;
        write_file(&target, &contents)?;
        Ok(true)
    }
}

fn make_dir(path: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(path).map_err(|source| Error::Write { path: path.to_owned(), source })
}

/// The updates' settings and the key that signs them, at `path`, once both are there and match.
fn ready(project: &Project, path: &Path) -> Result<(Config, SigningKey), Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    let config = read(project)?.ok_or_else(|| {
        Error::Toolchain(
            "the app doesn't have updates on: `laranative updates on https://example.com/updates` says where they'll \
             be, then a release build has them"
                .to_owned(),
        )
    })?;
    if !path.is_file() {
        return Err(Error::Toolchain(format!(
            "the key that signs this app's updates isn't at `{}`: copy it from the computer updates were turned on \
             on, or set {KEY_VARIABLE} to where it is",
            path.display()
        )));
    }
    let key = read_key(path)?;
    if key.public() != config.key {
        return Err(other_key(project, path));
    }
    Ok((config, key))
}

/// The release `options` are for.
fn release(project: &Project, config: &Config, options: &Options) -> Result<(u32, Release), Error> {
    match options.build {
        Some(build) => match config.builds.get(&build) {
            Some(release) => Ok((build, release.clone())),
            // (One that isn't written down, such as a debug build that tries them, is this code's.)
            None if options.force => {
                Ok((build, Release { translations: takes_translations(project), ..Release::default() }))
            }
            None => Err(Error::Toolchain(format!(
                "native/{FILE} has no build {build}: it has {}. A release build writes itself down there, to be kept \
                 in Git; if phones do have this one, with updates on, publish for it with --force",
                match &config.builds.keys().map(ToString::to_string).collect::<Vec<_>>()[..] {
                    [] => "none yet".to_owned(),
                    builds => builds.join(", "),
                }
            ))),
        },
        None => config.builds.last_key_value().map(|(build, release)| (*build, release.clone())).ok_or_else(|| {
            Error::Toolchain(
                "no release has been built since updates were turned on: phones only look for them with one that has \
                 (`laranative build android`, or `ios`)"
                    .to_owned(),
            )
        }),
    }
}

/// Check the code here is what `build` was built with, on each platform it was built for.
fn check_code(project: &Project, build: u32, release: &Release) -> Result<(), Error> {
    let now = compiled(project)?;
    let other: Vec<&str> = [("Android", &release.android), ("iOS", &release.ios)]
        .into_iter()
        .filter(|(_, code)| code.as_ref().is_some_and(|code| *code != now))
        .map(|(platform, _)| platform)
        .collect();
    if other.is_empty() {
        return Ok(());
    }
    let code = match project.language {
        Language::Rust => "Rust, in src/, database/ and native/",
        Language::Go => "Go, its views and translations, and native/",
    };
    Err(Error::Toolchain(format!(
        "the code compiled into build {build} for {} isn't what's here now ({code}). An update only changes the \
         frontend{}, so its pages would meet routes they weren't written for. Publish from the code that was released, \
         or build a new release; or, if the pages suit both, publish it with --force",
        other.join(" and "),
        if project.language == Language::Rust { " and views" } else { "" },
    )))
}

/// The files a release build carries that an update replaces: where each goes in the app, and where
/// it is now.
fn carried(project: &Project, release: &Release, reporter: &dyn Reporter) -> Result<Vec<(String, PathBuf)>, Error> {
    let public = project.dir.join(PUBLIC);
    let mut files = Vec::new();
    collect(&public, &mut files)?;
    // (A Laravel Go app's views and translations are in its code.)
    if project.language == Language::Rust {
        collect(&project.dir.join(VIEWS), &mut files)?;
        let mut translations = Vec::new();
        collect(&project.dir.join(LANG), &mut translations)?;
        if release.translations {
            files.append(&mut translations);
        } else if !translations.is_empty() {
            reporter.report(Event::Warning {
                message: "Left out lang/: this release was built with a LaraNative that takes no translations in an \
                          update, so its phones keep the ones they have"
                    .to_owned(),
            });
        }
    }
    // `public/storage`, linked to what the app has stored here, is this computer's and no phone's.
    // The rest of what's skipped is what a build leaves out too...
    for entry in std::fs::read_dir(&public).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
            reporter.report(Event::Info {
                message: format!("Left out public/{}, a link.", entry.file_name().to_string_lossy()),
            });
        }
    }
    let mut carried: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|path| (relative(&project.dir, &path), path))
        .filter(|(path, _)| path != "public/hot" && !(release.native_only && path.starts_with("public/build/")))
        .collect();
    carried.sort();
    Ok(carried)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// Every file in `dir` and below, but links and [`LITTER`].
fn collect(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), Error> {
    let unreadable = |source| Error::Read { path: dir.to_owned(), source };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(unreadable(error)),
    };
    for entry in entries {
        let entry = entry.map_err(unreadable)?;
        let kind = entry.file_type().map_err(unreadable)?;
        if kind.is_dir() {
            collect(&entry.path(), files)?;
        } else if kind.is_file() && !LITTER.iter().any(|litter| entry.file_name() == *litter) {
            files.push(entry.path());
        }
    }
    Ok(())
}

/// `path` from `dir`, with forward slashes, as updates name files.
fn relative(dir: &Path, path: &Path) -> String {
    let path = path.strip_prefix(dir).unwrap_or(path);
    path.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    std::fs::read(path).map_err(|source| Error::Read { path: path.to_owned(), source })
}

/// Write `path` whole or not at all: a web server may be serving it.
fn write_file(path: &Path, contents: &[u8]) -> Result<(), Error> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let partial = path.with_file_name(format!("{name}.partial"));
    std::fs::write(&partial, contents)
        .and_then(|()| std::fs::rename(&partial, path))
        .map_err(|source| Error::Write { path: path.to_owned(), source })
}

fn config_path(project: &Project) -> PathBuf {
    project.native_dir().join(FILE)
}

fn read(project: &Project) -> Result<Option<Config>, Error> {
    let path = config_path(project);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(Error::Read { path, source }),
    };
    let invalid = |message: String| Error::Manifest { path: path.clone(), message };
    let config: Config = serde_json::from_str(&text).map_err(|error| invalid(error.to_string()))?;
    check_url(&config.url).map_err(invalid)?;
    if !is_public_key(&config.key) {
        return Err(invalid("its key isn't one".to_owned()));
    }
    Ok(Some(config))
}

fn write(project: &Project, config: &Config, change: &str, reporter: &dyn Reporter) -> Result<(), Error> {
    let path = config_path(project);
    let json = serde_json::to_value(config)
        .map_err(|error| Error::Manifest { path: path.clone(), message: error.to_string() })?;
    write_file(&path, format!("{}\n", crate::links::pretty(&json)).as_bytes())?;
    reporter.report(Event::Updated { path, change: change.to_owned() });
    Ok(())
}

fn tauri_conf(project: &Project) -> Result<serde_json::Value, Error> {
    let path = project.native_dir().join("tauri.conf.json");
    serde_json::from_slice(&read_file(&path)?)
        .map_err(|error| Error::Manifest { path, message: format!("not JSON: {error}") })
}

/// Turn the runtime's `updates` feature on or off, in the phone app's crate.
fn set_feature(project: &Project, on: bool) -> Result<(), Error> {
    let path = native_manifest(project);
    let mut manifest: DocumentMut = read_manifest(&path)?;
    if manifest.get("dependencies").and_then(|dependencies| dependencies.get(RUNTIME)).is_none() {
        return Err(Error::Manifest { path, message: format!("it doesn't depend on {RUNTIME}") });
    }
    let before = manifest.to_string();
    set_dependency_feature(&mut manifest, RUNTIME, "updates", on);
    let after = manifest.to_string();
    if after == before { Ok(()) } else { write_file(&path, after.as_bytes()) }
}

/// Where the app's signing key is, or would be.
fn key_path(project: &Project) -> Result<PathBuf, Error> {
    if let Some(path) = std::env::var_os(KEY_VARIABLE).filter(|path| !path.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    let identifier = android::identifier(project)?;
    signing::key_dir(&identifier).map(|dir| dir.join("updates.key")).ok_or_else(|| {
        Error::Toolchain(format!("there's nowhere to keep `{identifier}`'s key: set {KEY_VARIABLE} to a file for it"))
    })
}

fn read_key(path: &Path) -> Result<SigningKey, Error> {
    let text = std::fs::read_to_string(path).map_err(|source| Error::Read { path: path.to_owned(), source })?;
    SigningKey::parse(&text)
        .map_err(|_| Error::Toolchain(format!("`{}` isn't a key that signs updates", path.display())))
}

/// Make the key that signs the app's updates, at `path`, and return its public half.
fn create_key(path: &Path, reporter: &dyn Reporter) -> Result<String, Error> {
    let unwritten = |source| Error::Write { path: path.to_owned(), source };
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        let made = !dir.is_dir();
        std::fs::create_dir_all(dir).map_err(unwritten)?;
        if made {
            signing::private(dir, 0o700)?;
        }
    }
    let (key, text) = SigningKey::generate()
        .map_err(|error| Error::Toolchain(format!("couldn't make a key to sign updates with: {error}")))?;
    laranative_dev_protocol::write_private(path, format!("{text}\n")).map_err(unwritten)?;
    reporter.report(Event::Created { path: path.to_owned() });
    Ok(key.public())
}

fn other_key(project: &Project, path: &Path) -> Error {
    Error::Toolchain(format!(
        "`{}` isn't the key this app's phones know, which is in {}: they'd refuse what it signs. Copy the app's own \
         there, or set {KEY_VARIABLE} to where it is",
        path.display(),
        config_path(project).display()
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::events::ignore;

    const URL: &str = "https://example.com/updates";

    /// An app with updates on, at version 1.2.3, and the key it's on with.
    struct App {
        dir: tempfile::TempDir,
        project: Project,
    }

    impl App {
        fn new() -> Self {
            Self::with(
                "Cargo.toml",
                "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[lib]\nname = \"app\"\n[dependencies]\nlaravel-rust = \"0.7\"\n",
            )
        }

        fn go() -> Self {
            Self::with("go.mod", "module demo\n\nrequire go.laravel.com v0.1.0\n")
        }

        fn with(manifest: &str, contents: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            for (path, contents) in [
                (manifest, contents),
                ("src/lib.rs", "pub mod routes;\n"),
                ("src/routes.rs", "// routes\n"),
                ("routes/web.go", "package routes\n"),
                ("database/migrations/create_notes.rs", "// notes\n"),
                ("database/database.sqlite", "a database"),
                ("public/build/manifest.json", "{}"),
                ("public/build/assets/app-1.js", "one()"),
                ("public/icon.png", "an icon"),
                ("public/.DS_Store", "litter"),
                ("public/hot", "http://127.0.0.1:5173"),
                ("resources/views/app.html", "<html></html>"),
                ("resources/js/app.ts", "one()"),
                (
                    "native/Cargo.toml",
                    "[package]\nname = \"demo-native\"\n\n[dependencies]\nlaranative-runtime = { version = \"0.3\", features = [\"tauri\"] }\n",
                ),
                ("native/src/lib.rs", "laranative_runtime::app! {}\n"),
                ("native/tauri.conf.json", "{\"identifier\":\"com.example.demo\",\"version\":\"1.2.3\"}"),
            ] {
                write_to(dir.path(), path, contents);
            }
            let project = Project::find(dir.path()).unwrap();
            let app = Self { dir, project };
            turn_on(&app.project, URL, &app.key(), &ignore()).unwrap();
            app
        }

        fn key(&self) -> PathBuf {
            self.dir.path().join("keys/updates.key")
        }

        fn write(&self, path: &str, contents: &str) {
            write_to(self.dir.path(), path, contents);
        }

        /// Build a release for `platform`, as far as updates see it.
        fn release(&self, platform: Platform, native_only: bool) {
            let code = compiled_if_on(&self.project, &ignore()).unwrap();
            record(&self.project, platform, native_only, code, &ignore()).unwrap();
        }

        fn publish(&self, options: &Options) -> Result<Published, Error> {
            publish_with(&self.project, &self.key(), options, &ignore())
        }

        fn revert(&self) -> Published {
            let publisher = Publisher::of(&self.project, &self.key(), &Options::default()).unwrap();
            publisher.publish(Vec::new(), &ignore()).unwrap()
        }

        /// What a phone with build 1002003 makes of what's in `dir`.
        fn phone(&self, dir: &Path) -> Manifest {
            let key = read(&self.project).unwrap().unwrap().key;
            let phone = Phone { app: "com.example.demo".to_owned(), build: 1_002_003, url: URL.to_owned(), key };
            let (_, manifest) = Manifest::open(&std::fs::read(dir.join("1002003.json")).unwrap(), &phone).unwrap();
            for file in &manifest.files {
                assert!(file.holds(&std::fs::read(dir.join(file.address())).unwrap()), "{}", file.path);
            }
            manifest
        }
    }

    fn write_to(dir: &Path, path: &str, contents: &str) {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn paths(manifest: &Manifest) -> Vec<&str> {
        manifest.files.iter().map(|file| file.path.as_str()).collect()
    }

    #[test]
    fn turning_updates_on_makes_a_key_and_keeps_it() {
        let app = App::new();
        let manifest = || std::fs::read_to_string(app.dir.path().join("native/Cargo.toml")).unwrap();
        assert!(manifest().contains(r#"features = ["tauri", "updates"]"#), "{}", manifest());
        let first = read(&app.project).unwrap().unwrap();
        assert_eq!(first.url, URL);
        assert_eq!(read_key(&app.key()).unwrap().public(), first.key);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(app.key()).unwrap().permissions().mode() & 0o777, 0o600);
        }

        // Moved to another web server, the app's phones still know the key, and its builds stay...
        app.release(Platform::Android, false);
        let moved = turn_on(&app.project, "https://cdn.example.com/", &app.key(), &ignore()).unwrap();
        assert_eq!((moved.config.url.as_str(), &moved.config.key), ("https://cdn.example.com", &first.key));
        assert_eq!(moved.config.builds.len(), 1);
        // ...from a computer without it too...
        let elsewhere = app.dir.path().join("elsewhere/updates.key");
        let moved = turn_on(&app.project, URL, &elsewhere, &ignore()).unwrap();
        assert_eq!((moved.config.key, moved.key), (first.key.clone(), None));
        assert!(!elsewhere.exists());
        // ...but not from one with another.
        create_key(&elsewhere, &ignore()).unwrap();
        let error = turn_on(&app.project, URL, &elsewhere, &ignore()).unwrap_err();
        assert!(error.to_string().contains("isn't the key this app's phones know"), "{error}");
        assert!(turn_on(&app.project, "http://example.com", &app.key(), &ignore()).is_err());

        off(&app.project, &ignore()).unwrap();
        assert!(!manifest().contains("updates"), "{}", manifest());
        assert!(read(&app.project).unwrap().is_none() && app.key().is_file());
        off(&app.project, &ignore()).unwrap();
        // On again, with the same key.
        turn_on(&app.project, URL, &app.key(), &ignore()).unwrap();
        assert_eq!(read(&app.project).unwrap().unwrap().key, first.key);
    }

    #[test]
    fn an_update_is_the_web_files_and_views_a_build_carries() {
        let app = App::new();
        app.release(Platform::Android, false);
        #[cfg(unix)]
        std::os::unix::fs::symlink(app.dir.path().join("database"), app.dir.path().join("public/storage")).unwrap();

        let published = app.publish(&Options::default()).unwrap();
        let dir = app.dir.path().join("native/updates");
        assert_eq!((published.build, published.version.as_deref()), (1_002_003, Some("1.2.3")));
        assert_eq!((published.files, published.added, published.unchanged), (4, 4, false));
        assert_eq!(published.url, "https://example.com/updates/1002003.json");
        assert_eq!(published.dir, app.project.native_dir().join("updates"));
        assert_eq!(std::fs::read_to_string(dir.join(".gitignore")).unwrap(), "*\n");
        let first = app.phone(&dir);
        assert_eq!(
            paths(&first),
            [
                "public/build/assets/app-1.js",
                "public/build/manifest.json",
                "public/icon.png",
                "resources/views/app.html"
            ]
        );

        // Again, with nothing changed, and then with one file that has...
        assert!(app.publish(&Options::default()).unwrap().unchanged);
        assert_eq!(app.phone(&dir), first);
        app.write("public/build/assets/app-1.js", "two()");
        let published = app.publish(&Options::default()).unwrap();
        assert_eq!((published.files, published.added, published.unchanged), (4, 1, false));
        let second = app.phone(&dir);
        assert!(second.created > first.created);
        // ...what phones may still be downloading is still there...
        for file in &first.files {
            assert!(dir.join(file.address()).is_file());
        }
        // ...and then the app's own files are wanted back.
        let reverted = app.revert();
        assert_eq!((reverted.files, reverted.added), (0, 0));
        let back = app.phone(&dir);
        assert!(back.built_in && back.files.is_empty() && back.created > second.created);

        // To a folder of someone's own, it's only the update.
        let to = app.dir.path().join("site/updates");
        app.publish(&Options { to: Some(to.clone()), ..Options::default() }).unwrap();
        assert_eq!(app.phone(&to).files, second.files);
        assert!(!to.join(".gitignore").exists());
        // ...and never one the app carries.
        let inside = Options { to: Some(app.dir.path().join("public/updates")), ..Options::default() };
        assert!(app.publish(&inside).unwrap_err().to_string().contains("the app's own public folder"));
    }

    #[test]
    fn a_native_only_builds_update_has_no_frontend() {
        let app = App::new();
        app.release(Platform::Ios, true);
        app.publish(&Options::default()).unwrap();
        let manifest = app.phone(&app.dir.path().join("native/updates"));
        assert_eq!(paths(&manifest), ["public/icon.png", "resources/views/app.html"]);
    }

    #[test]
    fn an_update_suits_the_code_in_the_build() {
        let app = App::new();
        let error = app.publish(&Options::default()).unwrap_err();
        assert!(error.to_string().contains("no release has been built"), "{error}");
        app.release(Platform::Android, false);
        app.release(Platform::Ios, false);

        // The frontend and views may change, and so may what isn't in the app...
        app.write("resources/js/app.ts", "two()");
        app.write("resources/views/app.html", "<html lang=\"en\"></html>");
        app.write("database/database.sqlite", "more in it");
        app.write("src/routes.rs", "// routes\r\n");
        app.publish(&Options::default()).unwrap();
        // ...but not the code its routes are in.
        for path in ["src/routes.rs", "database/migrations/create_users.rs", "native/src/lib.rs", "Cargo.toml"] {
            let path = app.dir.path().join(path);
            let before = std::fs::read_to_string(&path).ok();
            std::fs::write(&path, format!("{}# changed\n", before.clone().unwrap_or_default())).unwrap();
            let error = app.publish(&Options::default()).unwrap_err().to_string();
            assert!(error.contains("build 1002003 for Android and iOS isn't what's here now"), "{error}");
            app.publish(&Options { force: true, ..Options::default() }).unwrap();
            match before {
                Some(before) => std::fs::write(&path, before).unwrap(),
                None => std::fs::remove_file(&path).unwrap(),
            }
        }
        app.publish(&Options::default()).unwrap();

        // The next release is the one updates are for, unless it's said...
        app.write("native/tauri.conf.json", "{\"identifier\":\"com.example.demo\",\"version\":\"1.2.4\"}");
        app.write("src/routes.rs", "// more routes\n");
        app.release(Platform::Android, false);
        assert_eq!(app.publish(&Options::default()).unwrap().build, 1_002_004);
        let earlier = Options { build: Some(1_002_003), ..Options::default() };
        assert!(app.publish(&earlier).unwrap_err().to_string().contains("isn't what's here now"));
        assert_eq!(app.publish(&Options { force: true, ..earlier }).unwrap().build, 1_002_003);
        // ...and one that isn't written down has to be forced.
        let unknown = Options { build: Some(7), ..Options::default() };
        let error = app.publish(&unknown).unwrap_err().to_string();
        assert!(error.contains("no build 7: it has 1002003, 1002004"), "{error}");
        assert_eq!(app.publish(&Options { force: true, ..unknown }).unwrap().version, None);
    }

    #[test]
    fn an_update_has_the_translations_a_release_takes() {
        let app = App::new();
        app.write("lang/es.json", r#"{"Save":"Guardar"}"#);
        let runtime = |version: &str| {
            let lock = format!("[[package]]\nname = \"laranative-runtime\"\nversion = \"{version}\"\n");
            app.write("Cargo.lock", &lock);
        };
        let publish = || {
            let told = Mutex::new(Vec::new());
            publish_with(&app.project, &app.key(), &Options::default(), &|event| told.lock().unwrap().push(event))
                .unwrap();
            let warned = told
                .into_inner()
                .unwrap()
                .iter()
                .any(|event| matches!(event, Event::Warning { message } if message.starts_with("Left out lang/")));
            (app.phone(&app.dir.path().join("native/updates")).replaces(LANG), warned)
        };

        // A phone with 0.3 refuses an update that has them, so it isn't given them...
        runtime("0.3.0");
        app.release(Platform::Android, false);
        assert_eq!(publish(), (false, true));
        // ...whatever LaraNative the app has by the time it's published...
        runtime("0.4.0");
        assert_eq!(publish(), (false, true));
        // ...until a release has it, and translations are nothing its code counts on.
        app.release(Platform::Android, false);
        app.write("lang/es.json", r#"{"Save":"Guarda"}"#);
        assert_eq!(publish(), (true, false));
        // An iOS build of it with an older LaraNative keeps them out of both platforms' update...
        runtime("0.3.0");
        app.release(Platform::Ios, false);
        assert_eq!(publish(), (false, true));
        runtime("0.4.0");
        app.release(Platform::Android, false);
        assert_eq!(publish(), (false, true));
        // ...until the next one. A build that isn't written down is taken to be this code's.
        let mut config = read(&app.project).unwrap().unwrap();
        config.builds.clear();
        app.write("native/updates.json", &serde_json::to_string(&config).unwrap());
        app.publish(&Options { build: Some(1_002_003), force: true, ..Options::default() }).unwrap();
        assert!(app.phone(&app.dir.path().join("native/updates")).replaces(LANG));
        assert_eq!(translations_env(&app.project), Some((LANG_IN_BUILD, "1".into())));
    }

    #[test]
    fn a_go_apps_views_are_in_its_code() {
        let app = App::go();
        app.release(Platform::Android, false);
        app.publish(&Options::default()).unwrap();
        let manifest = app.phone(&app.dir.path().join("native/updates"));
        assert!(!manifest.replaces(VIEWS) && manifest.replaces(PUBLIC));
        app.write("routes/web_test.go", "package routes\n");
        app.write("resources/js/app.ts", "two()");
        app.publish(&Options::default()).unwrap();
        app.write("lang/es.json", "{}");
        assert!(app.publish(&Options::default()).unwrap_err().to_string().contains("its views and translations"));
        std::fs::remove_dir_all(app.dir.path().join("lang")).unwrap();
        app.publish(&Options::default()).unwrap();
        app.write("resources/views/app.html", "<html lang=\"en\"></html>");
        assert!(app.publish(&Options::default()).unwrap_err().to_string().contains("its views"));
    }

    #[test]
    fn building_the_same_number_again_with_other_code_says_so() {
        let app = App::new();
        let told = Mutex::new(Vec::new());
        let build = || {
            told.lock().unwrap().clear();
            let code = compiled_if_on(&app.project, &ignore()).unwrap();
            record(&app.project, Platform::Android, false, code, &|event| told.lock().unwrap().push(event)).unwrap();
            told.lock().unwrap().clone()
        };
        assert!(matches!(&build()[..], [Event::Updated { .. }]));
        assert_eq!(build(), []);
        app.write("src/routes.rs", "// more routes\n");
        assert!(matches!(&build()[..], [Event::Warning { .. }, Event::Updated { .. }]));

        // With updates off, a release is as it always was.
        off(&app.project, &ignore()).unwrap();
        assert_eq!(build(), []);
        assert!(!app.dir.path().join("native/updates.json").exists());
    }

    #[test]
    fn an_app_with_nothing_to_publish_says_so() {
        let app = App::new();
        app.release(Platform::Android, false);
        std::fs::remove_dir_all(app.dir.path().join("public")).unwrap();
        std::fs::remove_dir_all(app.dir.path().join("resources/views")).unwrap();
        assert!(
            app.publish(&Options::default()).unwrap_err().to_string().contains("no web files, views or translations")
        );
        assert!(!app.dir.path().join("native/updates").exists());
    }
}
