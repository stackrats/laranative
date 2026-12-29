//! A LaraNative phone app's build script, so an app's `native/build.rs` is one line and what
//! LaraNative changes in it comes with this crate's version:
//!
//! ```text
//! // native/build.rs: a Laravel Rust app's...
//! fn main() {
//!     laranative_build::rust_app();
//! }
//! // ...or a Laravel Go app's
//! fn main() {
//!     laranative_build::go_app();
//! }
//! ```
//!
//! Both run Tauri's build, and rebuild the phone app when the web files and views it carries
//! change. [`go_app`] also builds the Laravel Go app (`../phone`, a `main` package with
//! `laranative.com/go/phone`) as a C library for the platform Cargo builds for, and tells the
//! crate where it is as `LARANATIVE_APP_LIBRARY`, for `laranative_runtime::built_library!()`:
//!
//! - **Android**: a shared library, with the NDK's clang for cgo (`NDK_HOME`, as Tauri has it), put
//!   where Gradle packages the app's libraries; `LARANATIVE_APP_LIBRARY` is its name.
//! - **iOS**, on a Mac with Xcode: a static archive, with Xcode's clang for the iPhone or its
//!   simulator, linked into the app's own library, where `built_library!()` finds its functions.
//! - **This computer**, for the dev server and desktop: a shared library in Cargo's output;
//!   `LARANATIVE_APP_LIBRARY` is its path.
//!
//! `GO` names the Go command when it isn't `go` on the `PATH` (or the newest in `~/sdk`).
//!
//! Both build the app's `NATIVE_*` settings in, from its `.env` and the build's own environment, as
//! Vite builds `VITE_*` into a page: a phone app has no `.env` of its own, so these are its
//! settings, such as `NATIVE_SERVER_URL`, with its languages, `APP_LOCALE` and
//! `APP_FALLBACK_LOCALE`. Nothing else goes with the app: keep secrets in other keys.
//!
//! Both link the app's plugins (the crates its `native/Cargo.toml` depends on whose build script is
//! [`plugin`]): on Android, Tauri's build includes each one's Android library in the app's Gradle
//! build; on iOS, they build each one's Swift package from a copy in the build's output, never in
//! the plugin's own folder, and link it, with the list of what each exports, which LaraNative's
//! bridge registers as the app starts.
//!
//! A plugin's own build script is [`plugin`], with this crate's default features off:
//!
//! ```text
//! // build.rs of laranative-plugin-battery-saver, with
//! // [build-dependencies] laranative-build = { version = "0.1", default-features = false }
//! fn main() {
//!     laranative_build::plugin();
//! }
//! ```
#![cfg_attr(not(feature = "app"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::process::Command;

use laranative_catalog::manifest::{self, Manifest};
use laranative_catalog::updates;

/// The Go app's library, on a phone: its name, which the app's own libraries are searched for.
pub const ANDROID_LIBRARY: &str = "libgoapp.so";

/// A Laravel Rust app's phone crate: Tauri's build, its plugins, and a rebuild when the web files,
/// views and language files it carries change.
#[cfg(feature = "app")]
pub fn rust_app() {
    watch_bundle();
    watch_translations();
    phone_settings();
    phone_updates();
    link_plugins();
    check_verifier();
    tauri_build::build();
}

/// A Laravel Go app's phone crate: [`rust_app`]'s, and the Go app built beside this crate for the
/// platform Cargo builds for.
///
/// # Panics
///
/// When Go or the NDK can't be found, or the app doesn't build: a build script has no other way to
/// fail, and the message says what to fix.
#[cfg(feature = "app")]
pub fn go_app() {
    watch_bundle();
    phone_settings();
    phone_updates();
    link_plugins();
    // A Laravel Go app embeds its views, so its release build doesn't carry them twice
    // (`laranative_runtime::app!`)...
    println!("cargo::rustc-cfg=laranative_embedded_views");
    build_go_app();
    tauri_build::build();
}

/// A LaraNative plugin's build script, in its crate: `laranative-plugin-<name>`, with `links` the
/// same, and its manifest, `laranative-plugin.toml`, beside its `Cargo.toml`.
///
/// It checks the manifest, and tells the build of the app that depends on the crate where the
/// plugin is: Tauri's build includes its Android library in the app's Gradle build, and the app's
/// own build script ([`rust_app`], [`go_app`]) links its Swift package on iOS.
///
/// # Panics
///
/// When the manifest is missing or doesn't hold together, or the crate isn't named after the
/// plugin: a build script has no other way to fail, and the message says what to fix.
pub fn plugin() {
    let dir = PathBuf::from(var("CARGO_MANIFEST_DIR"));
    println!("cargo::rerun-if-changed={}", dir.join(manifest::FILE).display());
    let manifest = Manifest::read(&dir).unwrap_or_else(|error| panic!("{error}"));
    let name = manifest.crate_name();
    assert!(
        var("CARGO_PKG_NAME") == name,
        "the plugin `{}`'s crate is named `{name}`, after it: change its Cargo.toml's name, or the manifest's",
        manifest.name
    );
    assert!(
        std::env::var("CARGO_MANIFEST_LINKS").is_ok_and(|links| links == name),
        "the plugin `{}`'s Cargo.toml says `links = \"{name}\"`, so the app's build finds it",
        manifest.name
    );
    if let Some(project) = &manifest.android.project {
        assert!(dir.join(project).is_dir(), "the plugin `{}` has no Android library at {project}", manifest.name);
        // ...which Tauri's build includes in the app's Gradle build, as `:laranative-plugin-<name>`.
        if var("CARGO_CFG_TARGET_OS") == "android" {
            println!("cargo::metadata=android_library_path={}", dir.join(project).display());
        }
    }
    if let Some(package) = &manifest.ios.package {
        assert!(
            dir.join(package).join("Package.swift").is_file(),
            "the plugin `{}` has no Swift package at {package}",
            manifest.name
        );
    }
    println!("cargo::metadata=laranative_plugin={}", dir.display());
}

