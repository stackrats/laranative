//! Builds LaraNative Dev for phones, from a LaraNative checkout: a release APK, about a third of
//! the size of the debug one, that the dev server offers phones from
//! `~/.laranative/dev-client/LaraNative-Dev.apk`.
//!
//! It's signed with this computer's Android debug key, as a debug build is, so it installs over
//! one, and its webview stays inspectable, for the dev console's preview and DevTools.
//!
//! [`build_for_store`] builds it for Google Play instead: an app bundle signed with LaraNative
//! Dev's upload key ([`create_upload_key`], or `LARANATIVE_UPLOAD_KEY`).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::events::{Event, Reporter};
use crate::process;
use crate::toolchain::Toolchain;
use crate::{Error, dev, signing};

/// Marks the signing LaraNative adds to LaraNative Dev's Gradle build, so it's added once.
const MARKER: &str = "laranative:dev-app-signing";

/// LaraNative Dev's application id.
pub const IDENTIFIER: &str = "com.laranative.dev";

/// Names the `keystore.properties` of the upload key a store build is signed with.
pub const UPLOAD_KEY: &str = "LARANATIVE_UPLOAD_KEY";

/// Build LaraNative Dev from `checkout` for the Rust `targets`, such as `["aarch64"]`, and put it
/// where `laranative dev` offers it to phones. Returns where it went.
///
/// # Errors
///
/// Returns an error when the checkout has no LaraNative Dev, the build fails, or the APK can't be
/// copied.
pub fn build(
    checkout: &Path,
    toolchain: &Toolchain,
    targets: &[&str],
    reporter: &dyn Reporter,
) -> Result<PathBuf, Error> {
    let app = checkout.join("apps/dev-app/native");
    let gradle = app.join("gen/android/app/build.gradle.kts");
    if !gradle.is_file() {
        return Err(Error::Toolchain(format!("there's no LaraNative Dev Android project in {}", app.display())));
    }
    sign_release(&gradle, reporter)?;
    with_modules_libraries(&gradle, reporter)?;

    reporter.report(Event::Step { title: format!("Building LaraNative Dev for {}", targets.join(", ")) });
    let started = SystemTime::now();
    let mut args = vec!["tauri", "android", "build", "--apk"];
    for target in targets {
        args.extend(["--target", target]);
    }
    let mut env = toolchain.android_env();
    env.push(("CARGO_PROFILE_RELEASE_STRIP", "symbols".into()));
    // Not the store's key, even when the shell has it: this build installs over debug builds...
    env.push((UPLOAD_KEY, String::new().into()));
    process::run("cargo", &args, &app, &env, reporter)?;

    let outputs = app.join("gen/android/app/build/outputs/apk");
    let apk = newest(&outputs, "apk", started)
        .ok_or_else(|| Error::Read { path: outputs, source: std::io::Error::from(std::io::ErrorKind::NotFound) })?;

    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    let destination = home
        .map(|home| home.join(dev::DEV_APP_HOME))
        .ok_or_else(|| Error::Toolchain("there's no home directory to keep it in".to_owned()))?;
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Write { path: parent.to_owned(), source })?;
    }
    std::fs::copy(&apk, &destination).map_err(|source| Error::Write { path: destination.clone(), source })?;
    reporter.report(Event::Created { path: destination.clone() });
    Ok(destination)
}

/// Build LaraNative Dev from `checkout` for Google Play, for the Rust `targets`: an app bundle
/// (AAB) signed with its upload key. Returns where it is.
///
/// # Errors
///
/// Returns an error when there's no upload key, the checkout has no LaraNative Dev, or the build
/// fails.
pub fn build_for_store(
    checkout: &Path,
    toolchain: &Toolchain,
    targets: &[&str],
    reporter: &dyn Reporter,
) -> Result<PathBuf, Error> {
    let key = upload_key().ok_or_else(|| {
        Error::Toolchain(format!(
            "LaraNative Dev has no upload key: `laranative dev-app signing` creates one, or set {UPLOAD_KEY} to the keystore.properties of yours"
        ))
    })?;
    let app = checkout.join("apps/dev-app/native");
    let gradle = app.join("gen/android/app/build.gradle.kts");
    if !gradle.is_file() {
        return Err(Error::Toolchain(format!("there's no LaraNative Dev Android project in {}", app.display())));
    }
    sign_release(&gradle, reporter)?;
    with_modules_libraries(&gradle, reporter)?;

    reporter
        .report(Event::Step { title: format!("Building LaraNative Dev for Google Play, for {}", targets.join(", ")) });
    let started = SystemTime::now();
    let mut args = vec!["tauri", "android", "build", "--aab"];
    for target in targets {
        args.extend(["--target", target]);
    }
    let mut env = toolchain.android_env();
    env.push(("CARGO_PROFILE_RELEASE_STRIP", "symbols".into()));
    env.push((UPLOAD_KEY, key.into_os_string()));
    process::run("cargo", &args, &app, &env, reporter)?;

    let outputs = app.join("gen/android/app/build/outputs/bundle");
    let bundle = newest(&outputs, "aab", started)
        .ok_or_else(|| Error::Read { path: outputs, source: std::io::Error::from(std::io::ErrorKind::NotFound) })?;
    reporter.report(Event::Created { path: bundle.clone() });
    Ok(bundle)
}

/// The upload key's `keystore.properties`: `LARANATIVE_UPLOAD_KEY`, or the one
/// [`create_upload_key`] made.
fn upload_key() -> Option<PathBuf> {
    std::env::var_os(UPLOAD_KEY)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| signing::key_dir(IDENTIFIER).map(|dir| dir.join("keystore.properties")))
        .filter(|path| path.is_file())
}

