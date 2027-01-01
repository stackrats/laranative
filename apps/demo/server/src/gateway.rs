//! What phones reach: TLS with the server's own key, then each request to its visitor's app.
//!
//! A phone gets the parts of a dev server that showing an app needs. The rest (its files, the dev
//! console's feed) isn't here. Everything a phone can make this keep is limited: its connections,
//! what it sends, and how long it may take to send or read it.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::pin::pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::ws::{Message as AxumMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, FromRequestParts as _, Request, State};
use axum::http::uri::PathAndQuery;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse as _, Response};
use futures_util::{SinkExt as _, StreamExt as _};
use hyper_util::client::legacy::{Client, connect::HttpConnector};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use laranative_dev_protocol::{CONSOLE_PATH, FILES_PATH, PATH, SESSION_PATH, STATUS_PATH, TOKEN_HEADER};
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message as WireMessage;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::visitors::{Connected, Limits, Refusal, Visitor, Visitors, network};

const HANDSHAKE_WITHIN: Duration = Duration::from_secs(8);
/// How long a connection may wait for its next request, and how long it can be used for. Phones
/// open another without anyone noticing.
const IDLE: Duration = Duration::from_secs(60);
const USED_FOR: Duration = Duration::from_secs(10 * 60);
/// A little longer than the app gives its slowest routes, which wait for whoever holds the phone.
const ANSWER_WITHIN: Duration = Duration::from_secs(150);
/// How often to ask a phone whether it's still there, and how long to go without hearing from it.
const PING_EVERY: Duration = Duration::from_secs(20);
const SILENT_FOR: Duration = Duration::from_secs(50);
/// How long either end of a WebSocket may take to read a message.
const READ_WITHIN: Duration = Duration::from_secs(10);
/// How long to keep a connection to an app for its next request.
const KEEP_FOR: Duration = Duration::from_secs(5);
/// The demo sends a choice at most.
const MAX_BODY: usize = 16 * 1024;
const MAX_HEADERS: usize = 16 * 1024;
const MAX_MESSAGE: usize = 4 * 1024;
/// The app's own messages: what's on the screen.
const MAX_MESSAGE_FROM_APP: usize = 1024 * 1024;
const MAX_CONNECTIONS: usize = 2000;
const MAX_CONNECTIONS_FROM_ONE_NETWORK: usize = 200;

#[derive(Clone)]
struct Gateway {
    visitors: Arc<Visitors>,
    client: Client<HttpConnector, Body>,
}

/// Serve phones until `stopped`, and then let all of them go.
pub(crate) async fn serve(
    listener: TcpListener,
    tls: TlsAcceptor,
    visitors: Arc<Visitors>,
    stopped: impl Future<Output = ()>,
) {
    let client = Client::builder(TokioExecutor::new())
        .pool_timer(TokioTimer::new())
        .pool_idle_timeout(KEEP_FOR)
        .pool_max_idle_per_host(2)
        .build_http();
    let router = axum::Router::new().fallback(answer).with_state(Gateway { visitors, client });
    let open = Arc::new(Open::default());
    let mut connections = tokio::task::JoinSet::new();
    let mut stopped = pin!(stopped);
    loop {
        tokio::select! {
            () = &mut stopped => break,
            Some(_) = connections.join_next() => {}
            incoming = listener.accept() => {
                // Such as a connection that closed before it was accepted, or no file handles left...
                let Ok((stream, peer)) = incoming else {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                let Some(counted) = Counted::new(&open, network(peer.ip())) else { continue };
                connections.spawn(connection(stream, peer, tls.clone(), router.clone(), Arc::new(counted)));
            }
        }
    }
    connections.shutdown().await;
}

async fn connection(
    stream: TcpStream,
    peer: SocketAddr,
    tls: TlsAcceptor,
    router: axum::Router,
    counted: Arc<Counted>,
) {
    let _ = stream.set_nodelay(true);
    let Ok(Ok(stream)) = tokio::time::timeout(HANDSHAKE_WITHIN, tls.accept(stream)).await else { return };
    // A WebSocket outlives this function, so it takes `counted` with it...
    let service = router.layer(axum::Extension(ConnectInfo(peer))).layer(axum::Extension(counted));
    let mut served = pin!(
        hyper::server::conn::http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(IDLE)
            .max_buf_size(MAX_HEADERS)
            .serve_connection(TokioIo::new(stream), TowerToHyperService::new(service))
            .with_upgrades()
    );
    if tokio::time::timeout(USED_FOR, served.as_mut()).await.is_err() {
        // After the answer it's in the middle of...
        served.as_mut().graceful_shutdown();
        let _ = tokio::time::timeout(ANSWER_WITHIN, served).await;
    }
}

/// How many connections are open, WebSockets among them.
#[derive(Default)]
struct Open(Mutex<HashMap<IpAddr, usize>>);

/// One of a network's open connections.
struct Counted {
    open: Arc<Open>,
    network: IpAddr,
}

impl Counted {
    /// `None` when `network` has as many as it may, or the server has.
    fn new(open: &Arc<Open>, network: IpAddr) -> Option<Self> {
        let mut counts = open.0.lock().unwrap_or_else(PoisonError::into_inner);
        let all: usize = counts.values().sum();
        let from_network = counts.get(&network).copied().unwrap_or_default();
        if all >= MAX_CONNECTIONS || from_network >= MAX_CONNECTIONS_FROM_ONE_NETWORK {
            return None;
        }
        counts.insert(network, from_network + 1);
        drop(counts);
        Some(Self { open: Arc::clone(open), network })
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let mut counts = self.open.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = counts.get_mut(&self.network) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.network);
            }
        }
    }
}

