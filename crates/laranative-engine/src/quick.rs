//! Getting a debug build onto an Android phone quickly, as `laranative run android` does.
//!
//! A build that changed nothing in the APK isn't installed again: the app restarts. With
//! `--watch`, saved views, language files and web files go to the phone as files, into the app's
//! Laravel directory, with nothing built but the frontend, and the app restarts: a second or two,
//! as Laravel reads them from there. The app's Rust has to be built and installed.
//!
//! What each phone has is kept in `native/gen/android/app/build/laranative/phones.json`, so a
//! clean build starts again with a full install.

use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use notify::{EventKind, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};

use crate::events::{Event, Reporter};
use crate::project::{Language, Project};
use crate::toolchain::{Device, Toolchain};
use crate::{Error, android, process};

/// The app's Laravel directory, in its data directory, which its web files and views go into.
const LARAVEL: &str = "laravel";

/// How a build reached the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivered {
    /// The whole APK, installed.
    Installed,
    /// Nothing: the APK was the one installed. The app restarted.
    Unchanged,
    /// Web files and views: this many sent and this many removed; the app restarted.
    Files { sent: usize, removed: usize },
}

/// What a phone has of the app, as `laranative run` left it.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Phone {
    /// Where the phone keeps the installed APK, which changes with every install.
    installed: String,
    /// The installed APK's contents.
    apk: String,
    /// The app's web files and views on the phone, by path in its Laravel directory, and hash.
    files: BTreeMap<String, String>,
}

/// Put the debug build `apk` on `device` and open it, installing it unless it's the one
/// installed there.
///
/// # Errors
///
/// Returns an error when `adb` is missing, or the install or launch fails.
pub fn deliver(
    project: &Project,
    toolchain: &Toolchain,
    device: &Device,
    apk: &Path,
    reporter: &dyn Reporter,
) -> Result<Delivered, Error> {
    let adb = adb(toolchain)?;
    let app = android::identifier(project)?;
    let mut phones = load(project);
    let signature = apk_signature(apk).ok();
    let installed = installed_apk(&adb, &device.serial, &app);

    let unchanged = phones
        .get(&device.serial)
        .is_some_and(|phone| signature.as_ref() == Some(&phone.apk) && installed.as_ref() == Some(&phone.installed));
    if unchanged {
        restart(project, &adb, device, &app, reporter)?;
        return Ok(Delivered::Unchanged);
    }

    reporter.report(Event::Step { title: format!("Installing on {}", name(device)) });
    // `-d`: a debug build may carry a lower build number than the one installed, as one set in
    // `.env` while developing...
    process::run(
        &adb,
        &["-s", &device.serial, "install", "-r", "-d", &apk.to_string_lossy()],
        &project.dir,
        &[],
        reporter,
    )?;
    reporter.report(Event::Step { title: "Opening the app".to_owned() });
    launch(project, &adb, device, &app, reporter)?;

    // The app unpacks the web files and views it carries when they differ from what it has, so
    // the phone now has those of this build...
    match (installed_apk(&adb, &device.serial, &app), signature) {
        (Some(installed), Some(apk)) => {
            phones.insert(device.serial.clone(), Phone { installed, apk, files: snapshot(project) });
        }
        _ => {
            phones.remove(&device.serial);
        }
    }
    save(project, &phones, reporter);
    Ok(Delivered::Installed)
}

