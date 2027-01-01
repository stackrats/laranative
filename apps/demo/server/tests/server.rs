//! The server, from a phone's side: over its encrypted connection, with a code's token.

use std::io::{BufRead as _, BufReader};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use hyper::{HeaderMap, Method, Request, StatusCode, header};
use hyper_util::rt::TokioIo;
use laranative_dev_protocol::{ConnectLink, SESSION_COOKIE};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Error as SocketError, Message};

type Tls = tokio_rustls::client::TlsStream<tokio::net::TcpStream>;

/// A server of the test's own, stopped at the end.
struct Demo {
    process: Child,
    address: SocketAddr,
    key: String,
    dir: tempfile::TempDir,
}

impl Demo {
    fn start(visitors: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let address = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|free| free.local_addr()).unwrap();
        let command = || {
            let mut command = Command::new(env!("CARGO_BIN_EXE_laranative-demo-server"));
            command
                .env("DEMO_URL", format!("https://{address}"))
                .env("DEMO_LISTEN", address.to_string())
                .env("DEMO_KEY_FILE", dir.path().join("demo.key"))
                .env("DEMO_VISITORS", visitors.to_string())
                // Visitors' directories go in here, so the test can look for them...
                .env("TMPDIR", dir.path());
            command
        };
        let printed = command().arg("code").output().unwrap();
        let printed = String::from_utf8(printed.stdout).unwrap();
        let key = printed.lines().find_map(|line| line.strip_prefix("DEMO_KEY=")).unwrap().to_owned();
        assert!(printed.contains(&format!("DEMO_URL=https://{address}")));

        let mut process = command().stderr(Stdio::piped()).spawn().unwrap();
        let mut said = BufReader::new(process.stderr.take().unwrap());
        said.read_line(&mut String::new()).unwrap();
        std::thread::spawn(move || std::io::copy(&mut said, &mut std::io::sink()));
        Self { process, address, key, dir }
    }

    fn phone(&self, token: &str) -> Phone {
        let link =
            format!("https://laranative.com/connect#url=https://{}&token={token}&key={}", self.address, self.key);
        Phone { link: ConnectLink::parse(&link).unwrap(), token: token.to_owned(), address: self.address }
    }

    /// How many visitors have a directory.
    fn directories(&self) -> usize {
        subdirectories(&self.dir.path().join("laranative-demo/visitors")).len()
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn subdirectories(dir: &std::path::Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(|path| path.is_dir()).collect()
}

struct Phone {
    link: ConnectLink,
    token: String,
    address: SocketAddr,
}

impl Phone {
    async fn connect(&self) -> std::io::Result<Tls> {
        let tcp = tokio::net::TcpStream::connect(self.address).await?;
        self.link.tls_connector().unwrap().connect(ServerName::from(self.address.ip()), tcp).await
    }

    async fn send(&self, request: Request<Full<Bytes>>) -> (StatusCode, HeaderMap, String) {
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(TokioIo::new(self.connect().await.unwrap())).await.unwrap();
        tokio::spawn(connection);
        let (parts, body) = sender.send_request(request).await.unwrap().into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        (parts.status, parts.headers, String::from_utf8_lossy(&body).into_owned())
    }

    /// A request as the phone's webview makes it, once it has its session.
    async fn ask(&self, method: Method, path: &str) -> (StatusCode, HeaderMap, String) {
        let session = format!("{SESSION_COOKIE}={}", laranative_dev_protocol::session(&self.token));
        self.send(request(method, path).header(header::COOKIE, session).body(Full::default()).unwrap()).await
    }

    /// The status of a request whose first line is `line`, which may not be one a client would send.
    async fn raw(&self, line: &str) -> (u16, String) {
        let session = laranative_dev_protocol::session(&self.token);
        let request =
            format!("{line}\r\nHost: localhost\r\nCookie: {SESSION_COOKIE}={session}\r\nConnection: close\r\n\r\n");
        let mut stream = self.connect().await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer).await;
        let answer = String::from_utf8_lossy(&answer).into_owned();
        (answer.split(' ').nth(1).unwrap_or_default().parse().unwrap(), answer)
    }

    async fn status(&self) -> Value {
        let request = request(Method::GET, "/_laranative/status")
            .header("x-laranative-dev-token", &self.token)
            .body(Full::default())
            .unwrap();
        serde_json::from_str(&self.send(request).await.2).unwrap()
    }

    /// Open the app, as scanning the code does.
    async fn open(&self) -> Result<WebSocketStream<Tls>, StatusCode> {
        let url = format!("ws://{}/_native/dev?token={}", self.address, self.token);
        match tokio_tungstenite::client_async(url, self.connect().await.unwrap()).await {
            Ok((socket, _)) => Ok(socket),
            Err(SocketError::Http(response)) => Err(response.status()),
            Err(error) => panic!("{error}"),
        }
    }

    async fn sees(&self) -> String {
        let (status, _, body) = self.ask(Method::GET, "/").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
}

fn request(method: Method, path: &str) -> hyper::http::request::Builder {
    Request::builder().method(method).uri(path).header(header::HOST, "127.0.0.1").header("accept", "text/html")
}

/// A code's token, as the website makes them.
fn code(name: &str) -> String {
    format!("{name:-<32}")
}

#[tokio::test]
async fn a_phone_that_scans_a_code_gets_the_app() {
    let demo = Demo::start(5);
    let phone = demo.phone(&code("a"));
    assert_eq!(phone.status().await["state"], "running");

    // The phone says hello, and the app hears it, without the name its owner gave it...
    let mut socket = phone.open().await.unwrap();
    socket.send(Message::text(json!({
        "type": "hello", "platform": "android", "device": "Sam's phone", "protocol": laranative_dev_protocol::VERSION
    }).to_string())).await.unwrap();
    let heard = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let Some(Ok(message)) = socket.next().await else { panic!("the app let the phone go") };
            let Message::Text(text) = message else { continue };
            assert!(!text.contains("Sam"), "{text}");
            if text.contains("A phone") {
                break;
            }
        }
    });
    heard.await.unwrap();

    // The webview's session, then its first page...
    let first = request(Method::GET, &format!("/_laranative/session?token={}&to=/", phone.token));
    let (status, headers, _) = phone.send(first.body(Full::default()).unwrap()).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(headers[header::SET_COOKIE].to_str().unwrap().contains(SESSION_COOKIE));
    assert!(phone.sees().await.contains("Reading list"));
    socket.close(None).await.unwrap();
}

