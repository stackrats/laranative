//! LaraNative Dev's home screen, as the phone gets it, with a stand-in for the phone shell.

use std::sync::{Arc, Mutex, OnceLock};

use app::connection::{self, Shell, Stage, Status};
use laranative::NativeEvent;
use laranative::testing::AssertScreen;
use laravel::testing::prelude::*;
use serde_json::json;
use tokio::sync::{Mutex as AsyncMutex, MutexGuard};

/// The phone shell, as these tests play it: what it was asked to connect, and how it's going.
#[derive(Default)]
struct Phone {
    links: Mutex<Vec<String>>,
    status: Mutex<Status>,
    answers: Mutex<Vec<bool>>,
    demos: Mutex<usize>,
}

impl Shell for Phone {
    fn connect(&self, link: String) {
        self.links.lock().unwrap().push(link);
    }

    fn approve(&self) {
        self.answers.lock().unwrap().push(true);
    }

    fn decline(&self) {
        self.answers.lock().unwrap().push(false);
    }

    fn demo(&self) {
        *self.demos.lock().unwrap() += 1;
    }

    fn retry(&self) {}

    fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn version(&self) -> String {
        "9.8.7".to_owned()
    }
}

/// The app installs one shell per process. Give each test exclusive use of its stand-in.
async fn phone() -> MutexGuard<'static, Arc<Phone>> {
    static PHONE: OnceLock<AsyncMutex<Arc<Phone>>> = OnceLock::new();
    let phone = PHONE
        .get_or_init(|| {
            let phone = Arc::new(Phone::default());
            connection::install(phone.clone());
            AsyncMutex::new(phone)
        })
        .lock()
        .await;
    phone.links.lock().unwrap().clear();
    *phone.status.lock().unwrap() = Status::default();
    phone.answers.lock().unwrap().clear();
    *phone.demos.lock().unwrap() = 0;
    phone
}

const LINK: &str = "laranative-dev://connect?url=http%3A%2F%2F192.168.1.20%3A8000&token=abc123";

#[laravel::test]
async fn home_offers_a_scan_a_pasted_link_and_how_it_works(app: Application) -> laravel::Result<()> {
    let _phone = phone().await;
    app.get("/").await.assert_screen(|screen| {
        screen
            .sees("Lara")
            .sees("Native")
            .has("image")
            .taps("Scan QR code", "/scan")
            .taps("Try the demo", "/demo")
            .taps("Connect", "/connect")
            .taps("Privacy policy", "https://laranative.com/privacy")
            .sees("Run laranative dev")
            .sees("LaraNative Dev 9.8.7")
            .doesnt_see("Recent");
    });
    Ok(())
}

#[laravel::test]
async fn a_pasted_link_connects_and_one_thats_not_a_code_is_refused(app: Application) -> laravel::Result<()> {
    let phone = phone().await;
    app.post("/connect").json(json!({ "link": "https://example.com/somewhere" })).await.assert_invalid(&["link"]);
    assert!(phone.links.lock().unwrap().is_empty());

    app.post("/connect").json(json!({ "link": format!("  {LINK}  ") })).await.assert_redirect_to("/");
    assert_eq!(phone.links.lock().unwrap().as_slice(), &[LINK]);
    Ok(())
}

#[laravel::test]
async fn an_app_opened_is_kept_to_open_again_and_can_be_forgotten(app: Application) -> laravel::Result<()> {
    let phone = phone().await;
    // The shell reports the app open...
    NativeEvent {
        name: connection::OPENED.to_owned(),
        payload: json!({ "url": "http://192.168.1.20:8000", "link": LINK }),
    }
    .dispatch()
    .await?;

    let home = app.get("/").await;
    home.assert_screen(|screen| {
        screen.sees("Recent").sees("Opened").taps("192.168.1.20:8000", "/servers/1");
        // The link holds the dev server's token: it stays on the phone, off the screens...
        assert!(!screen.json().to_string().contains("abc123"));
    });

    app.post("/servers/1").json(json!({})).await.assert_redirect_to("/");
    assert_eq!(phone.links.lock().unwrap().as_slice(), &[LINK]);

    let forgot = app.delete("/servers/1").json(json!({})).await;
    forgot.assert_redirect_to("/");
    app.get("/").with_cookies_from(&forgot).await.assert_screen(|screen| {
        screen.message("Forgotten").doesnt_see("192.168.1.20");
    });
    Ok(())
}

