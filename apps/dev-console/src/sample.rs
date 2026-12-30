//! A stand-in dev server, with a phone, an emulator, an iOS simulator and a few entries: for the
//! console's tests, and for working on its pages with `cargo run -p laranative-dev-console`.

use std::sync::{Mutex, PoisonError};

use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, StreamExt};
use laranative_dev_protocol::{Entry, EntryKind, ServerState};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::{DevApp, DevServer, Overview, Server};

pub struct Sample {
    entries: Mutex<Vec<Entry>>,
    live: Option<broadcast::Sender<Entry>>,
    actions: Mutex<Vec<String>>,
    pairing: Mutex<Value>,
}

impl Sample {
    /// A dev server whose feed goes on, for entries [`record`](Self::record)ed later.
    #[must_use]
    pub fn new() -> Self {
        Self { live: Some(broadcast::channel(64).0), ..Self::finished() }
    }

    /// A dev server whose feed ends with what it has kept, as a test reads it.
    #[must_use]
    pub fn finished() -> Self {
        let kinds = [
            EntryKind::Server { state: ServerState::Building, message: "Starting".to_owned() },
            EntryKind::Server { state: ServerState::Running, message: "The app is ready (2.4s)".to_owned() },
            EntryKind::Phone { connected: true, device: "Pixel 9".to_owned(), ready: true },
            EntryKind::Request {
                method: "GET".to_owned(),
                path: "/".to_owned(),
                status: 200,
                duration_us: 1840,
                inertia: false,
                location: None,
                asset: false,
                csrf: false,
            },
            EntryKind::NativeCall {
                function: "Device.GetInfo".to_owned(),
                parameters: json!({}),
                duration_us: 12_300,
                error: None,
            },
            EntryKind::Log {
                level: "INFO".to_owned(),
                target: "app::http".to_owned(),
                message: "Saved the note".to_owned(),
            },
        ];
        let entries =
            kinds.into_iter().zip(1..).map(|(kind, id)| Entry { id, at: 1_767_225_600_000 + id * 1000, kind });
        Self {
            entries: Mutex::new(entries.collect()),
            live: None,
            actions: Mutex::new(Vec::new()),
            pairing: Mutex::new(Value::Null),
        }
    }

    /// Record `kind` now, as the dev server records what happens.
    pub fn record(&self, kind: EntryKind) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let id = entries.last().map_or(1, |entry| entry.id + 1);
        let entry = Entry { id, at: 1_767_225_600_000 + id * 1000, kind };
        entries.push(entry.clone());
        if let Some(live) = &self.live {
            let _ = live.send(entry);
        }
    }

    /// What the console asked the devices to do, as `serial action`.
    pub fn actions(&self) -> Vec<String> {
        self.actions.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn did(&self, action: String) {
        self.actions.lock().unwrap_or_else(PoisonError::into_inner).push(action);
    }
}

impl Default for Sample {
    fn default() -> Self {
        Self::new()
    }
}

impl DevServer for Sample {
    fn overview(&self) -> Overview {
        Overview {
            app: "http://192.168.1.20:8000".to_owned(),
            link: "https://laranative.com/connect#url=http%3A%2F%2F192.168.1.20%3A8000&token=sample".to_owned(),
            qr: QR.to_owned(),
            phone: Some("Pixel 9".to_owned()),
            phone_ready: true,
            server: Server { state: ServerState::Running, message: None },
            dev_app: Some(DevApp {
                url: "http://192.168.1.20:8000/_laranative/dev-app.apk".to_owned(),
                qr: QR.to_owned(),
            }),
        }
    }

    fn entries(&self) -> Vec<Entry> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn follow(&self) -> BoxStream<'static, Entry> {
        let Some(live) = &self.live else { return stream::empty().boxed() };
        stream::unfold(live.subscribe(), |mut live| async move {
            loop {
                match live.recv().await {
                    Ok(entry) => return Some((entry, live)),
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        })
        .boxed()
    }

    fn devices(&self) -> BoxFuture<'_, Value> {
        Box::pin(async {
            json!({
                "adb": true,
                "devices": [{
                    "serial": "emulator-5554",
                    "model": "Pixel 9",
                    "emulator": true,
                    "wireless": false,
                    "state": "device",
                    "android": "16",
                    "avd": "Pixel_9",
                    "usb": true,
                    "webviews": [{
                        "target": "emulator-5554/1",
                        "package": "com.laranative.dev",
                        "title": "Notes",
                        "url": "http://192.168.1.20:8000/",
                        "devtools": null,
                        "ours": true,
                        "visible": true,
                    }],
                }],
                "emulators": [{ "name": "Pixel_9", "running": true }, { "name": "Pixel_Tablet", "running": false }],
                "iphones": [{
                    "udid": "00008150-000A1B2C3D4E5F6A",
                    "name": "Taylor's iPhone",
                    "ios": "26.5",
                    "connected": true,
                }],
                "xcode": true,
                "simulators": [{
                    "udid": SIMULATOR,
                    "name": "iPhone 17",
                    "runtime": "iOS 26.5",
                }],
            })
        })
    }

    fn act(&self, serial: String, action: String) -> BoxFuture<'_, Result<String, String>> {
        Box::pin(async move {
            if serial == SIMULATOR {
                return Err(
                    "The console shows a simulator's screen, and does nothing else on it: use the Simulator app."
                        .to_owned(),
                );
            }
            if serial != "emulator-5554" {
                return Err("That device isn't connected, or hasn't allowed USB debugging yet.".to_owned());
            }
            self.did(format!("{serial} {action}"));
            Ok(if action == "connect" { "Opened LaraNative Dev with this app.".to_owned() } else { String::new() })
        })
    }

    fn start_emulator(&self, name: String) -> BoxFuture<'_, Result<String, String>> {
        Box::pin(async move {
            self.did(format!("start {name}"));
            Ok(format!("Starting {name}: it shows up here once it has booted."))
        })
    }

    fn start_pairing(&self) -> Result<(), String> {
        self.did("pair".to_owned());
        *self.pairing.lock().unwrap_or_else(PoisonError::into_inner) =
            json!({ "name": "laranative-sample", "state": "waiting", "message": "", "qr": QR });
        Ok(())
    }

    fn pairing(&self) -> Value {
        self.pairing.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// The sample's iOS simulator.
const SIMULATOR: &str = "CEEA2F56-2D56-4C00-9804-CC452CC9844F";

/// A QR code's shape, for a sample's codes, which nothing needs to scan.
const QR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21"><path d="M0 0h7v7H0zM14 0h7v7h-7zM0 14h7v7H0zM9 9h3v3H9zM14 14h3v3h-3zM18 18h3v3h-3z"/></svg>"#;