/// The plugins the app's crate depends on, by what their build scripts ([`plugin`]) said: each
/// one's manifest and folder, by name.
fn plugins() -> Vec<(Manifest, PathBuf)> {
    let mut plugins: Vec<(Manifest, PathBuf)> = std::env::vars()
        .filter(|(key, _)| key.starts_with("DEP_") && key.ends_with("_LARANATIVE_PLUGIN"))
        .map(|(key, dir)| {
            println!("cargo::rerun-if-env-changed={key}");
            let dir = PathBuf::from(dir);
            (Manifest::read(&dir).unwrap_or_else(|error| panic!("{error}")), dir)
        })
        .collect();
    plugins.sort_by(|(one, _), (other, _)| one.name.cmp(&other.name));
    plugins
}

/// On iOS, build and link each plugin's Swift package, and the list of what each exports, which the
/// bridge registers as the app starts, in order of their names. (On Android, Tauri's build includes
/// their libraries, and the bridge finds them by `ServiceLoader`.)
///
/// Each package is built from a copy in this build's output (`OUT_DIR`), with the plugin interface
/// beside it as `.laranative`: the plugin's own folder, which may be Cargo's shared cache of
/// crates, or read-only, is only read, and two builds at once don't write over each other.
#[cfg(feature = "app")]
fn link_plugins() {
    let plugins = plugins();
    let Some(ios) = Ios::for_target(&var("TARGET")) else { return };
    let linked: Vec<&(Manifest, PathBuf)> =
        plugins.iter().filter(|(manifest, _)| manifest.ios.package.is_some()).collect();
    if !linked.is_empty() {
        // The plugin interface each package builds against: the bridge's `LaraNative` package...
        let interface = std::env::var("DEP_TAURI_PLUGIN_LARANATIVE_IOS_API").map(PathBuf::from).unwrap_or_else(|_| {
            panic!("the app's native/Cargo.toml depends on tauri-plugin-laranative itself, for its plugins' Swift")
        });
        println!("cargo::rerun-if-changed={}", interface.display());
        let staged = PathBuf::from(var("OUT_DIR")).join("laranative-plugins");
        for (manifest, dir) in &linked {
            let source = dir.join(manifest.ios.package.as_deref().unwrap_or_default());
            println!("cargo::rerun-if-changed={}", source.join("Package.swift").display());
            println!("cargo::rerun-if-changed={}", source.join("Sources").display());
            let package = staged.join(&manifest.name);
            if let Err(error) = stage_package(&source, &interface, &package) {
                panic!(
                    "couldn't copy the plugin `{}`'s Swift package to {}: {error}",
                    manifest.name,
                    package.display()
                );
            }
            #[cfg(target_os = "macos")]
            tauri_utils::build::link_apple_library(manifest.ios.product.as_deref().unwrap_or_default(), &package);
        }
    }
    let entries: Vec<(String, String)> =
        linked.iter().map(|(manifest, _)| (manifest.name.clone(), manifest.ios_entry())).collect();
    link_plugin_list(&ios, &entries);
}

/// Copy the Swift package `source` to `package`, with the plugin interface, `interface`, in it as
/// `.laranative`, where the package's `Package.swift` looks for it.
fn stage_package(source: &Path, interface: &Path, package: &Path) -> std::io::Result<()> {
    copy_if_changed(source, package)?;
    copy_if_changed(interface, &package.join(".laranative"))
}

/// The C lists of the plugins' entries and names, which `tauri-plugin-laranative` calls
/// `laranative_plugin_entries` and `laranative_plugin_names` for: each entry makes its plugin's
/// `NativePlugin`. Even with no plugins, the bridge looks for them.
fn plugin_list(plugins: &[(String, String)]) -> String {
    let mut c = String::from(
        "// The plugins this app links, by name, which LaraNative's bridge registers as the app starts.\n// laranative-build writes it.\ntypedef void *(*laranative_plugin_entry)(void);\n",
    );
    for (_, entry) in plugins {
        c.push_str(&format!("extern void *{entry}(void);\n"));
    }
    c.push_str("static const laranative_plugin_entry entries[] = {\n");
    for (_, entry) in plugins {
        c.push_str(&format!("    {entry},\n"));
    }
    c.push_str("    0,\n};\nconst laranative_plugin_entry *laranative_plugin_entries(void) { return entries; }\n");
    c.push_str("static const char *const names[] = {\n");
    for (name, _) in plugins {
        c.push_str(&format!("    \"{name}\",\n"));
    }
    c.push_str("    0,\n};\nconst char *const *laranative_plugin_names(void) { return names; }\n");
    c
}