/// Send the app's web files and views that changed since the phone last had them, remove those
/// that went, and restart the app. Without what the phone has (no `laranative run` yet), nothing
/// is sent: `Ok(None)`.
///
/// # Errors
///
/// Returns an error when `adb` is missing, or a file can't be sent.
pub fn send_files(
    project: &Project,
    toolchain: &Toolchain,
    device: &Device,
    reporter: &dyn Reporter,
) -> Result<Option<Delivered>, Error> {
    let adb = adb(toolchain)?;
    let app = android::identifier(project)?;
    let mut phones = load(project);
    let Some(phone) = phones.get_mut(&device.serial) else { return Ok(None) };

    let now = snapshot(project);
    let changed: Vec<&String> =
        now.iter().filter(|(path, hash)| phone.files.get(*path) != Some(*hash)).map(|(path, _)| path).collect();
    let removed: Vec<&String> = phone.files.keys().filter(|path| !now.contains_key(*path)).collect();
    if changed.is_empty() && removed.is_empty() {
        return Ok(Some(Delivered::Files { sent: 0, removed: 0 }));
    }

    for path in &changed {
        send(&adb, &device.serial, &app, &project.dir.join(path), &format!("{LARAVEL}/{path}"))
            .map_err(|error| Error::Toolchain(format!("couldn't send {path} to the phone: {error}")))?;
    }
    if !removed.is_empty() {
        let paths: Vec<String> =
            removed.iter().filter(|path| is_plain_path(path)).map(|path| format!("{LARAVEL}/{path}")).collect();
        if !paths.is_empty() {
            shell_in_app(&adb, &device.serial, &app, &format!("rm -f {}", paths.join(" ")))
                .map_err(|error| Error::Toolchain(format!("couldn't remove files on the phone: {error}")))?;
        }
    }
    let delivered = Delivered::Files { sent: changed.len(), removed: removed.len() };
    phone.files = now;
    restart(project, &adb, device, &app, reporter)?;
    save(project, &phones, reporter);
    Ok(Some(delivered))
}

/// What changed, and so what `--watch` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Change {
    /// Views, a Laravel Rust app's language files, or public files: send them.
    Files,
    /// The frontend's sources: build it, then send the files.
    Frontend,
    /// The app's Rust, migrations or settings: build the app.
    Rust,
}

/// Watch the app until `stop` is set, calling `apply` with what each settled change needs.
///
/// # Errors
///
/// Returns an error when the files can't be watched.
pub fn watch(project: &Project, stop: &AtomicBool, mut apply: impl FnMut(Change)) -> Result<(), Error> {
    let (sender, changes) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(sender).map_err(|error| Error::Watch(error.to_string()))?;
    for (path, mode) in watched(project) {
        watcher.watch(&path, mode).map_err(|error| Error::Watch(format!("{}: {error}", path.display())))?;
    }
    while !stop.load(Ordering::Relaxed) {
        let Ok(Ok(first)) = changes.recv_timeout(Duration::from_millis(250)) else { continue };
        let mut change = needs(project, &first);
        // ...until the files settle, as an editor's save or a build writes several...
        while let Ok(Ok(event)) = changes.recv_timeout(Duration::from_millis(300)) {
            change = change.max(needs(project, &event));
        }
        if let Some(change) = change {
            apply(change);
            // What the work itself wrote, such as the frontend's build, is not a change...
            while changes.try_recv().is_ok() {}
        }
    }
    Ok(())
}

fn watched(project: &Project) -> Vec<(PathBuf, RecursiveMode)> {
    let dir = &project.dir;
    let mut paths: Vec<(PathBuf, RecursiveMode)> = ["src", "database", "lang", "resources", "public", "native/src"]
        .iter()
        .map(|path| dir.join(path))
        // ...and a Laravel Go app's Go, wherever it is...
        .chain(project.go_dirs())
        .map(|path| (path, RecursiveMode::Recursive))
        .chain(
            ["Cargo.toml", "native/Cargo.toml", "go.mod", "go.sum"]
                .iter()
                .map(|path| (dir.join(path), RecursiveMode::NonRecursive)),
        )
        .collect();
    paths.sort();
    paths.dedup();
    paths.retain(|(path, _)| path.exists());
    paths
}

/// What an event needs, if anything: the most any of its paths needs.
fn needs(project: &Project, event: &notify::Event) -> Option<Change> {
    if !matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)) {
        return None;
    }
    event.paths.iter().filter_map(|path| classify(project, path)).max()
}