#[laravel::test]
async fn the_connection_shows_how_its_going_and_asks_before_connecting(app: Application) -> laravel::Result<()> {
    let phone = phone().await;
    *phone.status.lock().unwrap() =
        Status { stage: Stage::Building, message: "Building your app…".to_owned(), ..Status::default() };
    app.get("/").await.assert_screen(|screen| {
        screen.sees("Waiting for your app to build").sees("Building your app…").has("progress");
    });

    *phone.status.lock().unwrap() = Status {
        stage: Stage::Failed,
        message: "Android is keeping this app off your local network.".to_owned(),
        settings: true,
        retry: true,
        ..Status::default()
    };
    app.get("/").await.assert_screen(|screen| {
        screen
            .sees("Couldn't connect")
            .sees("off your local network")
            .taps("Try again", "/retry")
            .taps("Open app settings", "/settings");
    });

    // A dev server not connected to before is asked about first (in this test, as the status is
    // the one phone's)...
    *phone.status.lock().unwrap() =
        Status { stage: Stage::Asking, server: "192.168.1.20:8000".to_owned(), ..Status::default() };
    app.get("/").await.assert_screen(|screen| {
        screen
            .sees("Connect to 192.168.1.20:8000?")
            .sees("encrypted connection")
            .sees("approximate or precise location")
            .sees("without asking again")
            .doesnt_see("isn't on your local network")
            .taps("Connect", "/approve")
            .taps("Don't connect", "/decline")
            .doesnt_see("Couldn't connect");
    });
    // ...one elsewhere than the local network with a warning...
    *phone.status.lock().unwrap() =
        Status { stage: Stage::Asking, server: "203.0.113.9:8000".to_owned(), elsewhere: true, ..Status::default() };
    app.get("/").await.assert_screen(|screen| {
        screen.sees("Connect to 203.0.113.9:8000?").sees("isn't on your local network").sees("don't connect");
    });
    *phone.status.lock().unwrap() = Status::default();

    // ...and the owner's answer goes to the shell.
    app.post("/approve").json(json!({})).await.assert_redirect_to("/");
    app.post("/decline").json(json!({})).await.assert_redirect_to("/");
    assert_eq!(phone.answers.lock().unwrap().as_slice(), &[true, false]);
    Ok(())
}

#[laravel::test]
async fn the_demo_opens_from_the_home_screen_or_its_code(app: Application) -> laravel::Result<()> {
    let phone = phone().await;
    app.post("/demo").json(json!({})).await.assert_redirect_to("/");
    assert_eq!(*phone.demos.lock().unwrap(), 1);

    // On its way, it isn't a laptop, and it isn't offered again...
    *phone.status.lock().unwrap() =
        Status { stage: Stage::Laptop, message: "Connecting…".to_owned(), demo: true, ..Status::default() };
    app.get("/").await.assert_screen(|screen| {
        screen.sees("Opening the demo").sees("Connecting…").doesnt_see("laptop…").doesnt_see("Try the demo");
    });
    *phone.status.lock().unwrap() =
        Status { stage: Stage::Failed, message: "It's full.".to_owned(), retry: true, demo: true, ..Status::default() };
    app.get("/").await.assert_screen(|screen| {
        screen.sees("The demo isn't open").sees("It's full.").taps("Try again", "/retry").doesnt_see("Try the demo");
    });

    // A code for it asks first, as any does, without the warning about a stranger's server...
    *phone.status.lock().unwrap() =
        Status { stage: Stage::Asking, server: "demo.laranative.com:8443".to_owned(), demo: true, ..Status::default() };
    app.get("/").await.assert_screen(|screen| {
        screen
            .sees("Open LaraNative's demo?")
            .sees("demo.laranative.com:8443")
            .taps("Open the demo", "/approve")
            .taps("Not now", "/decline")
            .doesnt_see("don't connect")
            .doesnt_see("With permission")
            .doesnt_see("Try the demo");
    });
    Ok(())
}