async fn answer(
    State(gateway): State<Gateway>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let headers = request.headers();
    match request.uri().path() {
        // Such as `*`, which would end up as part of the app's address...
        path if !path.starts_with('/') => StatusCode::BAD_REQUEST.into_response(),
        // The phone's connection, and its webview's first page: these come with the code's token...
        PATH | SESSION_PATH => {
            let token = token(&request).unwrap_or_default();
            match gateway.visitors.enter(&token, peer.ip()).await {
                Ok(visitor) if request.uri().path() == PATH => gateway.socket(visitor, request).await,
                Ok(visitor) => gateway.forward(&visitor, request).await,
                Err(refusal) => refuse(refusal),
            }
        }
        STATUS_PATH => {
            let token = headers.get(TOKEN_HEADER).and_then(|token| token.to_str().ok()).unwrap_or_default();
            let (state, message) = gateway.visitors.status(token, peer.ip());
            axum::Json(serde_json::json!({ "state": state, "message": message })).into_response()
        }
        // What the page printed, which is for a developer to read...
        CONSOLE_PATH => StatusCode::NO_CONTENT.into_response(),
        path if path.starts_with("/_laranative") || path.starts_with(FILES_PATH) => {
            StatusCode::NOT_FOUND.into_response()
        }
        _ => {
            let cookies: Vec<&str> =
                headers.get_all(header::COOKIE).iter().filter_map(|value| value.to_str().ok()).collect();
            let token = headers.get(TOKEN_HEADER).and_then(|token| token.to_str().ok());
            match gateway.visitors.find(token, &cookies) {
                Some(visitor) => gateway.forward(&visitor, request).await,
                None => refuse(Refusal::Over),
            }
        }
    }
}

fn token(request: &Request) -> Option<String> {
    let query = request.uri().query()?;
    url::form_urlencoded::parse(query.as_bytes()).find(|(name, _)| name == "token").map(|(_, token)| token.into_owned())
}

fn refuse(refusal: Refusal) -> Response {
    let (status, message) = match refusal {
        // LaraNative Dev tries again after a 503, and stops at a 403...
        Refusal::Full | Refusal::Broken => (StatusCode::SERVICE_UNAVAILABLE, "The demo is full just now."),
        Refusal::Taken => {
            (StatusCode::FORBIDDEN, "Another phone is using this code. Reload laranative.com for one of your own.")
        }
        Refusal::NotACode | Refusal::Over => {
            (StatusCode::FORBIDDEN, "This is LaraNative's demo. Scan the code at laranative.com to see it.")
        }
    };
    (status, [(header::CACHE_CONTROL, "no-store")], message).into_response()
}