#[tokio::test]
async fn each_code_is_an_app_of_its_own() {
    let demo = Demo::start(5);
    let (one, other) = (demo.phone(&code("one")), demo.phone(&code("other")));
    let _open = (one.open().await.unwrap(), other.open().await.unwrap());
    assert_eq!(demo.directories(), 2);

    // The Hobbit's the fourth, and not read yet. Only one of them reads it...
    let unread = |body: String| body.matches("Mark read").count();
    let before = unread(one.sees().await);
    assert_eq!(before, unread(other.sees().await));
    let read = json!({}).to_string();
    let session = format!("{SESSION_COOKIE}={}", laranative_dev_protocol::session(&one.token));
    let page = one.ask(Method::GET, "/").await;
    let cookies: Vec<String> = page
        .1
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|cookie| cookie.to_str().unwrap().split(';').next().unwrap().to_owned())
        .chain([session])
        .collect();
    let post = request(Method::POST, "/books/4/read")
        .header(header::COOKIE, cookies.join("; "))
        .header(header::CONTENT_TYPE, "application/json")
        .header("sec-fetch-site", "same-origin")
        .body(Full::from(read))
        .unwrap();
    let (status, headers, body) = one.send(post).await;
    assert!(status.is_redirection(), "{status} {body}");
    // ...back to a page of its own, wherever the phone reaches it.
    let relay = one.link.preview_url();
    assert!(headers[header::LOCATION].to_str().unwrap().starts_with(relay.as_str().trim_end_matches('/')));

    assert!(unread(one.sees().await) < before);
    assert_eq!(unread(other.sees().await), before);
}

#[tokio::test]
async fn only_a_phone_with_a_code_gets_in() {
    let demo = Demo::start(5);

    // A token the website didn't make...
    for token in ["short", "it has spaces and is long enough", "../../../../../../../../etc/passwd"] {
        let path = format!("/_native/dev?token={}", token.replace(' ', "%20"));
        let (status, ..) =
            demo.phone(&code("a")).send(request(Method::GET, &path).body(Full::default()).unwrap()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{token}");
    }
    // One that's never connected starts nothing, whatever it asks for...
    let (status, _, body) = demo.phone(&code("a")).ask(Method::GET, "/").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body.contains("laranative.com"));
    assert_eq!(demo.directories(), 0);

    // Another server's key...
    let other = Demo::start(5);
    let mut phone = demo.phone(&code("a"));
    phone.address = other.address;
    assert!(phone.connect().await.is_err());
}