#[cfg(feature = "app")]
fn link_plugin_list(ios: &Ios, entries: &[(String, String)]) {
    let out = PathBuf::from(var("OUT_DIR"));
    let source = out.join("laranative_plugins.c");
    let object = out.join("laranative_plugins.o");
    let library = out.join("liblaranative_plugins.a");
    std::fs::write(&source, plugin_list(entries)).expect("couldn't write the plugins' list");
    let clang = xcrun(&["--sdk", ios.sdk, "--find", "clang"]);
    let mut command = Command::new(clang);
    command.args(ios.flags()).args(["-O2", "-c", "-o"]).arg(&object).arg(&source);
    run(command, "compiling the plugins' list");
    let _ = std::fs::remove_file(&library);
    let mut archive = Command::new("xcrun");
    archive.args(["ar", "rcs"]).arg(&library).arg(&object);
    run(archive, "archiving the plugins' list");
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=static=laranative_plugins");
}

fn run(mut command: Command, what: &str) {
    let output = command.output().unwrap_or_else(|error| panic!("{what} failed: {error}"));
    assert!(output.status.success(), "{what} failed:\n{}", String::from_utf8_lossy(&output.stderr));
}

/// Copy the folder `from` to `to`, leaving files that are the same as they are, so a build that
/// watches `to` doesn't start again; and taking away what `from` no longer has, but for Swift's
/// own (its build output, and the versions it resolved) and the interface put in `.laranative`.
fn copy_if_changed(from: &Path, to: &Path) -> std::io::Result<()> {
    const NOT_COPIED: &[&str] = &[".build", ".swiftpm", ".laranative"];
    const KEPT: &[&str] = &[".build", ".swiftpm", ".laranative", "Package.resolved"];
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(to)? {
        let entry = entry?;
        let name = entry.file_name();
        if !from.join(&name).exists() && !KEPT.iter().any(|kept| name == *kept) {
            if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(entry.path())?;
            } else {
                std::fs::remove_file(entry.path())?;
            }
        }
    }
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if NOT_COPIED.iter().any(|skipped| name == *skipped) {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type()?.is_dir() {
            copy_if_changed(&entry.path(), &target)?;
        } else {
            let contents = std::fs::read(entry.path())?;
            if std::fs::read(&target).ok().as_deref() != Some(&contents[..]) {
                // (A copy of a read-only file is the build's to change.)
                let _ = std::fs::remove_file(&target);
                std::fs::write(&target, contents)?;
            }
        }
    }
    Ok(())
}

/// The prefix of the settings that go with the phone app.
pub const PHONE_PREFIX: &str = "NATIVE_";

/// Laravel's own settings that go with it too: the language the app speaks, and the one for what
/// that hasn't got.
const LOCALES: [&str; 2] = ["APP_LOCALE", "APP_FALLBACK_LOCALE"];

fn is_for_the_phone(key: &str) -> bool {
    key.starts_with(PHONE_PREFIX) || LOCALES.contains(&key)
}

/// The app's settings for the phone, `NATIVE_*` and [`LOCALES`], from its `.env` and then the
/// build's environment, which comes first, as Laravel's `env()` has it: as
/// `LARANATIVE_PHONE_SETTINGS`, JSON pairs, for the shell to give the app's Laravel as it starts.
fn phone_settings() {
    let env = Path::new(&var("CARGO_MANIFEST_DIR")).join("../.env");
    println!("cargo::rerun-if-changed={}", env.display());
    let file = std::fs::read_to_string(&env).unwrap_or_default();
    let settings = phone_settings_from(&file, std::env::vars());
    for (key, _) in &settings {
        println!("cargo::rerun-if-env-changed={key}");
    }
    let json = serde_json::to_string(&settings).unwrap_or_else(|_| "[]".to_owned());
    println!("cargo::rustc-env=LARANATIVE_PHONE_SETTINGS={json}");
}

/// The phone's settings in `file`, a `.env`, with `environment`'s over them, in order.
fn phone_settings_from(file: &str, environment: impl Iterator<Item = (String, String)>) -> Vec<(String, String)> {
    let mut settings: Vec<(String, String)> = Vec::new();
    let mut set = |key: String, value: String| match settings.iter_mut().find(|(kept, _)| *kept == key) {
        Some(kept) => kept.1 = value,
        None => settings.push((key, value)),
    };
    for line in file.lines() {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        if !is_for_the_phone(key) {
            continue;
        }
        let value = value.trim();
        let value = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split(quote).next().unwrap_or_default(),
            _ => value.split(" #").next().unwrap_or_default().trim_end(),
        };
        set(key.to_owned(), value.to_owned());
    }
    for (key, value) in environment {
        if is_for_the_phone(&key) {
            set(key, value);
        }
    }
    settings
}