fn classify(project: &Project, path: &Path) -> Option<Change> {
    let relative = path.strip_prefix(&project.dir).ok()?;
    // A Laravel Go app's Go builds into the app, even in `resources`...
    if crate::project::is_go_code(relative) {
        return Some(Change::Rust);
    }
    if relative.starts_with("public/build") || relative.starts_with("public/hot") {
        // The frontend's build, and Vite's dev server's note: written by the work, not the app's...
        return None;
    }
    if relative.starts_with("resources/views") || relative.starts_with("public") {
        return Some(Change::Files);
    }
    if relative.starts_with("lang") && project.language == Language::Rust {
        return Some(Change::Files);
    }
    if relative.starts_with("resources") {
        return Some(Change::Frontend);
    }
    Some(Change::Rust)
}

/// The app's web files, views and language files, by their path in its Laravel directory, and
/// hash. Files whose names a phone's shell can't be trusted with are left out: they reach the phone
/// with the next build instead. (A Laravel Go app has its language files compiled in.)
fn snapshot(project: &Project) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let lang = (project.language == Language::Rust).then_some("lang");
    for folder in ["public", "resources/views"].into_iter().chain(lang) {
        add_files(&project.dir.join(folder), folder, &mut files);
    }
    files.remove("public/hot");
    files
}

fn add_files(dir: &Path, prefix: &str, files: &mut BTreeMap<String, String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if !is_plain(&name) {
            continue;
        }
        let path = format!("{prefix}/{name}");
        // Links, such as Laravel's `public/storage`, point at the app's own data...
        if kind.is_dir() {
            add_files(&entry.path(), &path, files);
        } else if kind.is_file()
            && let Ok(contents) = std::fs::read(entry.path())
        {
            files.insert(path, format!("{:016x}", fnv(FNV_OFFSET, &contents)));
        }
    }
}

/// Whether a file name is safe in the shell commands that send it: letters, digits and `._-@+~`.
fn is_plain(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-@+~".contains(c)) && name != ".."
}

/// Whether a relative path on the phone has only plain segments safe in shell commands.
fn is_plain_path(path: &str) -> bool {
    !path.is_empty() && path.split('/').all(is_plain)
}

/// Whether an Android application ID is safe to pass to `adb shell run-as`.
fn is_valid_app_id(app: &str) -> bool {
    !app.is_empty()
        && !app.starts_with('.')
        && !app.ends_with('.')
        && !app.contains("..")
        && app.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_'))
}

/// Send `file` into the app's data directory as `to`, which is written whole or not at all.
fn send(adb: &str, serial: &str, app: &str, file: &Path, to: &str) -> io::Result<u64> {
    if !is_valid_app_id(app) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("invalid app id: {app}")));
    }
    if !is_plain_path(to) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("unsafe phone path: {to}")));
    }
    let bytes = std::fs::metadata(file)?.len();
    let (dir, name) = to.rsplit_once('/').unwrap_or((".", to));
    let script =
        format!("umask 077 && mkdir -p {dir} && cat > {dir}/.{name}.part && mv -f {dir}/.{name}.part {dir}/{name}");
    // `adb shell -T` waits for the command and passes its input as it is, unlike `exec-in`, which
    // can end the command before it has written everything...
    let mut child = Command::new(adb)
        .args(["-s", serial, "shell", "-T", &format!("run-as {app} sh -c '{script}'")])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        io::copy(&mut std::fs::File::open(file)?, &mut stdin)?;
        stdin.flush()?;
    }
    let output = child.wait_with_output()?;
    if output.status.success() {
        Ok(bytes)
    } else {
        Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()))
    }
}

/// Run `script` as the app, in its data directory: only debug builds allow it.
fn shell_in_app(adb: &str, serial: &str, app: &str, script: &str) -> io::Result<()> {
    if !is_valid_app_id(app) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("invalid app id: {app}")));
    }
    let output =
        Command::new(adb).args(["-s", serial, "shell", "-T", &format!("run-as {app} sh -c '{script}'")]).output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()))
    }
}

