//! Updates over the air, from a web server to the app's next start: the notes example, as its
//! release build runs it.
//!
//! Laravel keeps Vite's manifest and its templates for as long as its process runs, and an update
//! is on trial from one start to the next, so each start here is a process of its own: this test
//! program again, running only [`a_start`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use http::Request;
use include_dir::{Dir, include_dir};
use laranative_catalog::updates::{File, Manifest, SigningKey};
use laranative_runtime::updates::Updates;
use laranative_runtime::{Bundle, NativeApp, Options};
use serde_json::{Value, json};

static PUBLIC: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../examples/notes/public");
static VIEWS: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../examples/notes/resources/views");

const ORIGIN: &str = "http://laravel.localhost";
const APP: &str = "com.laranative.notes";
const BUILD: u32 = 1_002_003;

/// What a start does, once the app is up.
#[derive(Clone, Copy)]
enum Step {
    /// Load the first page, as the webview does.
    Page,
    /// Save a note.
    Save(&'static str),
    /// The page is up, or stayed blank, as `update_shim.js` says it.
    Shown,
    Blank,
    /// Look for an update.
    Check,
    /// The process dies there and then.
    Crash,
}

/// A phone with the notes app, and the web server its updates come from.
struct Phone {
    data: tempfile::TempDir,
    site: tempfile::TempDir,
    url: String,
    asked: Arc<Mutex<Vec<String>>>,
    key: SigningKey,
    build: u32,
    clock: u64,
    background: bool,
}

/// What a start answered: whether it was trying an update, and each step's outcome.
struct Started {
    on_trial: bool,
    steps: Vec<Value>,
}

impl Phone {
    async fn new() -> Self {
        let site = tempfile::tempdir().unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/updates", listener.local_addr().unwrap());
        let (root, log) = (site.path().to_owned(), Arc::clone(&asked));
        let router = axum::Router::new().fallback(move |request: axum::extract::Request| {
            let (root, log) = (root.clone(), Arc::clone(&log));
            async move {
                let path = request.uri().path().trim_start_matches("/updates/").to_owned();
                log.lock().unwrap().push(path.clone());
                match std::fs::read(root.join(&path)) {
                    Ok(contents) => (http::StatusCode::OK, contents),
                    Err(_) => (http::StatusCode::NOT_FOUND, Vec::new()),
                }
            }
        });
        tokio::spawn(async move { axum::serve(listener, router).await });
        Self {
            data: tempfile::tempdir().unwrap(),
            site,
            url,
            asked,
            key: SigningKey::generate().unwrap().0,
            build: BUILD,
            clock: 1_766_000_000_000,
            background: false,
        }
    }

    /// Start the app, take `steps` in turn, and close it.
    fn start(&self, steps: &[Step]) -> Started {
        let steps: Vec<Value> = steps
            .iter()
            .map(|step| match step {
                Step::Page => json!("page"),
                Step::Save(note) => json!({ "save": note }),
                Step::Shown => json!("shown"),
                Step::Blank => json!("blank"),
                Step::Check => json!("check"),
                Step::Crash => json!("crash"),
            })
            .collect();
        let answer = self.data.path().join("answer.json");
        let _ = std::fs::remove_file(&answer);
        let start = json!({
            "data": self.data.path(),
            "url": self.url,
            "key": self.key.public(),
            "build": self.build,
            "background": self.background,
            "steps": steps,
            "answer": answer,
        });
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["a_start", "--exact", "--ignored", "--nocapture"])
            .env("UPDATES_START", start.to_string())
            .output()
            .unwrap();
        let answered = std::fs::read_to_string(&answer).unwrap_or_else(|_| {
            panic!("the app didn't start: {}", String::from_utf8_lossy(&output.stderr));
        });
        let answered: Value = serde_json::from_str(&answered).unwrap();
        Started {
            on_trial: answered["on_trial"].as_bool().unwrap(),
            steps: answered["steps"].as_array().unwrap().clone(),
        }
    }

    /// The first page, and that it's all there: its script and styles load.
    fn page(&self, steps: &[Step]) -> (String, Started) {
        let steps: Vec<Step> = std::iter::once(Step::Page).chain(steps.iter().copied()).collect();
        let started = self.start(&steps);
        let page = &started.steps[0];
        assert_eq!(page["status"], 200, "{page}");
        assert_eq!(page["missing"], json!([]), "{page}");
        (page["html"].as_str().unwrap().to_owned(), started)
    }

