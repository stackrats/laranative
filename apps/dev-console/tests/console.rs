//! The console as the dev server serves it, against a stand-in dev server.

use std::path::Path;
use std::sync::{Arc, LazyLock};

use dev_console::DevServer;
use dev_console::sample::Sample;
use laranative_dev_protocol::{EntryKind, ServerState};
use laravel::testing::prelude::*;

static SAMPLE: LazyLock<Arc<Sample>> = LazyLock::new(|| Arc::new(Sample::finished()));

/// The console, for the sample whose actions the tests check.
fn console() -> Application {
    dev_console::configure(Arc::clone(&*SAMPLE) as Arc<dyn DevServer>, Path::new(env!("CARGO_MANIFEST_DIR"))).create()
}

/// The console, for a sample of its own, that nothing else asks to do anything.
fn untouched() -> Application {
    dev_console::configure(Arc::new(Sample::finished()), Path::new(env!("CARGO_MANIFEST_DIR"))).create()
}

#[laravel::test(app = untouched)]
async fn the_page_shows_the_app_the_phone_and_the_devices(app: Application) {
    let page = app.get("/_laranative").await;
    page.assert_ok().assert_see("LaraNative dev console");
    page.assert_inertia()
        .component("Console")
        .equals("overview.app", "http://192.168.1.20:8000")
        .equals("overview.phone", "Pixel 9")
        .equals("overview.phone_ready", true)
        .equals("overview.server.state", "running")
        .has("overview.qr")
        .has("overview.dev_app.url")
        .equals("devices.adb", true)
        .equals("devices.devices.0.serial", "emulator-5554")
        .equals("devices.emulators.1.name", "Pixel_Tablet")
        .equals("devices.iphones.0.name", "Taylor's iPhone")
        .equals("devices.iphones.0.connected", true)
        .equals("devices.xcode", true)
        .equals("devices.simulators.0.udid", "CEEA2F56-2D56-4C00-9804-CC452CC9844F")
        .equals("devices.simulators.0.name", "iPhone 17")
        .equals("devices.simulators.0.runtime", "iOS 26.5")
        .equals("pairing", serde_json::Value::Null);
    // Its scripts and styles are under the console's own path, as the rest of the port is the
    // app's...
    page.assert_see(r#"src="/_laranative/build/assets/app-"#).assert_dont_see(r#"src="/build/"#);
}

#[laravel::test(app = console)]
async fn the_feed_sends_whats_kept_as_entry_events(app: Application) {
    let stream = app.get("/_laranative/stream").await;
    stream.assert_ok().assert_header("content-type", "text/event-stream");
    let text = stream.text();
    assert!(text.starts_with("event: entry\ndata: {\"id\":1,"), "{text}");
    assert!(text.contains(r#""kind":"phone","connected":true,"device":"Pixel 9""#), "{text}");
    assert_eq!(text.matches("event: entry").count(), SAMPLE.entries().len(), "{text}");
}

#[laravel::test(app = console)]
async fn buttons_reach_the_dev_server_and_say_what_happened(app: Application) {
    let opened = app.post("/_laranative/devices/emulator-5554/connect").header("referer", "/_laranative").await;
    opened.assert_redirect_to("/_laranative");
    app.get("/_laranative")
        .with_cookies_from(&opened)
        .await
        .assert_inertia()
        .flash("device.message", "Opened LaraNative Dev with this app.");

    let refused = app.post("/_laranative/devices/gone-1234/back").header("referer", "/_laranative").await;
    app.get("/_laranative")
        .with_cookies_from(&refused)
        .await
        .assert_inertia()
        .flash("device.error", "That device isn't connected, or hasn't allowed USB debugging yet.");

    // A simulator's screen is all the console has of it...
    let simulator = app
        .post("/_laranative/devices/CEEA2F56-2D56-4C00-9804-CC452CC9844F/home")
        .header("referer", "/_laranative")
        .await;
    app.get("/_laranative").with_cookies_from(&simulator).await.assert_inertia().flash(
        "device.error",
        "The console shows a simulator's screen, and does nothing else on it: use the Simulator app.",
    );

    app.post("/_laranative/emulators/Pixel_Tablet/start").header("referer", "/_laranative").await.assert_redirect();
    let paired = app.post("/_laranative/pairing").header("referer", "/_laranative").await;
    app.get("/_laranative")
        .with_cookies_from(&paired)
        .await
        .assert_inertia()
        .equals("pairing.state", "waiting")
        .has("pairing.qr");

    let actions = SAMPLE.actions();
    for action in ["emulator-5554 connect", "start Pixel_Tablet", "pair"] {
        assert!(actions.iter().any(|done| done == action), "{actions:?}");
    }
}

#[test]
fn the_files_install_in_a_directory_of_their_own_each_run() {
    let root = tempfile::tempdir().unwrap();
    let installed = dev_console::install(root.path()).unwrap();
    let dir = installed.path().to_owned();
    assert!(dir.join("resources/views/app.html").is_file());
    assert!(dir.join("public/_laranative/build/manifest.json").is_file());
    // Only this user can open it...
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    }
    // ...each run has its own, under a name nobody could have guessed...
    let again = dev_console::install(root.path()).unwrap();
    assert_ne!(again.path(), dir);
    // ...and it's gone when the console is done with it...
    drop(installed);
    assert!(!dir.exists());
}

/// Another account on the computer can write to the shared temporary directory: files it put
/// where the console's used to be found, by name, are never the console's.
#[test]
fn files_planted_where_the_console_looked_before_arent_used() {
    let root = tempfile::tempdir().unwrap();
    let planted = "<script>steal()</script>";
    // As the console's files were, and as they're named now...
    for name in [
        concat!("laranative-dev-console/", env!("CARGO_PKG_VERSION"), "-0000000000000000"),
        "laranative-dev-console",
        "laranative-dev-console-",
    ] {
        let views = root.path().join(name).join("resources/views");
        std::fs::create_dir_all(&views).unwrap();
        std::fs::write(views.join("app.html"), planted).unwrap();
        std::fs::write(root.path().join(name).join(".installed"), "").unwrap();
    }
    let before: Vec<_> = std::fs::read_dir(root.path()).unwrap().map(|entry| entry.unwrap().path()).collect();

    let installed = dev_console::install(root.path()).unwrap();
    assert!(!before.contains(&installed.path().to_owned()), "it used a directory that was there already");
    let view = std::fs::read_to_string(installed.path().join("resources/views/app.html")).unwrap();
    assert_ne!(view, planted);
    assert_eq!(view, include_str!("../resources/views/app.html"));
}

/// The console served from an install, as `laranative dev` runs it, has its own page, not one
/// planted beside it.
#[laravel::test(app = installed)]
async fn the_console_serves_its_own_files_from_where_it_installed_them(app: Application) {
    let page = app.get("/_laranative").await;
    page.assert_ok().assert_see("LaraNative dev console").assert_dont_see("steal()");
    let script = page.text();
    let script = script.split(r#"src="/_laranative/build/"#).nth(1).and_then(|rest| rest.split('"').next()).unwrap();
    app.get(format!("/_laranative/build/{script}")).await.assert_ok().assert_dont_see("steal()");
}

/// The console, installed beside a planted copy of its files. (In Cargo's directory for tests'
/// files, as the test's app outlives the test.)
fn installed() -> Application {
    static INSTALLED: LazyLock<(tempfile::TempDir, dev_console::Installed)> = LazyLock::new(|| {
        let root = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let planted = root.path().join("laranative-dev-console/resources/views");
        std::fs::create_dir_all(&planted).unwrap();
        std::fs::write(planted.join("app.html"), "<script>steal()</script>").unwrap();
        let installed = dev_console::install(root.path()).unwrap();
        (root, installed)
    });
    dev_console::configure(Arc::new(Sample::finished()), INSTALLED.1.path()).create()
}

#[test]
fn a_sample_records_what_happens() {
    let sample = Sample::finished();
    let before = sample.entries().len();
    sample.record(EntryKind::Server { state: ServerState::Failed, message: "error[E0308]".to_owned() });
    assert_eq!(sample.entries().len(), before + 1);
}