impl Gateway {
    async fn forward(&self, visitor: &Visitor, request: Request) -> Response {
        if !visitor.asks(self.visitors.limits()) {
            return refuse(Refusal::Over);
        }
        let Ok(Ok(_turn)) = tokio::time::timeout(ANSWER_WITHIN, visitor.requests.acquire()).await else {
            return StatusCode::GATEWAY_TIMEOUT.into_response();
        };
        let Some(app) = visitor.app() else { return refuse(Refusal::Over) };
        let (mut parts, body) = request.into_parts();
        // The address is the app's own, whatever the phone sent...
        let path = parts.uri.path_and_query().cloned().unwrap_or_else(|| PathAndQuery::from_static("/"));
        let uri = Uri::builder().scheme("http").authority(app.to_string()).path_and_query(path).build();
        let Ok(uri) = uri else { return StatusCode::BAD_REQUEST.into_response() };
        parts.uri = uri;
        remove_hop_by_hop(&mut parts.headers);
        // An app lets in whoever asks for it by a local name, as LaraNative Dev does. By this one
        // it checks whose session it is, in case its port was another visitor's a moment ago...
        parts.headers.insert(header::HOST, HeaderValue::from_static("demo"));
        let body = match tokio::time::timeout(HANDSHAKE_WITHIN, axum::body::to_bytes(body, MAX_BODY)).await {
            Ok(Ok(body)) => body,
            Ok(Err(_)) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
            Err(_) => return StatusCode::REQUEST_TIMEOUT.into_response(),
        };
        parts.headers.remove(header::CONTENT_LENGTH);

        let answered = self.client.request(Request::from_parts(parts, Body::from(body)));
        match tokio::time::timeout(ANSWER_WITHIN, answered).await {
            Ok(Ok(response)) => {
                let mut response = response.map(Body::new);
                remove_hop_by_hop(response.headers_mut());
                response
            }
            Ok(Err(_)) => StatusCode::BAD_GATEWAY.into_response(),
            Err(_) => StatusCode::GATEWAY_TIMEOUT.into_response(),
        }
    }

    /// The phone's WebSocket, to its visitor's app.
    async fn socket(&self, visitor: Arc<Visitor>, request: Request) -> Response {
        let (mut parts, _) = request.into_parts();
        let path = parts.uri.path_and_query().map_or("/", |path| path.as_str()).to_owned();
        let counted = parts.extensions.get::<Arc<Counted>>().cloned();
        let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
            Ok(upgrade) => upgrade
                .max_message_size(MAX_MESSAGE)
                .max_frame_size(MAX_MESSAGE)
                .read_buffer_size(MAX_MESSAGE)
                .max_write_buffer_size(2 * MAX_MESSAGE_FROM_APP),
            Err(rejection) => return rejection.into_response(),
        };
        let connected = match visitor.connect().await {
            Ok(connected) => connected,
            Err(refusal) => return refuse(refusal),
        };
        let Some(app) = visitor.app() else { return refuse(Refusal::Over) };
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE_FROM_APP))
            .max_frame_size(Some(MAX_MESSAGE_FROM_APP))
            .read_buffer_size(MAX_MESSAGE);
        let connecting = tokio_tungstenite::connect_async_with_config(format!("ws://{app}{path}"), Some(config), true);
        match tokio::time::timeout(HANDSHAKE_WITHIN, connecting).await {
            Ok(Ok((app, _))) => {
                let limits = *self.visitors.limits();
                upgrade.on_upgrade(async move |phone| {
                    let _counted = counted;
                    pump(phone, app, &connected, &limits).await;
                })
            }
            _ => refuse(Refusal::Broken),
        }
    }
}

