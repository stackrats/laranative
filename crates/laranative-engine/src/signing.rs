//! Signs Android release builds with an upload key.
//!
//! Google Play keeps the key that signs what users install; the developer signs uploads with an
//! upload key. [`create`] makes one, outside the project, and points the Android project at it
//! through `gen/android/keystore.properties`, which Tauri's `.gitignore` already keeps out of Git.

use std::path::PathBuf;

use base64::Engine;

use crate::events::{Event, Reporter};
use crate::project::Project;
use crate::toolchain::Toolchain;
use crate::{Error, android, process};

/// Marks the signing block LaraNative adds to `build.gradle.kts`, so it's added once.
const MARKER: &str = "laranative:signing";

/// Where the app's upload key lives: `~/.laranative/keys/<app id>/`.
pub fn key_dir(identifier: &str) -> Option<PathBuf> {
    if identifier.is_empty()
        || identifier == "."
        || identifier == ".."
        || identifier.contains(['/', '\\', '\0'])
        || identifier.contains("..")
    {
        return None;
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".laranative/keys").join(identifier))
}

/// The Android project's signing settings: present once a key is set up.
fn properties(project: &Project) -> PathBuf {
    project.native_dir().join("gen/android/keystore.properties")
}

/// Whether release builds will be signed.
pub fn is_configured(project: &Project) -> bool {
    properties(project).is_file()
}

/// Check an existing upload-key configuration before starting a release build.
///
/// # Errors
///
/// Returns an error if the properties cannot be read, a required property is empty, or the keystore is missing.
pub fn preflight(project: &Project) -> Result<bool, Error> {
    let path = properties(project);
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(source) => return Err(Error::Read { path, source }),
    };
    let field = |wanted| {
        content
            .lines()
            .rev()
            .find_map(|line| {
                let line = line.trim_start();
                if line.starts_with(['#', '!']) {
                    return None;
                }
                let (key, value) = line.split_once(['=', ':'])?;
                (key.trim() == wanted).then(|| value.trim())
            })
            .filter(|value| !value.is_empty())
    };
    let missing = |name| Error::Manifest {
        path: path.clone(),
        message: format!("set {name} before building a signed Android release"),
    };
    let store = field("storeFile").ok_or_else(|| missing("storeFile"))?;
    field("keyAlias").ok_or_else(|| missing("keyAlias"))?;
    field("password").ok_or_else(|| missing("password"))?;
    let root = project.native_dir().join("gen/android/app");
    let store = root.join(store.replace(r"\\", r"\").replace(r"\ ", " "));
    if !store.is_file() {
        return Err(Error::Manifest {
            path,
            message: "storeFile does not point to a keystore. Restore the key or update the signing properties."
                .to_owned(),
        });
    }
    Ok(true)
}

/// Create an upload key for the app, and sign its release builds with it.
///
/// # Errors
///
/// Returns an error when there's no JDK to run `keytool`, the app already has a key, or a file
/// can't be written.
pub fn create(project: &Project, toolchain: &Toolchain, reporter: &dyn Reporter) -> Result<PathBuf, Error> {
    android::prepare(project, toolchain, reporter)?;
    let identifier = android::identifier(project)?;
    let name = project.app_name().unwrap_or_else(|| project.package.clone());
    let (keystore, contents) = create_key(&identifier, &name, toolchain, &project.dir, reporter)?;

    let path = properties(project);
    laranative_dev_protocol::write_private(&path, &contents)
        .map_err(|source| Error::Write { path: path.clone(), source })?;
    reporter.report(Event::Created { path });
    patch_gradle(project, reporter)?;
    Ok(keystore)
}

/// The variable keytool reads the new key's password from.
const PASSWORD_VARIABLE: &str = "LARANATIVE_UPLOAD_KEY_PASSWORD";

/// Only this user may read `path`: the key's folder, the key, and its password.
pub(crate) fn private(path: &std::path::Path, mode: u32) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .map_err(|source| Error::Write { path: path.to_owned(), source })?;
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
    Ok(())
}