/// Where the phone keeps the app's installed APK: a new place with every install.
fn installed_apk(adb: &str, serial: &str, app: &str) -> Option<String> {
    let output = Command::new(adb).args(["-s", serial, "shell", "pm", "path", app]).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let paths: Vec<&str> = text.lines().filter_map(|line| line.trim().strip_prefix("package:")).collect();
    (!paths.is_empty()).then(|| paths.join(","))
}

fn restart(project: &Project, adb: &str, device: &Device, app: &str, reporter: &dyn Reporter) -> Result<(), Error> {
    reporter.report(Event::Step { title: "Restarting the app".to_owned() });
    process::run(adb, &["-s", &device.serial, "shell", "am", "force-stop", app], &project.dir, &[], reporter)?;
    launch(project, adb, device, app, reporter)
}

fn launch(project: &Project, adb: &str, device: &Device, app: &str, reporter: &dyn Reporter) -> Result<(), Error> {
    let activity = format!("{app}/.MainActivity");
    process::run(
        adb,
        &["-s", &device.serial, "shell", "am", "start", "-W", "-n", &activity],
        &project.dir,
        &[],
        reporter,
    )
}

fn adb(toolchain: &Toolchain) -> Result<String, Error> {
    toolchain
        .adb
        .as_ref()
        .map(|adb| adb.to_string_lossy().into_owned())
        .ok_or_else(|| Error::Toolchain("adb wasn't found: install Android SDK Platform-Tools".to_owned()))
}

fn name(device: &Device) -> &str {
    device.model.as_deref().unwrap_or(&device.serial)
}

fn state_file(project: &Project) -> PathBuf {
    project.native_dir().join("gen/android/app/build/laranative/phones.json")
}

fn load(project: &Project) -> BTreeMap<String, Phone> {
    std::fs::read_to_string(state_file(project))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Keep what the phones have. Not keeping it only means a full install next time.
fn save(project: &Project, phones: &BTreeMap<String, Phone>, reporter: &dyn Reporter) {
    let path = state_file(project);
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, serde_json::to_string_pretty(phones).unwrap_or_default()));
    if let Err(error) = written {
        reporter.report(Event::Warning {
            message: format!("Couldn't note what the phone has ({error}): the next run installs the app"),
        });
    }
}

/// The APK's contents, from its central directory's names and CRCs, but for its signature
/// files, which a new signature alone would change.
fn apk_signature(apk: &Path) -> io::Result<String> {
    let mut entries: Vec<(String, u32)> =
        zip_entries(apk)?.into_iter().filter(|(name, _)| !name.starts_with("META-INF/")).collect();
    entries.sort();
    let hash = entries.iter().fold(FNV_OFFSET, |hash, (name, crc)| fnv(fnv(hash, name.as_bytes()), &crc.to_le_bytes()));
    Ok(format!("{hash:016x}"))
}

