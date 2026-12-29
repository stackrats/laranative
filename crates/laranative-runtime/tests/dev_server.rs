//! The dev server, with this test playing the phone over a real WebSocket.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use include_dir::{Dir, include_dir};
use laranative_dev_protocol::{ConnectLink, EntryKind, ToHost, ToPhone};
use laranative_runtime::Bundle;
use laranative_runtime::dev::DevServer;
use laravel::config::Env;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::Message;

static PUBLIC: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../examples/notes/public");
static VIEWS: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../examples/notes/resources/views");

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_runs_the_apps_native_calls_and_sends_back_events() {
    let data = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let url = format!("http://{address}");
    let link = ConnectLink::new(url.parse().unwrap(), "test-token");

    let server =
        DevServer::start(app::configure().replace_env(environment(data.path(), &url)), link.clone()).await.unwrap();
    tokio::spawn(server.serve(listener, std::future::pending()));

    // A code from another server is refused...
    let mut wrong = link.clone();
    wrong.token = "another-token".into();
    assert!(tokio_tungstenite::connect_async(wrong.socket_url().as_str()).await.is_err());

    let phone = Phone::connect(&link).await;
    eventually(laranative::is_available).await;

    let page = http(address, "GET", "/", "").await;
    assert!(page.contains("Notes"), "{page}");

    let stored = http(address, "POST", "/notes", r#"{"body":"Written on the laptop"}"#).await;
    assert!(stored.starts_with("HTTP/1.1 302"), "{stored}");
    let toast = phone.calls().into_iter().find(|(function, _)| function == "Dialog.Toast");
    assert_eq!(toast.map(|(_, parameters)| parameters["message"].clone()), Some("Note saved".into()));
    assert!(http(address, "GET", "/", "").await.contains("Written on the laptop"));

    // The phone's answer to the clear alert reaches the app's listener, then the page...
    phone.send(ToHost::Event {
        event: laranative::dialog::BUTTON_PRESSED.into(),
        payload: serde_json::json!({ "index": 1, "label": "Delete all", "id": "clear-notes" }),
    });
    eventually(|| phone.page_events().contains(&laranative::dialog::BUTTON_PRESSED.to_owned())).await;
    assert!(!http(address, "GET", "/", "").await.contains("Written on the laptop"));

    // The phone's inspector is told what the app did, as it happens...
    eventually(|| {
        let telemetry = phone.telemetry();
        telemetry.iter().any(|kind| matches!(kind, EntryKind::Request { method, path, status: 302, .. } if method == "POST" && path == "/notes"))
            && telemetry.iter().any(|kind| matches!(kind, EntryKind::NativeCall { function, error: None, .. } if function == "Dialog.Toast"))
            && telemetry.iter().any(|kind| matches!(kind, EntryKind::NativeEvent { event, .. } if event == laranative::dialog::BUTTON_PRESSED))
            && telemetry.iter().any(|kind| matches!(kind, EntryKind::Phone { connected: true, device, ready: true } if device == "Test phone"))
    })
    .await;

    // ...and `laranative dev` can read the same, from this computer, for the dev console, but not
    // a web page that reached this computer by another name...
    let state = http(address, "GET", "/_laranative/state", "").await;
    assert!(state.contains(r#""phone":"Test phone""#), "{state}");
    let stream = sse_until(address, "/_laranative/stream", r#""kind":"native_call""#).await;
    assert!(stream.contains(r#""function":"Dialog.Toast""#), "{stream}");
    for path in ["/_laranative/state", "/_laranative/stream"] {
        let rebound =
            raw(address, &format!("GET {path} HTTP/1.1\r\nHost: rebound.example:8000\r\nConnection: close\r\n\r\n"))
                .await;
        assert!(rebound.starts_with("HTTP/1.1 403"), "{path}: {rebound}");
    }

    // Anyone else on the network gets nothing of the app without the token: not its pages, and
    // not the phone's session, whose cookies this keeps...
    let elsewhere = |path: &str, extra: &str| {
        format!(
            "GET {path} HTTP/1.1\r\nHost: 192.168.1.20:8000\r\nAccept: text/html\r\n{extra}Connection: close\r\n\r\n"
        )
    };
    let refused = raw(address, &elsewhere("/", "")).await;
    assert!(refused.starts_with("HTTP/1.1 403") && !refused.contains("Notes"), "{refused}");
    let posted = raw(address, "POST /notes HTTP/1.1\r\nHost: 192.168.1.20:8000\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").await;
    assert!(posted.starts_with("HTTP/1.1 403"), "{posted}");
    assert!(
        raw(address, &elsewhere("/", "X-LaraNative-Dev-Token: another-token\r\n")).await.starts_with("HTTP/1.1 403")
    );
    let page = raw(address, &elsewhere("/", "X-LaraNative-Dev-Token: test-token\r\n")).await;
    assert!(page.contains("Notes") && page.contains("/build/assets/app-"), "{page}");
    assert!(!page.contains("cdn.example.com"), "{page}");

    // ...which LaraNative Dev's webview has, as a cookie, from the session link it opens first...
    let session = raw(address, &elsewhere("/_laranative/session?token=test-token&to=/%3Fa%3D1", "")).await;
    assert!(session.starts_with("HTTP/1.1 303") && session.contains("location: /?a=1"), "{session}");
    let cookie = session
        .lines()
        .find_map(|line| line.strip_prefix("set-cookie: "))
        .and_then(|cookie| cookie.split(';').next())
        .unwrap_or_default()
        .to_owned();
    assert!(cookie.starts_with("laranative_dev_session=") && !cookie.contains("test-token"), "{session}");
    assert!(raw(address, &elsewhere("/", &format!("Cookie: {cookie}\r\n"))).await.contains("Notes"));
    assert!(
        raw(address, &elsewhere("/_laranative/session?token=another-token&to=/", "")).await.starts_with("HTTP/1.1 403")
    );

    // The phone's files go to the app's storage only with the token (the app's directory is this
    // crate's, here, so none is sent)...
    let upload = "POST /_native/dev/files?token=another-token&name=photo.jpg HTTP/1.1\r\nHost: 192.168.1.20:8000\r\nContent-Type: application/octet-stream\r\nContent-Length: 4\r\nConnection: close\r\n\r\njpeg";
    assert!(raw(address, upload).await.starts_with("HTTP/1.1 403"));
    // ...and nothing of the app's goes without an offer of it...
    let unoffered = raw(address, &elsewhere("/_native/dev/files/AAAAAAAAAAAAAAAAAAAAAA/photo.jpg", "")).await;
    assert!(unoffered.starts_with("HTTP/1.1 404"), "{unoffered}");
}

/// A request as it is, such as from another device on the network.
async fn raw(address: SocketAddr, request: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut response)).await.unwrap().unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

/// Read server-sent events from `path` until `needle` turns up.
async fn sse_until(address: SocketAddr, path: &str, needle: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nAccept: text/event-stream\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut received = Vec::new();
    let mut buffer = [0u8; 4096];
    while !String::from_utf8_lossy(&received).contains(needle) {
        let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buffer)).await.unwrap().unwrap();
        assert!(read > 0, "the stream ended: {}", String::from_utf8_lossy(&received));
        received.extend_from_slice(&buffer[..read]);
    }
    String::from_utf8_lossy(&received).into_owned()
}

/// This test, acting as the dev client: it answers every call with `{ "success": true }`.
struct Phone {
    received: Arc<Mutex<Vec<ToPhone>>>,
    outgoing: tokio::sync::mpsc::UnboundedSender<ToHost>,
}

impl Phone {
    async fn connect(link: &ConnectLink) -> Self {
        let (socket, _) = tokio_tungstenite::connect_async(link.socket_url().as_str()).await.unwrap();
        let (mut sink, mut stream) = socket.split();
        let (outgoing, mut to_send) = tokio::sync::mpsc::unbounded_channel::<ToHost>();
        let received = Arc::new(Mutex::new(Vec::new()));

        outgoing
            .send(ToHost::Hello {
                platform: "test".into(),
                device: "Test phone".into(),
                protocol: laranative_dev_protocol::VERSION,
            })
            .unwrap();
        outgoing.send(ToHost::PreviewReady).unwrap();

        let (log, answers) = (Arc::clone(&received), outgoing.clone());
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    Some(message) = to_send.recv() => {
                        let text = serde_json::to_string(&message).unwrap();
                        if sink.send(Message::text(text)).await.is_err() { break; }
                    }
                    Some(Ok(Message::Text(text))) = stream.next() => {
                        let message: ToPhone = serde_json::from_str(&text).unwrap();
                        if let ToPhone::Call { id, .. } = &message {
                            let _ = answers.send(ToHost::Result { id: *id, value: Some(serde_json::json!({ "success": true })), error: None });
                        }
                        log.lock().unwrap().push(message);
                    }
                    else => break,
                }
            }
        });

        Self { received, outgoing }
    }

    fn send(&self, message: ToHost) {
        self.outgoing.send(message).unwrap();
    }

    fn calls(&self) -> Vec<(String, serde_json::Value)> {
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter_map(|message| match message {
                ToPhone::Call { function, parameters, .. } => Some((function.clone(), parameters.clone())),
                _ => None,
            })
            .collect()
    }

    fn telemetry(&self) -> Vec<EntryKind> {
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter_map(|message| match message {
                ToPhone::Telemetry { entry } => Some(entry.kind.clone()),
                _ => None,
            })
            .collect()
    }

    fn page_events(&self) -> Vec<String> {
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter_map(|message| match message {
                ToPhone::PageEvent { event, .. } => Some(event.clone()),
                _ => None,
            })
            .collect()
    }
}