/// Create an upload key for the app `identifier`, called `name`, in its [`key_dir`], with its
/// `keystore.properties` beside it. Returns the key, and the properties' contents.
///
/// # Errors
///
/// Returns an error when there's no JDK to run `keytool`, the app already has a key, or a file
/// can't be written.
pub(crate) fn create_key(
    identifier: &str,
    name: &str,
    toolchain: &Toolchain,
    dir_to_run_in: &std::path::Path,
    reporter: &dyn Reporter,
) -> Result<(PathBuf, String), Error> {
    let dir = key_dir(identifier)
        .ok_or_else(|| Error::Toolchain("there's no home directory to keep the key in".to_owned()))?;
    let keystore = dir.join("upload.jks");
    if keystore.exists() {
        return Err(Error::Exists(keystore));
    }
    let keytool = toolchain
        .java_home
        .as_ref()
        .map(|home| home.join("bin").join(if cfg!(windows) { "keytool.exe" } else { "keytool" }))
        .filter(|keytool| keytool.is_file())
        .ok_or_else(|| {
            Error::Toolchain("keytool wasn't found: install JDK 17 or later, or Android Studio".to_owned())
        })?;

    reporter.report(Event::Step { title: format!("Creating the upload key in {}", dir.display()) });
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;

        builder.mode(0o700);
    }
    builder.create(&dir).map_err(|source| Error::Write { path: dir.clone(), source })?;
    private(&dir, 0o700)?;
    let password = password()?;
    let name = name.replace([',', '=', '"', '\\'], " ");
    process::run(
        &keytool.to_string_lossy(),
        &[
            "-genkeypair",
            "-noprompt",
            "-keystore",
            &keystore.to_string_lossy(),
            "-alias",
            "upload",
            "-keyalg",
            "RSA",
            "-keysize",
            "2048",
            "-validity",
            "10000",
            // The password from the environment, not the command line, which anyone on the
            // machine can see while it runs, and which an error repeats...
            "-storepass:env",
            PASSWORD_VARIABLE,
            "-keypass:env",
            PASSWORD_VARIABLE,
            "-dname",
            &format!("CN={name}"),
        ],
        dir_to_run_in,
        &[(PASSWORD_VARIABLE, password.clone().into())],
        reporter,
    )?;
    private(&keystore, 0o600)?;

    let contents =
        format!("password={password}\nkeyAlias=upload\nstoreFile={}\n", keystore.to_string_lossy().replace('\\', "/"));
    let path = dir.join("keystore.properties");
    laranative_dev_protocol::write_private(&path, &contents)
        .map_err(|source| Error::Write { path: path.clone(), source })?;
    reporter.report(Event::Created { path });

    reporter.report(Event::Warning {
        message: format!(
            "Back up {}: it's the only copy of the upload key and its password. Losing it means asking Google to reset the key.",
            dir.display()
        ),
    });
    Ok((keystore, contents))
}

/// Sign release builds with the key in `keystore.properties`, when it exists. Builds without a key
/// stay unsigned rather than failing.
///
/// # Errors
///
/// Returns an error when `build.gradle.kts` can't be read or written, or doesn't have the shape
/// Tauri generates.
pub fn patch_gradle(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let path = project.native_dir().join("gen/android/app/build.gradle.kts");
    let text = std::fs::read_to_string(&path).map_err(|source| Error::Read { path: path.clone(), source })?;
    if text.contains(MARKER) {
        return Ok(());
    }

    let unexpected = |what: &str| Error::Manifest { path: path.clone(), message: format!("it has no `{what}`") };
    let android = text.find("android {\n").ok_or_else(|| unexpected("android {"))? + "android {\n".len();
    let mut patched = text.clone();
    patched.insert_str(android, SIGNING_CONFIG);
    let release = patched.find("getByName(\"release\") {\n").ok_or_else(|| unexpected("getByName(\"release\")"))?
        + "getByName(\"release\") {\n".len();
    patched.insert_str(release, "            signingConfigs.findByName(\"release\")?.let { signingConfig = it }\n");

    std::fs::write(&path, patched).map_err(|source| Error::Write { path: path.clone(), source })?;
    reporter.report(Event::Updated {
        path,
        change: "release builds are signed with the upload key, once there is one".to_owned(),
    });
    Ok(())
}

