//! What the app is doing, for `laranative dev`: it reads these from this computer and shows them
//! in the dev console, which outlives the app's restarts.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, State};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Json, Response};
use futures_util::{Stream, StreamExt};
use http::HeaderMap;
use tokio::sync::broadcast::error::RecvError;

use super::Phone;
use super::telemetry::Telemetry;

pub(crate) const PATH: &str = "/_laranative";

#[derive(Clone)]
pub(crate) struct Console {
    pub(crate) telemetry: Arc<Telemetry>,
    pub(crate) phone: Arc<Phone>,
}

pub(crate) fn router(console: Console) -> axum::Router {
    axum::Router::new()
        .route(&format!("{PATH}/state"), axum::routing::get(state))
        .route(&format!("{PATH}/stream"), axum::routing::get(stream))
        .with_state(console)
}

/// What the app does answers this computer only, and only by its local name, so a web page can't
/// read it through a DNS name it controls that points here.
fn only_this_computer(address: SocketAddr, headers: &HeaderMap) -> Result<(), Response> {
    let host = headers.get(http::header::HOST).and_then(|host| host.to_str().ok());
    if address.ip().is_loopback() && host.is_some_and(laranative_dev_protocol::is_local_host) {
        Ok(())
    } else {
        Err((http::StatusCode::FORBIDDEN, "This only answers this computer, at http://localhost.").into_response())
    }
}

async fn state(
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    State(console): State<Console>,
) -> Response {
    if let Err(response) = only_this_computer(address, &headers) {
        return response;
    }

    Json(serde_json::json!({ "phone": console.phone.device() })).into_response()
}

/// The recent entries, then each new one as it happens, as server-sent events.
async fn stream(
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    State(console): State<Console>,
) -> Response {
    if let Err(response) = only_this_computer(address, &headers) {
        return response;
    }

    let backlog = futures_util::stream::iter(console.telemetry.recent(500));
    let live = futures_util::stream::unfold(console.telemetry.subscribe(), |mut feed| async move {
        loop {
            match feed.recv().await {
                Ok(entry) => return Some((entry, feed)),
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return None,
            }
        }
    });

    let events: std::pin::Pin<Box<dyn Stream<Item = Result<SseEvent, Infallible>> + Send>> = Box::pin(
        backlog
            .chain(live)
            .map(|entry| Ok(SseEvent::default().data(serde_json::to_string(&entry).unwrap_or_default()))),
    );
    Sse::new(events).keep_alive(KeepAlive::default()).into_response()
}