/// Create LaraNative Dev's upload key, for Google Play, in `~/.laranative/keys/com.laranative.dev`.
///
/// # Errors
///
/// Returns an error when there's no JDK, it already has one, or a file can't be written.
pub fn create_upload_key(toolchain: &Toolchain, reporter: &dyn Reporter) -> Result<PathBuf, Error> {
    let home = signing::key_dir(IDENTIFIER)
        .ok_or_else(|| Error::Toolchain("there's no home directory to keep the key in".to_owned()))?;
    let (keystore, _) =
        signing::create_key(IDENTIFIER, "LaraNative Dev", toolchain, home.parent().unwrap_or(&home), reporter)?;
    Ok(keystore)
}

/// LaraNative Dev runs any app's native calls, so it has every plugin of LaraNative's own but push
/// (whose Firebase is pointless there: an app's pushes are for the app, and never reach LaraNative
/// Dev): its `native/Cargo.toml` depends on their crates, whose libraries Tauri's build includes.
/// No plugin of theirs is a Maven library, so this clears what an older LaraNative wrote there.
fn with_modules_libraries(gradle: &Path, reporter: &dyn Reporter) -> Result<(), Error> {
    crate::plugins::write_android_libraries(gradle, &[], reporter)
}

/// Release builds are signed with the upload key `LARANATIVE_UPLOAD_KEY` names, for Google Play;
/// otherwise with the debug key, which every Android SDK has, rather than left unsigned:
/// LaraNative Dev is a development tool, and phones only install signed APKs.
fn sign_release(gradle: &Path, reporter: &dyn Reporter) -> Result<(), Error> {
    let text = std::fs::read_to_string(gradle).map_err(|source| Error::Read { path: gradle.to_owned(), source })?;
    if text.contains(UPLOAD_SIGNING) {
        return Ok(());
    }
    let unexpected = |what: &str| Error::Manifest { path: gradle.to_owned(), message: format!("it has no `{what}`") };
    // (An older build of it was signed with the debug key alone.)
    let mut patched = text.replace(
        &format!("            // {MARKER}: a development tool, signed like a debug build\n            signingConfig = signingConfigs.getByName(\"debug\")\n"),
        "",
    );
    let android = patched.find("android {\n").ok_or_else(|| unexpected("android {"))? + "android {\n".len();
    patched.insert_str(android, UPLOAD_SIGNING);
    let release = "getByName(\"release\") {\n";
    let at = patched.find(release).ok_or_else(|| unexpected("getByName(\"release\")"))? + release.len();
    patched.insert_str(
        at,
        "            signingConfig = signingConfigs.findByName(\"upload\") ?: signingConfigs.getByName(\"debug\")\n",
    );
    std::fs::write(gradle, patched).map_err(|source| Error::Write { path: gradle.to_owned(), source })?;
    reporter.report(Event::Updated {
        path: gradle.to_owned(),
        change: "release builds are signed with the upload key for Google Play, or else the debug key".to_owned(),
    });
    Ok(())
}

const UPLOAD_SIGNING: &str = r#"    // laranative:dev-app-signing: release builds for Google Play are signed with the upload key
    // whose keystore.properties LARANATIVE_UPLOAD_KEY names (`laranative dev-app build --store`);
    // others with the debug key, as a development tool, so they install over debug builds.
    val uploadKey = System.getenv("LARANATIVE_UPLOAD_KEY")?.takeIf { it.isNotEmpty() }?.let { path ->
        Properties().apply { file(path).inputStream().use { load(it) } }
    }
    signingConfigs {
        if (uploadKey != null) {
            create("upload") {
                keyAlias = uploadKey.getProperty("keyAlias")
                keyPassword = uploadKey.getProperty("password")
                storeFile = file(uploadKey.getProperty("storeFile"))
                storePassword = uploadKey.getProperty("password")
            }
        }
    }
"#;

/// The newest file with `extension` under `dir` written since `since`.
fn newest(dir: &Path, extension: &str, since: SystemTime) -> Option<PathBuf> {
    let mut found: Vec<(SystemTime, PathBuf)> = Vec::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).ok()?.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|found| found == extension)
                && let Ok(modified) = entry.metadata().and_then(|metadata| metadata.modified())
                && modified >= since
            {
                found.push((modified, path));
            }
        }
    }
    found.into_iter().max_by_key(|(modified, _)| *modified).map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_builds_are_signed_with_the_upload_key_or_the_debug_key_once() {
        let dir = tempfile::tempdir().unwrap();
        let gradle = dir.path().join("build.gradle.kts");
        // As an older LaraNative left it, signed with the debug key alone...
        std::fs::write(&gradle, "android {\n    buildTypes {\n        getByName(\"release\") {\n            // laranative:dev-app-signing: a development tool, signed like a debug build\n            signingConfig = signingConfigs.getByName(\"debug\")\n            isMinifyEnabled = true\n        }\n    }\n}\n").unwrap();

        sign_release(&gradle, &crate::events::ignore()).unwrap();
        sign_release(&gradle, &crate::events::ignore()).unwrap();

        let patched = std::fs::read_to_string(&gradle).unwrap();
        assert_eq!(patched.matches(MARKER).count(), 1, "{patched}");
        assert!(
            patched.starts_with("android {\n    // laranative:dev-app-signing: release builds for Google Play"),
            "{patched}"
        );
        assert!(!patched.contains("signingConfig = signingConfigs.getByName(\"debug\")\n"), "{patched}");
        assert!(
            patched.contains("getByName(\"release\") {\n            signingConfig = signingConfigs.findByName(\"upload\") ?: signingConfigs.getByName(\"debug\")\n            isMinifyEnabled = true"),
            "{patched}"
        );
    }
}