/// A plain HTTP/1.1 request, as a phone's webview on the same network would send it.
async fn http(address: SocketAddr, method: &str, path: &str, json: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\n\
         Accept: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
        json.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}

async fn eventually(condition: impl Fn() -> bool) {
    for _ in 0..100 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the condition never held");
}

fn environment(base_path: &std::path::Path, url: &str) -> Env {
    Bundle::new(&PUBLIC, &VIEWS).install(base_path).unwrap();
    std::fs::create_dir_all(base_path.join("storage/app")).unwrap();

    let database = base_path.join("storage/app/database.sqlite");
    Env::from_iter([
        ("APP_ENV", "local".to_owned()),
        ("APP_KEY", laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::default())),
        ("APP_URL", url.to_owned()),
        // The website's, whose frontend isn't the one being worked on...
        ("ASSET_URL", "https://cdn.example.com".to_owned()),
        ("APP_BASE_PATH", base_path.display().to_string()),
        ("DB_CONNECTION", "sqlite".to_owned()),
        ("DATABASE_URL", format!("sqlite://{}?mode=rwc", database.display())),
        ("SESSION_DRIVER", "database".to_owned()),
        ("CACHE_STORE", "database".to_owned()),
        ("QUEUE_CONNECTION", "sync".to_owned()),
        ("BROADCAST_CONNECTION", "log".to_owned()),
        ("MAIL_MAILER", "log".to_owned()),
        ("INERTIA_SSR", "false".to_owned()),
        ("OTEL_SDK_DISABLED", "true".to_owned()),
    ])
}