/// Pass messages both ways, which are only ever text, until either side closes or stops reading,
/// the phone goes quiet, or the visit is over.
async fn pump<S>(phone: WebSocket, app: tokio_tungstenite::WebSocketStream<S>, connected: &Connected, limits: &Limits)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let visitor = connected.visitor();
    let (mut to_phone, mut from_phone) = phone.split();
    let (mut to_app, mut from_app) = app.split();

    let up = async {
        // A phone that's lost its signal closes nothing, but doesn't answer pings either...
        while let Ok(Some(Ok(message))) = tokio::time::timeout(SILENT_FOR, from_phone.next()).await {
            if !visitor.asks(limits) {
                break;
            }
            match message {
                AxumMessage::Text(text) => {
                    let Some(message) = without_name(&text) else { continue };
                    if !is_read(to_app.send(WireMessage::text(message))).await {
                        break;
                    }
                }
                AxumMessage::Pong(answer) => {
                    if let Ok(answer) = answer.as_ref().try_into().map(u64::from_be_bytes) {
                        // It can't have answered what it wasn't asked...
                        let asked = *visitor.asked.borrow();
                        visitor.answered.send_modify(|answered| *answered = answer.min(asked).max(*answered));
                    }
                }
                AxumMessage::Close(_) => break,
                _ => {}
            }
        }
        let _ = is_read(to_app.close()).await;
    };
    let down = async {
        let mut ping = tokio::time::interval(PING_EVERY);
        let mut asked = visitor.asked.subscribe();
        loop {
            let message = tokio::select! {
                message = from_app.next() => match message {
                    Some(Ok(WireMessage::Text(text))) => AxumMessage::Text(text.as_str().into()),
                    Some(Ok(WireMessage::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => continue,
                },
                _ = ping.tick() => AxumMessage::Ping(Bytes::new()),
                Ok(()) = asked.changed() => {
                    AxumMessage::Ping(Bytes::copy_from_slice(&asked.borrow_and_update().to_be_bytes()))
                }
            };
            if !is_read(to_phone.send(message)).await {
                break;
            }
        }
        let _ = is_read(to_phone.close()).await;
    };
    tokio::select! {
        () = up => {}
        () = down => {}
        () = connected.is_over() => {}
    }
}

/// Whether what's being sent was, before long. A phone could ask for things and never read them.
async fn is_read<E>(sending: impl Future<Output = Result<(), E>>) -> bool {
    matches!(tokio::time::timeout(READ_WITHIN, sending).await, Ok(Ok(())))
}

/// A phone says hello with its name, which may be its owner's: `Sam's iPhone`. The app gets none.
/// `None` for what LaraNative Dev wouldn't send.
fn without_name(message: &str) -> Option<String> {
    let Ok(Value::Object(mut message)) = serde_json::from_str(message) else { return None };
    if message.get("type").is_some_and(|kind| kind == "hello") {
        message.insert("device".to_owned(), "A phone".into());
    }
    Some(Value::Object(message).to_string())
}

fn remove_hop_by_hop(headers: &mut HeaderMap) {
    for name in [header::CONNECTION, header::TE, header::TRAILER, header::TRANSFER_ENCODING, header::UPGRADE] {
        headers.remove(name);
    }
    headers.remove("keep-alive");
    headers.remove("proxy-connection");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_network_leaves_connections_for_the_others() {
        let open = Arc::new(Open::default());
        let network = |n: u8| IpAddr::from([192, 0, 2, n]);
        let mut held: Vec<Counted> = std::iter::from_fn(|| Counted::new(&open, network(0))).collect();
        assert_eq!(held.len(), MAX_CONNECTIONS_FROM_ONE_NETWORK);
        for n in 1..=20 {
            held.extend(std::iter::from_fn(|| Counted::new(&open, network(n))));
        }
        assert_eq!(held.len(), MAX_CONNECTIONS);

        held.pop();
        assert!(Counted::new(&open, network(99)).is_some());
        held.clear();
        assert!(open.0.lock().unwrap().is_empty());
    }

    #[test]
    fn a_phones_name_stays_out_of_the_app() {
        let read = |message| without_name(message).map(|message| serde_json::from_str::<Value>(&message).unwrap());
        let hello = read(r#"{"type":"hello","platform":"ios","device":"Sam's iPhone","protocol":3}"#).unwrap();
        assert_eq!(hello["device"], "A phone");
        assert_eq!((&hello["platform"], &hello["protocol"]), (&"ios".into(), &3.into()));
        let event = read(r#"{"type":"event","event":"hello"}"#).unwrap();
        assert_eq!(event, serde_json::json!({ "type": "event", "event": "hello" }));
        for other in ["not json", r#"["hello","ios","Sam's iPhone",3]"#] {
            assert_eq!(read(other), None);
        }
    }
}