/// Where the app looks for updates over the air, from its `native/updates.json` (`laranative
/// updates on`): as `LARANATIVE_UPDATES`, for the shell. A debug build, which runs what's on this
/// computer, takes none, unless [`updates::TRY`] is set.
#[cfg(feature = "app")]
fn phone_updates() {
    let native = PathBuf::from(var("CARGO_MANIFEST_DIR"));
    let (updates, conf) = (native.join(updates::FILE), native.join("tauri.conf.json"));
    // (Cargo builds again each time while a file it watches is missing: until there's one, it's the
    // crate's own manifest that says, as turning updates on changes that too.)
    if !updates.is_file() {
        println!("cargo::rerun-if-changed={}", native.join("Cargo.toml").display());
        return;
    }
    println!("cargo::rerun-if-changed={}", updates.display());
    println!("cargo::rerun-if-changed={}", conf.display());
    let tries = [updates::TRY, updates::TRY_IN_BUILD].iter().any(|variable| {
        println!("cargo::rerun-if-env-changed={variable}");
        std::env::var_os(variable).is_some_and(|value| value == "1")
    });
    let updates = std::fs::read_to_string(updates).unwrap_or_default();
    let conf = std::fs::read_to_string(conf).unwrap_or_default();
    let phone = phone_updates_from(&updates, &conf).unwrap_or_else(|error| panic!("native/updates.json: {error}"));
    if tries || var("PROFILE") == "release" {
        println!("cargo::rustc-env=LARANATIVE_UPDATES={phone}");
    }
}

/// What the phone needs of `updates`, the app's `updates.json`, and `conf`, its `tauri.conf.json`:
/// checked here, as an app that went out unable to find its updates could never be told.
fn phone_updates_from(updates: &str, conf: &str) -> Result<String, String> {
    let config: updates::Config = serde_json::from_str(updates).map_err(|error| error.to_string())?;
    updates::check_url(&config.url)?;
    let conf: serde_json::Value = serde_json::from_str(conf).map_err(|error| format!("tauri.conf.json: {error}"))?;
    let app = conf.get("identifier").and_then(serde_json::Value::as_str).ok_or("tauri.conf.json has no identifier")?;
    let build = updates::build_number(&conf)
        .ok_or("tauri.conf.json has no build number: give it a version such as 1.2.3 (`laranative version`)")?;
    let phone = updates::Phone { app: app.to_owned(), build, url: config.url, key: config.key };
    serde_json::to_string(&phone).map_err(|error| error.to_string())
}

/// What checks HTTPS certificates on Android, and its Kotlin: the versions LaraNative sets up as an
/// app starts (`laranative-runtime`'s `https.rs`) and carries (the bridge plugin's
/// `CertificateVerifier.kt`).
const VERIFIER: [(&str, &str); 2] =
    [("rustls-platform-verifier", "0.7."), ("rustls-platform-verifier-android", "0.2.")];

/// Say so when the app has another version of the certificate verifier, from a `Cargo.lock` that's
/// older than LaraNative's, or newer: it's never set up, and the first HTTPS call would panic, on
/// Android alone.
#[cfg(feature = "app")]
fn check_verifier() {
    if var("CARGO_CFG_TARGET_OS") != "android" {
        return;
    }
    let native = PathBuf::from(var("CARGO_MANIFEST_DIR"));
    let Some(lock) = native.ancestors().map(|dir| dir.join("Cargo.lock")).find(|lock| lock.is_file()) else { return };
    println!("cargo::rerun-if-changed={}", lock.display());
    // (One's enough to say: the crate and its Kotlin come together.)
    if let Some((name, version)) = other_verifiers(&std::fs::read_to_string(lock).unwrap_or_default()).first() {
        println!(
            "cargo::warning=HTTPS calls from the app's Rust may crash on Android: Cargo.lock has {name} {version}, \
             which this LaraNative doesn't set up. If it's an old one, run `cargo update reqwest {name}@{version}`; \
             if it's newer, update LaraNative"
        );
    }
}

/// The versions of the certificate verifier in `lock`, a `Cargo.lock`, that LaraNative doesn't set up.
fn other_verifiers(lock: &str) -> Vec<(&str, &str)> {
    let mut lines = lock.lines();
    let mut others = Vec::new();
    // (Cargo writes a package's version straight after its name.)
    while let Some(line) = lines.next() {
        let Some(name) = line.strip_prefix("name = ").map(|name| name.trim_matches('"')) else { continue };
        let Some((_, works)) = VERIFIER.iter().find(|(verifier, _)| *verifier == name) else { continue };
        let version = lines.next().and_then(|line| line.strip_prefix("version = ")).unwrap_or_default();
        let version = version.trim_matches('"');
        if !version.starts_with(works) {
            others.push((name, version));
        }
    }
    others
}