const SIGNING_CONFIG: &str = r#"    // laranative:signing: release builds are signed with the upload key in keystore.properties,
    // when it exists. `laranative signing android` creates one.
    val keystoreProperties = Properties().apply {
        val file = rootProject.file("keystore.properties")
        if (file.exists()) {
            file.inputStream().use { load(it) }
        }
    }
    signingConfigs {
        if (keystoreProperties.containsKey("storeFile")) {
            create("release") {
                keyAlias = keystoreProperties.getProperty("keyAlias")
                keyPassword = keystoreProperties.getProperty("password")
                storeFile = file(keystoreProperties.getProperty("storeFile"))
                storePassword = keystoreProperties.getProperty("password")
            }
        }
    }
"#;

/// 24 random characters that need no quoting in a properties file or on a command line.
fn password() -> Result<String, Error> {
    let mut bytes = [0u8; 18];
    getrandom::fill(&mut bytes).map_err(|error| Error::Toolchain(format!("couldn't make a password: {error}")))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRADLE: &str = "import java.util.Properties\n\nandroid {\n    compileSdk = 36\n    buildTypes {\n        getByName(\"release\") {\n            isMinifyEnabled = true\n        }\n    }\n}\n";

    #[test]
    fn signing_is_added_to_the_android_project_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[lib]\nname = \"app\"\n[dependencies]\nlaravel-rust = \"0.4\"\n").unwrap();
        let gradle = dir.path().join("native/gen/android/app/build.gradle.kts");
        std::fs::create_dir_all(gradle.parent().unwrap()).unwrap();
        std::fs::write(&gradle, GRADLE).unwrap();
        let project = Project::find(dir.path()).unwrap();

        patch_gradle(&project, &crate::events::ignore()).unwrap();
        patch_gradle(&project, &crate::events::ignore()).unwrap();

        let patched = std::fs::read_to_string(&gradle).unwrap();
        assert_eq!(patched.matches(MARKER).count(), 1, "{patched}");
        assert!(patched.contains("android {\n    // laranative:signing"), "{patched}");
        assert!(
            patched.contains("getByName(\"release\") {\n            signingConfigs.findByName(\"release\")?.let"),
            "{patched}"
        );
        assert!(!is_configured(&project));
        assert!(!preflight(&project).unwrap());

        let keystore = gradle.with_file_name("test key.jks");
        std::fs::write(&keystore, []).unwrap();
        let settings = properties(&project);
        std::fs::write(&settings, "storeFile=test\\ key.jks\nkeyAlias=upload\n").unwrap();
        assert!(preflight(&project).unwrap_err().to_string().contains("set password"));
        std::fs::write(&settings, "storeFile=test\\ key.jks\nkeyAlias=upload\npassword=example\n").unwrap();
        assert!(preflight(&project).unwrap());
        std::fs::remove_file(keystore).unwrap();
        assert!(preflight(&project).unwrap_err().to_string().contains("does not point to a keystore"));
    }

    #[test]
    fn passwords_are_long_and_plain() {
        let password = password().unwrap();
        assert_eq!(password.len(), 24);
        assert!(password.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }

    #[test]
    fn key_dir_rejects_path_traversal() {
        for bad in ["", ".", "..", "../other", "a/b", "a\\b", "com..example"] {
            assert_eq!(key_dir(bad), None, "{bad:?}");
        }
        if std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).is_some() {
            assert!(key_dir("com.example.demo").is_some_and(|dir| dir.ends_with(".laranative/keys/com.example.demo")));
        }
    }
}