    /// Publish `files` as the app's newest update.
    fn publish(&mut self, files: &BTreeMap<String, Vec<u8>>) {
        let manifest = self.manifest(files);
        self.put(&manifest.sign(&self.key), files);
    }

    fn manifest(&mut self, files: &BTreeMap<String, Vec<u8>>) -> Manifest {
        self.clock += 1000;
        Manifest {
            app: APP.to_owned(),
            build: self.build,
            created: self.clock,
            built_in: files.is_empty(),
            files: files.iter().map(|(path, contents)| File::new(path.as_str(), contents)).collect(),
        }
    }

    fn put(&self, signed: &str, files: &BTreeMap<String, Vec<u8>>) {
        std::fs::create_dir_all(self.site.path().join("files")).unwrap();
        for (path, contents) in files {
            let address = File::new(path.as_str(), contents).address();
            std::fs::write(self.site.path().join(address), contents).unwrap();
        }
        std::fs::write(self.site.path().join(format!("{}.json", self.build)), signed).unwrap();
    }

    fn laravel(&self, path: &str) -> PathBuf {
        self.data.path().join("laravel").join(path)
    }

    fn state(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.data.path().join("updates/state.json")).unwrap()).unwrap()
    }

    /// The updates whose files the phone keeps.
    fn kept(&self) -> usize {
        let entries = std::fs::read_dir(self.data.path().join("updates")).unwrap().flatten();
        entries.filter(|entry| entry.path().is_dir()).count()
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

/// The app's own files, as `laranative updates publish` finds them: every one the app carries.
fn own_files() -> BTreeMap<String, Vec<u8>> {
    fn add(dir: &Dir<'_>, folder: &str, files: &mut BTreeMap<String, Vec<u8>>) {
        for file in dir.files() {
            files.insert(format!("{folder}/{}", file.path().display()), file.contents().to_vec());
        }
        for dir in dir.dirs() {
            add(dir, folder, files);
        }
    }
    let mut files = BTreeMap::new();
    add(&PUBLIC, "public", &mut files);
    add(&VIEWS, "resources/views", &mut files);
    files.remove("public/hot");
    files
}

/// The app's files as a new build of the frontend leaves them: its script changed, and so named
/// anew, in Vite's manifest too; and `title` in its view.
fn update(name: &str) -> BTreeMap<String, Vec<u8>> {
    let mut files = own_files();
    let script = files
        .keys()
        .find(|path| path.starts_with("public/build/assets/app-") && path.ends_with(".js"))
        .expect("the notes example isn't built: npm run build in examples/notes")
        .clone();
    let old = script.rsplit('/').next().unwrap().to_owned();
    let new = format!("app-{name}.js");
    let mut contents = files.remove(&script).unwrap();
    contents.extend(format!("\n/* {name} */").bytes());
    files.insert(script.replace(&old, &new), contents);
    let texts: Vec<String> =
        files.keys().filter(|path| path.ends_with(".json") || path.ends_with(".js")).cloned().collect();
    for path in texts {
        if let Ok(text) = String::from_utf8(files[&path].clone()) {
            files.insert(path, text.replace(&old, &new).into_bytes());
        }
    }
    let view = files.get_mut("resources/views/app.html").unwrap();
    let html = String::from_utf8(view.clone()).unwrap();
    *view = html.replace("<head>", &format!("<head><meta name=\"look\" content=\"{name}\">")).into_bytes();
    files
}

/// Whether `html` is the update `name`'s, in its view and its script alike.
fn is(html: &str, name: &str) -> bool {
    let (view, script) = (html.contains(&format!("content=\"{name}\"")), html.contains(&format!("/app-{name}.js")));
    assert_eq!(view, script, "half of {name}: {html}");
    view
}

fn is_own(html: &str) -> bool {
    !html.contains("name=\"look\"")
}

/// Not a test: one start of the app, in a process of its own.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "what the other tests run"]
async fn a_start() {
    let Ok(start) = std::env::var("UPDATES_START") else { return };
    let start: Value = serde_json::from_str(&start).unwrap();
    let text = |key: &str| start[key].as_str().unwrap().to_owned();
    let build = u32::try_from(start["build"].as_u64().unwrap()).unwrap();
    let mut options = Options::new(text("data"), ORIGIN).bundle(Bundle::new(&PUBLIC, &VIEWS)).updates(Updates::new(
        APP,
        build,
        text("url"),
        text("key"),
    ));
    if start["background"] == true {
        options = options.in_background();
    }
    let native = NativeApp::start(app::configure(), options).await.unwrap();

    let mut answer = json!({ "on_trial": native.is_on_trial(), "steps": [] });
    let get =
        |uri: &str| Request::get(uri).header("accept", "text/html,application/xhtml+xml").body(Bytes::new()).unwrap();
    for step in start["steps"].as_array().unwrap() {
        let done = match step.as_str() {
            Some("page") => {
                let page = native.handle(get("/")).await;
                let html = String::from_utf8_lossy(page.body()).into_owned();
                let mut missing = Vec::new();
                for asset in html.split('"').filter(|part| part.contains("/build/")) {
                    let path = &asset[asset.find("/build/").unwrap()..];
                    let status = native.handle(Request::get(path).body(Bytes::new()).unwrap()).await.status();
                    if !status.is_success() {
                        missing.push(path.to_owned());
                    }
                }
                json!({ "status": page.status().as_u16(), "html": html, "missing": missing })
            }
            Some("shown") => json!(native.end_trial(Ok(()))),
            Some("blank") => json!(native.end_trial(Err("a script failed"))),
            Some("check") => match native.check_for_updates().await {
                Ok(found) => json!(format!("{found:?}")),
                Err(error) => json!(error.to_string()),
            },
            Some("crash") => {
                std::fs::write(text("answer"), answer.to_string()).unwrap();
                std::process::abort();
            }
            _ => {
                let note = json!({ "body": step["save"] }).to_string();
                let request =
                    Request::post("/notes").header("origin", ORIGIN).header("content-type", "application/json");
                native.handle(request.body(Bytes::from(note)).unwrap()).await;
                json!(null)
            }
        };
        answer["steps"].as_array_mut().unwrap().push(done);
    }
    std::fs::write(text("answer"), answer.to_string()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_is_there_when_the_app_next_starts_and_stays_once_its_shown() {
    let mut phone = Phone::new().await;
    // Nothing's published yet...
    let (html, started) = phone.page(&[Step::Save("Written before the update"), Step::Check]);
    assert!(is_own(&html) && !started.on_trial);
    assert_eq!(started.steps[2], "Nothing");
    phone.asked();

    phone.publish(&update("one"));
    let (html, started) = phone.page(&[Step::Check, Step::Page]);
    assert!(is_own(&html));
    assert_eq!(started.steps[1], "Update");
    // The app that's running keeps the files it started with, all of them...
    assert!(is_own(started.steps[2]["html"].as_str().unwrap()));
    assert_eq!(started.steps[2]["missing"], json!([]));
    // ...and only what changed was downloaded, after the manifest.
    let own = own_files();
    let changed = update("one").iter().filter(|(path, contents)| own.get(*path) != Some(contents)).count();
    let asked = phone.asked();
    assert_eq!(asked[0], format!("{BUILD}.json"));
    assert_eq!(asked.len(), 1 + changed, "{asked:?}");
    assert!(changed < own.len(), "every file changed");

    let (html, started) = phone.page(&[Step::Shown, Step::Check]);
    assert!(is(&html, "one") && started.on_trial);
    assert_eq!(started.steps[2], "Nothing");
    assert!(html.contains("Written before the update"), "the app's data stays: {html}");
    for _ in 0..3 {
        let (html, started) = phone.page(&[]);
        assert!(is(&html, "one") && !started.on_trial);
    }

    // The next one replaces it, and its files go...
    phone.publish(&update("two"));
    assert_eq!(phone.start(&[Step::Check]).steps[0], "Update");
    assert_eq!(phone.kept(), 2);
    let (html, _) = phone.page(&[Step::Shown]);
    assert!(is(&html, "two"));
    assert_eq!(phone.kept(), 1);
    assert!(!phone.laravel("public/build/assets/app-one.js").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_brings_translations_and_the_way_back_takes_them() {
    let mut phone = Phone::new().await;
    let mut files = update("one");
    files.insert("lang/es.json".to_owned(), br#"{"Save":"Guardar"}"#.to_vec());
    phone.publish(&files);
    phone.start(&[Step::Check]);
    let (html, _) = phone.page(&[Step::Shown]);
    assert!(is(&html, "one"));
    assert_eq!(std::fs::read_to_string(phone.laravel("lang/es.json")).unwrap(), r#"{"Save":"Guardar"}"#);

    // One with none leaves the app's own, which here are none either...
    phone.publish(&update("two"));
    phone.start(&[Step::Check]);
    let (html, _) = phone.page(&[Step::Shown]);
    assert!(is(&html, "two") && !phone.laravel("lang/es.json").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_whose_page_stays_blank_is_left_for_what_the_app_had() {
    let mut phone = Phone::new().await;
    phone.publish(&update("good"));
    phone.start(&[Step::Check]);
    phone.page(&[Step::Shown]);

    phone.publish(&update("bad"));
    phone.start(&[Step::Check]);
    let (html, started) = phone.page(&[Step::Blank, Step::Shown, Step::Check]);
    assert!(is(&html, "bad") && started.on_trial);
    assert_eq!(started.steps[1], true, "it's what has the app go back");
    // It isn't downloaded again, however often it's offered...
    assert_eq!(started.steps[3], "Nothing");
    let (html, started) = phone.page(&[Step::Check]);
    assert!(is(&html, "good") && !started.on_trial);
    assert_eq!(started.steps[1], "Nothing");

    // ...and its fix is.
    phone.publish(&update("fixed"));
    phone.start(&[Step::Check]);
    let (html, _) = phone.page(&[Step::Shown]);
    assert!(is(&html, "fixed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_that_takes_the_app_down_gets_two_starts() {
    let mut phone = Phone::new().await;
    phone.page(&[]);
    phone.publish(&update("bad"));
    phone.start(&[Step::Check]);
    for _ in 0..2 {
        assert!(phone.start(&[Step::Crash]).on_trial);
    }
    let (html, started) = phone.page(&[Step::Check]);
    assert!(is_own(&html) && !started.on_trial);
    assert_eq!(started.steps[1], "Nothing", "it isn't tried again");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_whose_views_cant_be_rendered_is_left() {
    let mut phone = Phone::new().await;
    phone.page(&[]);
    let mut files = update("bad");
    files.insert("resources/views/app.html".to_owned(), b"{{ no_such_function() }}".to_vec());
    phone.publish(&files);
    phone.start(&[Step::Check]);
    // Laravel's own error page is a page like any other to the webview: it can't say it works...
    let started = phone.start(&[Step::Page, Step::Shown]);
    assert_eq!(started.steps[0]["status"], 500);
    let (html, _) = phone.page(&[]);
    assert!(is_own(&html));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fix_that_comes_while_an_update_fails_is_next() {
    let mut phone = Phone::new().await;
    phone.publish(&update("bad"));
    phone.start(&[Step::Check]);
    phone.publish(&update("fixed"));
    let started = phone.start(&[Step::Page, Step::Check, Step::Blank]);
    assert!(is(started.steps[0]["html"].as_str().unwrap(), "bad"));
    assert_eq!(started.steps[1], "Update");
    let (html, started) = phone.page(&[Step::Shown]);
    assert!(is(&html, "fixed") && started.on_trial);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_build_from_the_stores_leaves_updates_behind() {
    let mut phone = Phone::new().await;
    phone.publish(&update("old"));
    phone.start(&[Step::Check]);
    phone.page(&[Step::Save("Kept across builds"), Step::Shown]);

    phone.build += 1;
    let (html, started) = phone.page(&[Step::Check]);
    assert!(is_own(&html) && !started.on_trial);
    assert!(html.contains("Kept across builds"), "{html}");
    assert_eq!(started.steps[1], "Nothing", "the old build's update isn't this one's");
    assert_eq!(phone.kept(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_publisher_can_send_phones_back_to_the_apps_own_files() {
    let mut phone = Phone::new().await;
    phone.publish(&update("one"));
    phone.start(&[Step::Check]);
    phone.page(&[Step::Shown]);
    phone.publish(&BTreeMap::new());
    let (html, started) = phone.page(&[Step::Check]);
    assert!(is(&html, "one"));
    assert_eq!(started.steps[1], "BuiltIn");
    let (html, started) = phone.page(&[Step::Check]);
    assert!(is_own(&html) && !started.on_trial);
    assert_eq!(started.steps[1], "Nothing");
    // ...and on again.
    phone.publish(&update("two"));
    phone.start(&[Step::Check]);
    let (html, _) = phone.page(&[]);
    assert!(is(&html, "two"));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_publishers_newest_update_for_this_build_is_taken() {
    let mut phone = Phone::new().await;
    phone.page(&[]);
    let files = update("one");
    let refused = |phone: &Phone, because: &str| {
        let (html, started) = phone.page(&[Step::Check]);
        let said = started.steps[1].as_str().unwrap();
        assert!(is_own(&html) && said.contains(because), "{said}");
        assert_eq!(phone.state()["next"], json!(null));
    };

    // Somebody else's, however it's served...
    let (other, _) = SigningKey::generate().unwrap();
    let manifest = phone.manifest(&files);
    phone.put(&manifest.sign(&other), &files);
    refused(&phone, "isn't signed with the app's key");
    // ...one for another build...
    phone.put(&Manifest { build: BUILD + 1, ..manifest.clone() }.sign(&phone.key), &files);
    refused(&phone, "it's for com.laranative.notes, build 1002004");
    // ...one that reaches outside what an update may change...
    let key = File::new("public/../storage/app.key", b"x");
    phone.put(&Manifest { files: vec![key], ..manifest.clone() }.sign(&phone.key), &files);
    refused(&phone, "it can't have the file `public/../storage/app.key`");
    // ...a file changed on the web server, at its length and longer...
    phone.put(&manifest.sign(&phone.key), &files);
    let script = manifest.files.iter().find(|file| file.path.ends_with("app-one.js")).unwrap();
    let served = phone.site.path().join(script.address());
    let mut contents = std::fs::read(&served).unwrap();
    contents[0] ^= 1;
    std::fs::write(&served, &contents).unwrap();
    refused(&phone, "app-one.js");
    contents.push(b' ');
    std::fs::write(&served, &contents).unwrap();
    refused(&phone, "isn't what the update says it is");
    // ...and one that isn't all there.
    std::fs::remove_file(&served).unwrap();
    refused(&phone, "answered 404");

    // An old one, signed as it should be, doesn't take a phone back.
    phone.publish(&update("two"));
    phone.start(&[Step::Check]);
    phone.page(&[Step::Shown]);
    phone.put(&manifest.sign(&phone.key), &files);
    let (html, started) = phone.page(&[Step::Check]);
    assert!(is(&html, "two"));
    assert_eq!(started.steps[1], "the update is older than one already seen");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_or_a_file_cut_short_is_made_good() {
    let mut phone = Phone::new().await;
    phone.publish(&update("one"));
    phone.start(&[Step::Check]);
    phone.page(&[Step::Shown]);

    // The phone went off as the files were going in: there's no stamp, and only some of them...
    std::fs::remove_file(phone.laravel(".bundle")).unwrap();
    std::fs::remove_dir_all(phone.laravel("public/build")).unwrap();
    let (html, _) = phone.page(&[]);
    assert!(is(&html, "one"));

    // ...and here it kept half of one it had downloaded too: the app's own files do, and the
    // update comes again, as nothing says it doesn't work.
    std::fs::remove_file(phone.laravel(".bundle")).unwrap();
    let id = phone.state()["current"].as_str().unwrap().to_owned();
    std::fs::write(phone.data.path().join("updates").join(id).join("public/build/assets/app-one.js"), "half").unwrap();
    let (html, started) = phone.page(&[Step::Check]);
    assert!(is_own(&html));
    assert_eq!(started.steps[1], "Update");
    let (html, _) = phone.page(&[]);
    assert!(is(&html, "one"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_in_the_background_leaves_trying_an_update_to_one_that_can_show_it() {
    let mut phone = Phone::new().await;
    phone.page(&[]);
    phone.publish(&update("one"));
    phone.start(&[Step::Check]);
    phone.background = true;
    for _ in 0..3 {
        let (html, started) = phone.page(&[]);
        assert!(is_own(&html) && !started.on_trial);
    }
    phone.background = false;
    let (html, started) = phone.page(&[Step::Shown]);
    assert!(is(&html, "one") && started.on_trial);
    phone.background = true;
    let (html, _) = phone.page(&[]);
    assert!(is(&html, "one"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_with_no_updates_keeps_nothing_of_them() {
    let data = tempfile::tempdir().unwrap();
    let options = Options::new(data.path(), ORIGIN).bundle(Bundle::new(&PUBLIC, &VIEWS));
    let native = NativeApp::start(app::configure(), options).await.unwrap();
    assert!(!native.is_on_trial() && !native.end_trial(Err("nothing to end")));
    assert_eq!(format!("{:?}", native.check_for_updates().await.unwrap()), "Nothing");
    let kept: Vec<_> = std::fs::read_dir(data.path()).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(kept, ["laravel"]);
    // Its files are stamped as they always were: a digest of what the app carries.
    let stamp = std::fs::read_to_string(data.path().join("laravel/.bundle")).unwrap();
    assert!(stamp.len() == 16 && stamp.bytes().all(|byte| byte.is_ascii_hexdigit()), "{stamp}");
    assert!(Path::new(&data.path().join("laravel/public/build/manifest.json")).exists());
}