/// The web files and views the phone app carries, from `../public` and `../resources/views`.
fn watch_bundle() {
    println!("cargo::rerun-if-changed=../public");
    println!("cargo::rerun-if-changed=../resources/views");
    println!("cargo::rustc-check-cfg=cfg(laranative_embedded_views, laranative_lang)");
    native_only_public();
}

/// The language files the phone app carries, from `../lang`, which an app has once it's translated:
/// `laranative_lang` has `laranative_runtime::app!` carry them. (A Laravel Go app compiles its own
/// in.)
fn watch_translations() {
    if PathBuf::from(var("CARGO_MANIFEST_DIR")).join("..").join(updates::LANG).is_dir() {
        println!("cargo::rerun-if-changed=../{}", updates::LANG);
        println!("cargo::rustc-cfg=laranative_lang");
    } else {
        println!("cargo::rerun-if-env-changed={}", updates::LANG_IN_BUILD);
    }
}

/// A native-only app (`--native-only`, the crate's `native-only` feature) carries the web files its
/// screens show, such as images, but not the frontend's build, which nothing shows without a
/// webview: `../public` without `build/`, Vite's `hot`, or links (`public/storage`), copied to
/// `$OUT_DIR/public`, which `laranative_runtime::app!` carries.
fn native_only_public() {
    if std::env::var_os("CARGO_FEATURE_NATIVE_ONLY").is_none() {
        return;
    }
    let public = PathBuf::from(var("CARGO_MANIFEST_DIR")).join("../public");
    let out = PathBuf::from(var("OUT_DIR")).join("public");
    let _ = std::fs::remove_dir_all(&out);
    if let Err(error) = std::fs::create_dir_all(&out).and_then(|()| copy_public(&public, &out, true)) {
        panic!("LaraNative couldn't copy {} for a native-only build: {error}", public.display());
    }
}

