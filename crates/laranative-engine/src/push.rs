//! Push notifications on Android: building the app with its Firebase project.
//!
//! Firebase Cloud Messaging needs the app's `google-services.json` (from the Firebase console),
//! which Google's Gradle plugin turns into resources the app reads at start. The app keeps the
//! file in `native/`; while it's there and the app includes push, the Android build applies the
//! plugin and gets a copy. Take either away and the build goes back to having no Firebase (the
//! plugin fails a build without the file), while the app's own file stays where it is. iOS uses
//! APNs, which needs the Push Notifications capability instead.

use std::path::Path;

use crate::Error;
use crate::changes::Changes;
use crate::events::Reporter;
use crate::project::Project;

/// Google's Gradle plugin for Firebase. 4.4 is the line for Android Gradle Plugin 8.
const GOOGLE_SERVICES: &str = "com.google.gms:google-services:4.4.4";

/// Ends each line LaraNative adds to the Gradle files, so it can take them out again.
const MARK: &str = "// laranative: push";

/// Whether the app has a Firebase project for push on Android: `native/google-services.json`.
pub fn is_configured(project: &Project) -> bool {
    project.native_dir().join("google-services.json").is_file()
}

/// Build the Android app with its Firebase project while it includes push and
/// `native/google-services.json` exists, and without one otherwise. Does nothing until the Android
/// project has been generated. (`plugins::sync_android` does this too, with the rest.)
///
/// # Errors
///
/// Returns an error when a Gradle file or the copy can't be read or written.
pub fn sync_android(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let push = crate::plugins::enabled(project)?.iter().any(|plugin| plugin.name() == "push");
    let mut changes = Changes::new();
    stage_android(&mut changes, project, push)?;
    changes.commit(reporter)
}

/// [`sync_android`], in `changes`, for an app that includes push or doesn't.
pub(crate) fn stage_android(changes: &mut Changes, project: &Project, push: bool) -> Result<(), Error> {
    let android = project.native_dir().join("gen/android");
    if !android.is_dir() {
        return Ok(());
    }
    let configured = is_configured(project);
    let on = push && configured;
    let change = if on {
        "push: built with the app's Firebase project (native/google-services.json)"
    } else if configured {
        "push: the app doesn't include it, so it's built without its Firebase project (native/google-services.json stays)"
    } else {
        "push: no Firebase project"
    };

    let copy = android.join("app/google-services.json");
    if on {
        let source = project.native_dir().join("google-services.json");
        let contents = std::fs::read(&source)
            .map_err(|source_error| Error::Read { path: source.clone(), source: source_error })?;
        changes.write(&copy, contents, change)?;
    } else {
        changes.remove(&copy, change)?;
    }

    edit(changes, &android.join("build.gradle.kts"), on, change, |text| with_classpath(text, on))?;
    edit(changes, &android.join("app/build.gradle.kts"), on, change, |text| with_plugin(text, on))
}

/// Change the file at `path` with `change`: one that isn't there needs no change, unless it's to
/// have Firebase (`on`).
fn edit(
    changes: &mut Changes,
    path: &Path,
    on: bool,
    reason: &str,
    change: impl Fn(&str) -> String,
) -> Result<(), Error> {
    let Some(text) = changes.text(path)? else {
        if !on {
            return Ok(());
        }
        return Err(Error::Read {
            path: path.to_owned(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "there's no such file"),
        });
    };
    let changed = change(&text);
    changes.write(path, changed, reason)
}

/// `text` without the lines LaraNative added.
fn without_marked(text: &str) -> String {
    text.lines().filter(|line| !line.trim_end().ends_with(MARK)).map(|line| format!("{line}\n")).collect()
}

/// The root `build.gradle.kts`, with Google's plugin on the build's classpath or not.
fn with_classpath(text: &str, on: bool) -> String {
    let text = without_marked(text);
    if !on {
        return text;
    }
    let mut out = String::new();
    let mut added = false;
    for line in text.lines() {
        out.push_str(line);
        out.push('\n');
        if !added && line.trim_start().starts_with("classpath(\"com.android.tools.build:gradle") {
            let indent = &line[..line.len() - line.trim_start().len()];
            out.push_str(&format!("{indent}classpath(\"{GOOGLE_SERVICES}\") {MARK}\n"));
            added = true;
        }
    }
    out
}

/// The app's `build.gradle.kts`, applying Google's plugin or not.
fn with_plugin(text: &str, on: bool) -> String {
    let mut text = without_marked(text);
    if on {
        text.push_str(&format!("apply(plugin = \"com.google.gms.google-services\") {MARK}\n"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "buildscript {\n    dependencies {\n        classpath(\"com.android.tools.build:gradle:8.11.0\")\n        classpath(\"org.jetbrains.kotlin:kotlin-gradle-plugin:1.9.25\")\n    }\n}\n";
    const APP: &str = "dependencies {\n    implementation(\"androidx.webkit:webkit:1.14.0\")\n}\n\napply(from = \"tauri.build.gradle.kts\")\n";

    #[test]
    fn the_plugin_comes_and_goes_with_the_firebase_file() {
        let root = with_classpath(ROOT, true);
        assert!(
            root.contains("        classpath(\"com.google.gms:google-services:4.4.4\") // laranative: push\n"),
            "{root}"
        );
        assert_eq!(with_classpath(&root, true), root, "adding twice changes nothing");
        assert_eq!(with_classpath(&root, false), ROOT);

        let app = with_plugin(APP, true);
        assert!(app.ends_with("apply(plugin = \"com.google.gms.google-services\") // laranative: push\n"), "{app}");
        assert_eq!(with_plugin(&app, true), app);
        assert_eq!(with_plugin(&app, false), APP);
    }
}