#[tokio::test]
async fn a_phone_gets_the_app_and_nothing_for_developers() {
    let demo = Demo::start(5);
    let phone = demo.phone(&code("a"));
    let _open = phone.open().await.unwrap();

    let files = format!("/_native/dev/files?token={}&name=photo.jpg", phone.token);
    for (method, path) in [
        (Method::POST, files.as_str()),
        (Method::GET, "/_native/dev/files/1/photo.jpg"),
        (Method::GET, "/_laranative"),
        (Method::GET, "/_laranative/events"),
        (Method::GET, "/_laranative/anything"),
    ] {
        assert_eq!(phone.ask(method, path).await.0, StatusCode::NOT_FOUND, "{path}");
    }
    // What its page prints goes nowhere...
    assert_eq!(phone.ask(Method::POST, "/_laranative/console").await.0, StatusCode::NO_CONTENT);

    // Anything that isn't a path stays here: it could be read as part of the app's address...
    for path in ["*", "demo:80"] {
        let (status, ..) = phone.raw(&format!("{} {path} HTTP/1.1", if path == "*" { "GET" } else { "CONNECT" })).await;
        assert_eq!(status, 400, "{path}");
    }

    // More than the app ever needs sending...
    let session = format!("{SESSION_COOKIE}={}", laranative_dev_protocol::session(&phone.token));
    let large = request(Method::POST, "/books").header(header::COOKIE, session);
    let (status, ..) = phone.send(large.body(Full::from(vec![b'a'; 17 * 1024])).unwrap()).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn a_phone_waits_while_the_demo_is_full() {
    let demo = Demo::start(1);
    let (first, second) = (demo.phone(&code("first")), demo.phone(&code("second")));
    let _open = first.open().await.unwrap();

    // LaraNative Dev tries again after this, saying why...
    assert_eq!(second.open().await.unwrap_err(), StatusCode::SERVICE_UNAVAILABLE);
    let status = second.status().await;
    assert_eq!(status["state"], "building");
    assert!(status["message"].as_str().unwrap().contains("full"));
}

#[tokio::test]
async fn a_classroom_scans_at_once() {
    let demo = Demo::start(50);
    let phones: Vec<Phone> = (0..20).map(|n| demo.phone(&code(&n.to_string()))).collect();
    let open = futures_util::future::join_all(phones.iter().map(Phone::open)).await;
    assert!(open.iter().all(Result::is_ok));
    assert_eq!(demo.directories(), 20);
    let screens = futures_util::future::join_all(phones.iter().map(Phone::sees)).await;
    assert!(screens.iter().all(|screen| screen.contains("Reading list")));

    // One network leaves room for others...
    assert_eq!(demo.phone(&code("late")).open().await.unwrap_err(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn an_app_has_one_phone() {
    let demo = Demo::start(5);
    let phone = demo.phone(&code("a"));
    let mut socket = phone.open().await.unwrap();

    // Someone else scans the same screen while the first is there, answering...
    let (answering, stop) = tokio::sync::oneshot::channel::<()>();
    let first = tokio::spawn(async move {
        tokio::select! {
            () = async { while socket.next().await.is_some() {} } => panic!("the first phone was let go"),
            _ = stop => socket,
        }
    });
    assert_eq!(phone.open().await.unwrap_err(), StatusCode::FORBIDDEN);

    // It lost its signal, and comes back to the same app...
    answering.send(()).unwrap();
    let _lost = first.await.unwrap();
    assert!(phone.open().await.is_ok());
    assert_eq!(demo.directories(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn nothing_is_left_when_it_stops() {
    let mut demo = Demo::start(5);
    let phone = demo.phone(&code("a"));
    let _open = phone.open().await.unwrap();
    assert_eq!(demo.directories(), 1);

    let pid = demo.process.id().to_string();
    assert!(Command::new("kill").args(["-TERM", &pid]).status().unwrap().success());
    assert!(demo.process.wait().unwrap().success());
    assert_eq!(demo.directories(), 0);
}

#[tokio::test]
async fn a_phone_that_asks_for_too_much_is_let_go() {
    let demo = Demo::start(5);
    let phone = demo.phone(&code("a"));
    let session = format!("{SESSION_COOKIE}={}", laranative_dev_protocol::session(&phone.token));

    // Headers no browser sends...
    let _open = phone.open().await.unwrap();
    let large = request(Method::GET, "/").header(header::COOKIE, &session).header("x-large", "a".repeat(20 * 1024));
    let (status, ..) = phone.send(large.body(Full::default()).unwrap()).await;
    assert_eq!(status, StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE);
    drop(_open);

    // More messages than anyone taps out in half an hour, as large as they can be. Its app keeps
    // some of them...
    let mut socket = phone.open().await.unwrap();
    let event = json!({ "type": "event", "event": "a", "payload": "a".repeat(4000) }).to_string();
    let mut sent = 0;
    while socket.feed(Message::text(event.clone())).await.is_ok() {
        sent += 1;
        assert!(sent < 10_000, "it was never let go");
    }
    // ...and then there's no more of it for this code.
    assert_eq!(phone.open().await.unwrap_err(), StatusCode::FORBIDDEN);
    // Nobody else notices.
    let other = demo.phone(&code("b"));
    let _open = other.open().await.unwrap();
    assert!(other.sees().await.contains("Reading list"));
}

/// What the server counts on when an app's port was another visitor's a moment ago: asked for by the
/// name the server uses, an app lets in its own visitor only.
#[tokio::test]
async fn an_app_checks_whose_session_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let address = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|free| free.local_addr()).unwrap();
    let mut app = Command::new(env!("CARGO_BIN_EXE_laranative-demo-server"))
        .arg("app")
        .current_dir(dir.path())
        .env("APP_KEY", "base64:2fl+Ktvkfl+Fuz4Qp/A75G2RTiWVA/ZoKZvp6fiiM10=")
        .env("DB_CONNECTION", "sqlite")
        .env("DATABASE_URL", format!("sqlite://{}?mode=rwc", dir.path().join("app.sqlite").display()))
        .env("LARANATIVE_DEV_LISTEN", address.to_string())
        .env("LARANATIVE_DEV_URL", format!("http://{address}"))
        .env("LARANATIVE_DEV_TOKEN", code("theirs"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let asked_by = async |who: &str| {
        let session = laranative_dev_protocol::session(&code(who));
        let request =
            format!("GET / HTTP/1.1\r\nHost: demo\r\nCookie: {SESSION_COOKIE}={session}\r\nConnection: close\r\n\r\n");
        let mut stream = tokio::net::TcpStream::connect(address).await.ok()?;
        stream.write_all(request.as_bytes()).await.ok()?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.ok()?;
        answer.split(' ').nth(1)?.parse::<u16>().ok()
    };
    for _ in 0..500 {
        if asked_by("theirs").await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let answers = (asked_by("theirs").await, asked_by("another").await);
    let _ = app.kill();
    let _ = app.wait();
    assert_eq!(answers, (Some(200), Some(403)));
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn an_app_can_only_take_so_much_of_the_computer() {
    use std::os::unix::fs::MetadataExt as _;

    let demo = Demo::start(5);
    let _open = demo.phone(&code("a")).open().await.unwrap();

    let server = demo.process.id();
    let children = |task: std::io::Result<std::fs::DirEntry>| {
        std::fs::read_to_string(task.unwrap().path().join("children")).unwrap()
    };
    let children: String = std::fs::read_dir(format!("/proc/{server}/task")).unwrap().map(children).collect();
    let app = children.trim();
    let limits = std::fs::read_to_string(format!("/proc/{app}/limits")).unwrap();
    let limit = |name: &str| -> u64 {
        let line = limits.lines().find_map(|line| line.strip_prefix(name)).unwrap();
        // The second is the most it could raise it to...
        let [soft, hard] = [0, 1].map(|n| line.split_whitespace().nth(n).unwrap());
        assert_eq!(soft, hard, "{name}");
        soft.parse().unwrap()
    };
    assert!(limit("Max data size") < 100 * 1024 * 1024);
    assert_eq!(limit("Max core file size"), 0);
    assert_eq!(limit("Max file size"), 16 * 1024 * 1024);
    assert_eq!(limit("Max open files"), 512);
    assert_eq!(std::fs::read_to_string(format!("/proc/{app}/oom_score_adj")).unwrap().trim(), "1000");
    // The system keeps a process whose crashes aren't reported to itself...
    for process in [app, &server.to_string()] {
        assert_eq!(std::fs::metadata(format!("/proc/{process}/limits")).unwrap().uid(), 0);
    }
}