fn copy_public(from: &Path, to: &Path, top: bool) -> std::io::Result<()> {
    let Ok(entries) = std::fs::read_dir(from) else { return Ok(()) };
    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        let name = entry.file_name();
        if kind.is_symlink() || (top && (name == "build" || name == "hot")) {
            continue;
        }
        let target = to.join(&name);
        if kind.is_dir() {
            std::fs::create_dir_all(&target)?;
            copy_public(&entry.path(), &target, false)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn build_go_app() {
    let native = PathBuf::from(var("CARGO_MANIFEST_DIR"));
    let app = native.join("..");
    let target = var("TARGET");
    let out = PathBuf::from(var("OUT_DIR"));
    watch(&app);
    let go = go();

    if let Some(android) = Android::for_target(&target) {
        let library = out.join(ANDROID_LIBRARY);
        let mut command = Command::new(&go);
        command
            .env("GOOS", "android")
            .env("GOARCH", android.goarch)
            .env("CGO_ENABLED", "1")
            .env("CC", android.clang(min_sdk(&native)))
            // SQLite's C (Android's driver in laranative.com/go/phone) reads double-quoted names as
            // identifiers only, as Laravel's own SQLite does...
            .env("CGO_CFLAGS", "-O2 -DSQLITE_DQS=0");
        if android.goarch == "arm" {
            command.env("GOARM", "7");
        }
        build(command, &app, &library, &target, "c-shared");
        // ...where Gradle packages the app's libraries, beside Tauri's own.
        let libs = native.join("gen/android/app/src/main/jniLibs").join(android.abi);
        if native.join("gen/android").is_dir() {
            std::fs::create_dir_all(&libs).expect("couldn't make the Android project's jniLibs folder");
            std::fs::copy(&library, libs.join(ANDROID_LIBRARY))
                .expect("couldn't copy the Go app into the Android project");
        }
        println!("cargo::rustc-env=LARANATIVE_APP_LIBRARY={ANDROID_LIBRARY}");
        return;
    }

    if let Some(ios) = Ios::for_target(&target) {
        let library = out.join("libgoapp.a");
        let flags = cgo_flags(&ios.flags());
        let mut command = Command::new(&go);
        command
            .env("GOOS", "ios")
            .env("GOARCH", ios.goarch)
            .env("CGO_ENABLED", "1")
            .env("CC", xcrun(&["--sdk", ios.sdk, "--find", "clang"]))
            // SQLite's C, as on Android (laranative.com/go/phone)...
            .env("CGO_CFLAGS", format!("{flags} -O2 -DSQLITE_DQS=0"))
            .env("CGO_LDFLAGS", &flags);
        build(command, &app, &library, &target, "c-archive");
        // ...linked into the app's library, with what Go's runtime needs from the system. (A static
        // library can't carry the last of those to the app's link: `laranative run ios` adds
        // -lresolv to the Xcode project for it.)
        println!("cargo::rustc-link-search=native={}", out.display());
        println!("cargo::rustc-link-lib=static=goapp");
        println!("cargo::rustc-link-lib=framework=CoreFoundation");
        println!("cargo::rustc-link-lib=framework=Security");
        println!("cargo::rustc-link-lib=resolv");
        println!("cargo::rustc-env=LARANATIVE_APP_LIBRARY=linked");
        return;
    }
    assert!(
        target == var("HOST"),
        "LaraNative builds a Laravel Go app for Android, or for this computer ({}), not {target}",
        var("HOST")
    );
    let name = if cfg!(target_os = "windows") {
        "goapp.dll"
    } else if cfg!(target_os = "macos") {
        "libgoapp.dylib"
    } else {
        "libgoapp.so"
    };
    let library = out.join(name);
    let mut command = Command::new(&go);
    command.env("CGO_ENABLED", "1");
    build(command, &app, &library, &target, "c-shared");
    println!("cargo::rustc-env=LARANATIVE_APP_LIBRARY={}", library.display());
}

fn build(mut command: Command, app: &Path, library: &Path, target: &str, mode: &str) {
    let output = command
        .current_dir(app)
        .arg("build")
        .arg(format!("-buildmode={mode}"))
        .args(["-trimpath", "-ldflags=-s -w", "-o"])
        .arg(library)
        .arg("./phone")
        .output()
        .unwrap_or_else(|error| panic!("couldn't run Go ({error}): install it from https://go.dev/dl, or set GO"));
    assert!(
        output.status.success(),
        "building the Laravel Go app for {target} failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// An Android target, as Go and the NDK name it.
/// An iOS target: the iPhone, or its simulator.
struct Ios {
    goarch: &'static str,
    /// Clang's architecture.
    arch: &'static str,
    sdk: &'static str,
    simulator: bool,
}

impl Ios {
    fn for_target(target: &str) -> Option<Self> {
        let (goarch, arch, simulator) = match target {
            "aarch64-apple-ios" => ("arm64", "arm64", false),
            "aarch64-apple-ios-sim" => ("arm64", "arm64", true),
            "x86_64-apple-ios" => ("amd64", "x86_64", true),
            _ => return None,
        };
        let sdk = if simulator { "iphonesimulator" } else { "iphoneos" };
        Some(Self { goarch, arch, sdk, simulator })
    }

    /// Clang's flags for it: the target, at the iOS version the app supports, and the SDK.
    fn flags(&self) -> Vec<String> {
        println!("cargo::rerun-if-env-changed=IPHONEOS_DEPLOYMENT_TARGET");
        let version = std::env::var("IPHONEOS_DEPLOYMENT_TARGET").unwrap_or_else(|_| "14.0".to_owned());
        let simulator = if self.simulator { "-simulator" } else { "" };
        let sysroot = xcrun(&["--sdk", self.sdk, "--show-sdk-path"]);
        vec![
            "-target".to_owned(),
            format!("{}-apple-ios{version}{simulator}", self.arch),
            "-isysroot".to_owned(),
            sysroot.to_string_lossy().into_owned(),
        ]
    }
}

/// Format flags for Go's `CGO_CFLAGS` / `CGO_LDFLAGS`, quoting any flag that contains whitespace
/// (such as an Xcode path with spaces) so Go's `quoted.Split` keeps it as one argument.
fn cgo_flags(flags: &[String]) -> String {
    flags
        .iter()
        .map(|flag| {
            if !flag.chars().any(char::is_whitespace) {
                flag.clone()
            } else if !flag.contains('\'') {
                format!("'{flag}'")
            } else {
                format!("\"{flag}\"")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What `xcrun` prints for `args`: a path in Xcode.
fn xcrun(args: &[&str]) -> PathBuf {
    let output = Command::new("xcrun")
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("couldn't run xcrun ({error}): iOS builds need a Mac with Xcode"));
    assert!(output.status.success(), "xcrun {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr));
    PathBuf::from(String::from_utf8_lossy(&output.stdout).trim())
}

struct Android {
    goarch: &'static str,
    abi: &'static str,
    clang: &'static str,
}

impl Android {
    fn for_target(target: &str) -> Option<Self> {
        let (goarch, abi, clang) = match target {
            "aarch64-linux-android" => ("arm64", "arm64-v8a", "aarch64-linux-android"),
            "armv7-linux-androideabi" => ("arm", "armeabi-v7a", "armv7a-linux-androideabi"),
            "x86_64-linux-android" => ("amd64", "x86_64", "x86_64-linux-android"),
            "i686-linux-android" => ("386", "x86", "i686-linux-android"),
            _ => return None,
        };
        Some(Self { goarch, abi, clang })
    }

    /// The NDK's clang for this target and Android version.
    fn clang(&self, min_sdk: u32) -> PathBuf {
        let ndk = ["NDK_HOME", "ANDROID_NDK_HOME", "ANDROID_NDK_ROOT"]
            .iter()
            .find_map(std::env::var_os)
            .expect("set NDK_HOME to the Android NDK, as Tauri needs too");
        let host = if cfg!(target_os = "windows") {
            "windows-x86_64"
        } else if cfg!(target_os = "macos") {
            "darwin-x86_64"
        } else {
            "linux-x86_64"
        };
        let suffix = if cfg!(target_os = "windows") { ".cmd" } else { "" };
        Path::new(&ndk)
            .join("toolchains/llvm/prebuilt")
            .join(host)
            .join("bin")
            .join(format!("{}{min_sdk}-clang{suffix}", self.clang))
    }
}

/// The app's oldest Android, from `tauri.conf.json`.
fn min_sdk(native: &Path) -> u32 {
    let config = native.join("tauri.conf.json");
    println!("cargo::rerun-if-changed={}", config.display());
    std::fs::read_to_string(config)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|config| config["bundle"]["android"]["minSdkVersion"].as_u64())
        .and_then(|sdk| u32::try_from(sdk).ok())
        .unwrap_or(26)
}

/// The Go command: `GO`, or `go` on the `PATH`, or the newest in `~/sdk`.
fn go() -> PathBuf {
    println!("cargo::rerun-if-env-changed=GO");
    if let Some(go) = std::env::var_os("GO") {
        return go.into();
    }
    if Command::new("go").arg("version").output().is_ok_and(|output| output.status.success()) {
        return "go".into();
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    let newest = home
        .and_then(|home| std::fs::read_dir(home.join("sdk")).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("bin/go"))
        .filter(|go| go.is_file())
        .max();
    newest.unwrap_or_else(|| "go".into())
}

/// Rebuild when the app's Go changes: `go.mod`, `go.sum`, each folder with Go in it, and
/// LaraNative for Go when `go.mod` replaces it with a checkout.
fn watch(app: &Path) {
    for file in ["go.mod", "go.sum"] {
        println!("cargo::rerun-if-changed={}", app.join(file).display());
    }
    for entry in std::fs::read_dir(app).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let skipped = ["native", "node_modules", "public", "storage", "target", "vendor"].contains(&name.as_str());
        if entry.path().is_dir() && !skipped && !name.starts_with('.') && has_go(&entry.path()) {
            println!("cargo::rerun-if-changed={}", entry.path().display());
        }
    }
    let go_mod = std::fs::read_to_string(app.join("go.mod")).unwrap_or_default();
    for line in go_mod.lines() {
        if let Some((_, path)) = line.trim().trim_start_matches("replace").trim().split_once("=>")
            && line.contains("laranative.com/go")
        {
            let path = app.join(path.trim());
            if path.is_dir() {
                println!("cargo::rerun-if-changed={}", path.display());
            }
        }
    }
}

fn has_go(dir: &Path) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| {
        let path = entry.path();
        if path.is_dir() { has_go(&path) } else { path.extension().is_some_and(|extension| extension == "go") }
    })
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("Cargo sets {name} for build scripts"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugins_list_names_each_entry_then_ends() {
        let list = plugin_list(&[
            ("battery-saver".to_owned(), "laranative_plugin_battery_saver".to_owned()),
            ("scanner".to_owned(), "laranative_plugin_scanner".to_owned()),
        ]);
        assert!(list.contains("extern void *laranative_plugin_battery_saver(void);\n"), "{list}");
        assert!(
            list.contains("    laranative_plugin_battery_saver,\n    laranative_plugin_scanner,\n    0,\n"),
            "{list}"
        );
        assert!(list.contains("const laranative_plugin_entry *laranative_plugin_entries(void) { return entries; }\n"));
        assert!(list.contains("    \"battery-saver\",\n    \"scanner\",\n    0,\n"), "{list}");
        assert!(list.ends_with("const char *const *laranative_plugin_names(void) { return names; }\n"));
        // ...and with none, the bridge still finds empty ones.
        assert!(plugin_list(&[]).contains("entries[] = {\n    0,\n};"));
        assert!(plugin_list(&[]).contains("names[] = {\n    0,\n};"));
    }

    #[cfg(unix)]
    #[test]
    fn a_plugins_package_is_built_from_a_copy_and_its_own_folder_only_read() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("laranative-build-stage-{}", std::process::id()));
        let (source, interface, package) = (dir.join("plugin/ios"), dir.join("ios-api"), dir.join("out/scanner"));
        std::fs::create_dir_all(source.join("Sources")).unwrap();
        std::fs::create_dir_all(source.join(".laranative/Old")).unwrap();
        std::fs::write(source.join("Package.swift"), "// the plugin").unwrap();
        std::fs::write(source.join("Sources/Plugin.swift"), "plugin").unwrap();
        std::fs::create_dir_all(interface.join("Sources")).unwrap();
        std::fs::write(interface.join("Package.swift"), "// the interface").unwrap();
        std::fs::write(interface.join("Sources/NativePlugin.swift"), "interface").unwrap();
        // The plugin, as Cargo's cache of crates keeps it, or a folder that isn't the build's...
        let lock = |mode: u32| {
            for path in [&source, &source.join("Sources"), &source.join(".laranative")] {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
            }
        };
        lock(0o555);
        let staged = stage_package(&source, &interface, &package);
        let again = stage_package(&source, &interface, &package);
        lock(0o755);
        staged.unwrap();
        again.unwrap();
        assert_eq!(std::fs::read_to_string(package.join("Sources/Plugin.swift")).unwrap(), "plugin");
        assert_eq!(
            std::fs::read_to_string(package.join(".laranative/Sources/NativePlugin.swift")).unwrap(),
            "interface"
        );
        assert!(!package.join(".laranative/Old").exists(), "the plugin's own stale copy isn't used");
        assert!(!source.join(".laranative/Sources").exists(), "nothing's written in the plugin");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_interface_is_copied_once() {
        let dir = std::env::temp_dir().join(format!("laranative-build-copy-{}", std::process::id()));
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir_all(from.join("Sources")).unwrap();
        std::fs::write(from.join("Package.swift"), "// one").unwrap();
        std::fs::write(from.join("Sources/A.swift"), "a").unwrap();
        std::fs::create_dir_all(to.join("Old")).unwrap();
        copy_if_changed(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("Sources/A.swift")).unwrap(), "a");
        assert!(!to.join("Old").exists());
        let modified = std::fs::metadata(to.join("Package.swift")).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        copy_if_changed(&from, &to).unwrap();
        assert_eq!(std::fs::metadata(to.join("Package.swift")).unwrap().modified().unwrap(), modified);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_phone_gets_native_settings_and_languages_alone_with_the_builds_own_first() {
        let file = "APP_NAME=Notes\nAPP_LOCALE=es\nAPP_FALLBACK_LOCALE=en\nDB_PASSWORD=secret\n# NATIVE_OLD=x\nNATIVE_SERVER_URL=\"https://notes.example.com\"\nexport NATIVE_FLAG=on # a comment\nNATIVE_EMPTY=\n";
        let environment = [("NATIVE_FLAG".to_owned(), "off".to_owned()), ("PATH".to_owned(), "/bin".to_owned())];
        assert_eq!(
            phone_settings_from(file, environment.into_iter()),
            [
                ("APP_LOCALE".to_owned(), "es".to_owned()),
                ("APP_FALLBACK_LOCALE".to_owned(), "en".to_owned()),
                ("NATIVE_SERVER_URL".to_owned(), "https://notes.example.com".to_owned()),
                ("NATIVE_FLAG".to_owned(), "off".to_owned()),
                ("NATIVE_EMPTY".to_owned(), String::new()),
            ]
        );
    }

    #[test]
    fn the_phone_gets_where_its_updates_are_and_not_its_releases() {
        let updates = r#"{"url":"https://example.com/updates","key":"AAAA","builds":{"7":{"version":"1.2.3"}}}"#;
        let conf = r#"{"identifier":"com.example.notes","version":"1.2.3","bundle":{"android":{"versionCode":7}}}"#;
        assert_eq!(
            phone_updates_from(updates, conf).unwrap(),
            r#"{"app":"com.example.notes","build":7,"url":"https://example.com/updates","key":"AAAA"}"#
        );
        // An app that couldn't find its updates doesn't build...
        assert!(phone_updates_from(&updates.replace("https", "http"), conf).unwrap_err().contains("https://"));
        assert!(phone_updates_from(updates, "{}").unwrap_err().contains("identifier"));
        assert!(phone_updates_from(updates, r#"{"identifier":"a.b"}"#).unwrap_err().contains("build number"));
        assert!(phone_updates_from("{}", conf).is_err());
    }

    #[test]
    fn a_certificate_verifier_that_isnt_set_up_is_said() {
        let lock = |version: &str, kotlin: &str| {
            format!(
                "[[package]]\nname = \"reqwest\"\nversion = \"0.13.5\"\ndependencies = [\n \"rustls-platform-verifier\",\n]\n\n\
                 [[package]]\nname = \"rustls-platform-verifier\"\nversion = \"{version}\"\n\n\
                 [[package]]\nname = \"rustls-platform-verifier-android\"\nversion = \"{kotlin}\"\n"
            )
        };
        assert!(other_verifiers(&lock("0.7.1", "0.2.0")).is_empty());
        assert_eq!(
            other_verifiers(&lock("0.6.2", "0.1.1")),
            [("rustls-platform-verifier", "0.6.2"), ("rustls-platform-verifier-android", "0.1.1")]
        );
        assert_eq!(other_verifiers(&lock("0.7.2", "0.3.0")), [("rustls-platform-verifier-android", "0.3.0")]);
        assert!(other_verifiers("").is_empty());
        // ...and LaraNative's own apps have the one it sets up.
        let own = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"));
        assert!(own.is_ok_and(|own| other_verifiers(&own).is_empty() && own.contains("name = \"rustls-platform-verifier\"")));
    }

    #[test]
    fn cgo_flags_quotes_paths_with_spaces() {
        let flags = vec![
            "-target".to_owned(),
            "arm64-apple-ios14.0".to_owned(),
            "-isysroot".to_owned(),
            "/Applications/Xcode 16.app/Contents/Developer/SDKs/iPhoneOS.sdk".to_owned(),
        ];
        assert_eq!(
            cgo_flags(&flags),
            "-target arm64-apple-ios14.0 -isysroot '/Applications/Xcode 16.app/Contents/Developer/SDKs/iPhoneOS.sdk'"
        );
    }
}