/// A zip file's entries, as name and CRC-32, from its central directory.
fn zip_entries(path: &Path) -> io::Result<Vec<(String, u32)>> {
    let unreadable = || io::Error::new(io::ErrorKind::InvalidData, "not a zip file this can read");
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();

    // The end of the central directory is in the last 22 bytes, plus a comment of up to 64 KiB...
    let tail_length = length.min(22 + 0xFFFF);
    file.seek(SeekFrom::Start(length - tail_length))?;
    let mut tail = vec![0; usize::try_from(tail_length).map_err(|_| unreadable())?];
    file.read_exact(&mut tail)?;
    let end = (0..=tail.len().checked_sub(22).ok_or_else(unreadable)?)
        .rev()
        .find(|&at| tail[at..at + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(unreadable)?;
    let count = u16_at(&tail, end + 10);
    let size = u32_at(&tail, end + 12);
    let offset = u32_at(&tail, end + 16);
    if count == u16::MAX
        || size == u32::MAX
        || offset == u32::MAX
        || u64::from(offset).checked_add(u64::from(size)).is_none_or(|cd_end| cd_end > length)
    {
        return Err(unreadable());
    }

    file.seek(SeekFrom::Start(offset.into()))?;
    let mut directory = vec![0; usize::try_from(size).map_err(|_| unreadable())?];
    file.read_exact(&mut directory)?;
    let mut entries = Vec::with_capacity(count.into());
    let mut at = 0;
    for _ in 0..count {
        if directory.len() < at + 46 || directory[at..at + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err(unreadable());
        }
        let crc = u32_at(&directory, at + 16);
        let name_length = usize::from(u16_at(&directory, at + 28));
        let extra = usize::from(u16_at(&directory, at + 30));
        let comment = usize::from(u16_at(&directory, at + 32));
        let name = directory.get(at + 46..at + 46 + name_length).ok_or_else(unreadable)?;
        entries.push((String::from_utf8_lossy(name).into_owned(), crc));
        at += 46 + name_length + extra + comment;
    }
    Ok(entries)
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// FNV-1a, 64-bit: a hash that stays the same across Rust versions, for what's kept in files.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

fn fnv(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip file's central directory and its end, for entries of `(name, crc)`: all a reader of
    /// names and CRCs looks at.
    fn zip(entries: &[(&str, u32)]) -> Vec<u8> {
        let mut directory = Vec::new();
        for (name, crc) in entries {
            directory.extend([0x50, 0x4b, 0x01, 0x02]);
            directory.extend([0; 12]);
            directory.extend(crc.to_le_bytes());
            directory.extend([0; 8]);
            directory.extend(u16::try_from(name.len()).unwrap().to_le_bytes());
            directory.extend([0; 16]);
            directory.extend(name.as_bytes());
        }
        let mut file = b"local headers and contents".to_vec();
        let offset = u32::try_from(file.len()).unwrap();
        file.extend(&directory);
        file.extend([0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
        file.extend(u16::try_from(entries.len()).unwrap().to_le_bytes());
        file.extend(u16::try_from(entries.len()).unwrap().to_le_bytes());
        file.extend(u32::try_from(directory.len()).unwrap().to_le_bytes());
        file.extend(offset.to_le_bytes());
        file.extend([0, 0]);
        file
    }

    #[test]
    fn an_apk_is_known_by_its_contents_but_not_its_signature() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, entries: &[(&str, u32)]| {
            let path = dir.path().join(name);
            std::fs::write(&path, zip(entries)).unwrap();
            path
        };
        let first = write("first.apk", &[("classes.dex", 1), ("lib/x86_64/libapp.so", 2), ("META-INF/CERT.SF", 3)]);
        let signed_again =
            write("signed.apk", &[("lib/x86_64/libapp.so", 2), ("classes.dex", 1), ("META-INF/CERT.SF", 8)]);
        let new_library =
            write("library.apk", &[("classes.dex", 1), ("lib/x86_64/libapp.so", 9), ("META-INF/CERT.SF", 3)]);

        assert_eq!(zip_entries(&first).unwrap().len(), 3);
        assert_eq!(apk_signature(&first).unwrap(), apk_signature(&signed_again).unwrap());
        assert_ne!(apk_signature(&first).unwrap(), apk_signature(&new_library).unwrap());
        assert!(apk_signature(&dir.path().join("missing.apk")).is_err());
        std::fs::write(dir.path().join("not.apk"), b"PK not a zip").unwrap();
        assert!(apk_signature(&dir.path().join("not.apk")).is_err());
    }

    fn project(dir: &Path, language: Language) -> Project {
        let (manifest, contents) = match language {
            Language::Rust => (
                "Cargo.toml",
                "[package]\nname = \"demo\"\n[lib]\nname = \"app\"\n[dependencies]\nlaravel-rust = \"0.7\"\n",
            ),
            Language::Go => ("go.mod", "module app\n\nrequire go.laravel.com v0.7.0\n"),
        };
        std::fs::write(dir.join(manifest), contents).unwrap();
        Project::find(dir).unwrap()
    }

    #[test]
    fn changes_say_what_they_need() {
        let dir = tempfile::tempdir().unwrap();
        let app = project(dir.path(), Language::Rust);
        let need = |path: &str| classify(&app, &app.dir.join(path));
        assert_eq!(need("lang/es.json"), Some(Change::Files));
        assert_eq!(need("resources/views/welcome.blade.php"), Some(Change::Files));
        assert_eq!(need("public/favicon.ico"), Some(Change::Files));
        assert_eq!(need("resources/js/pages/Home.vue"), Some(Change::Frontend));
        assert_eq!(need("src/routes/web.rs"), Some(Change::Rust));
        assert_eq!(need("native/src/lib.rs"), Some(Change::Rust));
        assert_eq!(need("resources/resources.go"), Some(Change::Rust));
        assert_eq!(need("routes/web.go"), Some(Change::Rust));
        assert_eq!(need("go.mod"), Some(Change::Rust));
        assert_eq!(need("public/build/manifest.json"), None);
        assert_eq!(need("public/hot"), None);
        assert_eq!(Some(Change::Files).max(Some(Change::Rust)), Some(Change::Rust));

        // A Laravel Go app's translations are compiled into it...
        let dir = tempfile::tempdir().unwrap();
        let app = project(dir.path(), Language::Go);
        assert_eq!(classify(&app, &app.dir.join("lang/es.json")), Some(Change::Rust));
    }

    #[test]
    fn only_plain_file_names_go_through_the_phones_shell() {
        for name in ["app-3f9a.js", "welcome.blade.php", "favicon.ico", "robots.txt", "a+b@2x.png"] {
            assert!(is_plain(name), "{name}");
        }
        for name in ["", "..", "it's.js", "a b.css", "$(reboot)", "a;b", "a`b`"] {
            assert!(!is_plain(name), "{name}");
        }
    }

    #[test]
    fn the_snapshot_has_web_files_views_and_translations_by_their_place_on_the_phone() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("public/build/assets")).unwrap();
        std::fs::create_dir_all(dir.path().join("resources/views")).unwrap();
        std::fs::write(dir.path().join("public/build/assets/app-1.js"), "one").unwrap();
        std::fs::write(dir.path().join("public/hot"), "http://localhost:5173").unwrap();
        std::fs::write(dir.path().join("public/it's.txt"), "skipped").unwrap();
        std::fs::write(dir.path().join("resources/views/app.blade.php"), "<div id=app>").unwrap();
        std::fs::create_dir(dir.path().join("lang")).unwrap();
        std::fs::write(dir.path().join("lang/es.json"), "{}").unwrap();
        let app = project(dir.path(), Language::Rust);
        let files = snapshot(&app);
        assert_eq!(
            files.keys().collect::<Vec<_>>(),
            ["lang/es.json", "public/build/assets/app-1.js", "resources/views/app.blade.php"]
        );
        std::fs::write(dir.path().join("public/build/assets/app-1.js"), "two").unwrap();
        assert_ne!(snapshot(&app)["public/build/assets/app-1.js"], files["public/build/assets/app-1.js"]);
    }

    #[test]
    fn the_hash_kept_in_files_is_stable() {
        assert_eq!(fnv(FNV_OFFSET, b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv(FNV_OFFSET, b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn zip_entries_rejects_oversized_central_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.apk");
        // End-of-central-directory claiming 2 GiB central directory in a 22-byte file...
        let mut bad = vec![0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0];
        bad.extend(0x8000_0000_u32.to_le_bytes());
        bad.extend(0_u32.to_le_bytes());
        bad.extend([0, 0]);
        std::fs::write(&path, bad).unwrap();
        assert!(zip_entries(&path).is_err());
    }

    #[test]
    fn app_ids_and_phone_paths_are_validated_before_shell_interpolation() {
        assert!(is_valid_app_id("com.example.notes"));
        assert!(is_valid_app_id("com.example.my_app"));
        for bad in ["", "com.example;id", "com.example'id", "../evil", ".com.example"] {
            assert!(!is_valid_app_id(bad), "{bad:?}");
        }
        assert!(is_plain_path("public/build/app-1.js"));
        for bad in ["", "public/../etc/passwd", "public/a;rm -rf /", "public/it's.js", "/abs/path"] {
            assert!(!is_plain_path(bad), "{bad:?}");
        }
    }
}
