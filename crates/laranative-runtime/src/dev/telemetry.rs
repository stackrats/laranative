//! What the app is doing, kept for the dev console and LaraNative Dev's inspector: requests,
//! native calls and events, logs, and phones coming and going.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use laranative_dev_protocol::{Entry, EntryKind, PATH};
use tokio::sync::broadcast;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// How many entries a newly opened console or inspector gets to start with.
const KEEP: usize = 500;

/// The app's recent entries, and a feed of new ones.
pub(crate) struct Telemetry {
    ids: AtomicU64,
    recent: Mutex<VecDeque<Entry>>,
    feed: broadcast::Sender<Entry>,
}

impl Default for Telemetry {
    fn default() -> Self {
        // Ids start from the server's start time, so a console that reconnects after a restart
        // can't mistake new entries for ones it already has...
        Self {
            ids: AtomicU64::new(now() * 1000),
            recent: Mutex::new(VecDeque::with_capacity(KEEP)),
            feed: broadcast::channel(KEEP).0,
        }
    }
}

impl Telemetry {
    pub(crate) fn record(&self, kind: EntryKind) {
        let entry = Entry { id: self.ids.fetch_add(1, Ordering::Relaxed), at: now(), kind };

        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        if recent.len() == KEEP {
            recent.pop_front();
        }
        recent.push_back(entry.clone());
        drop(recent);

        let _ = self.feed.send(entry);
    }

    /// The last `limit` entries, oldest first.
    pub(crate) fn recent(&self, limit: usize) -> Vec<Entry> {
        let recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.iter().skip(recent.len().saturating_sub(limit)).cloned().collect()
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Entry> {
        self.feed.subscribe()
    }
}

pub(crate) fn micros(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// Middleware that records each request the app handles, but not the dev server's own.
pub(crate) async fn record_requests(State(telemetry): State<Arc<Telemetry>>, request: Request, next: Next) -> Response {
    let path =
        request.uri().path_and_query().map_or_else(|| request.uri().path().to_owned(), |path| path.as_str().to_owned());
    if path.starts_with(PATH) || path.starts_with(super::console::PATH) {
        return next.run(request).await;
    }

    let method = request.method().to_string();
    let inertia = request.headers().contains_key("x-inertia");
    let started = Instant::now();

    let response = next.run(request).await;

    let location =
        response.headers().get(http::header::LOCATION).and_then(|location| location.to_str().ok()).map(str::to_owned);
    telemetry.record(EntryKind::Request {
        asset: is_asset(&path),
        method,
        path,
        status: response.status().as_u16(),
        duration_us: micros(started),
        inertia,
        location,
        csrf: crate::screens::is_token_mismatch(response.headers()),
    });

    response
}

fn is_asset(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path);
    path.starts_with("/build/")
        || path.rsplit('/').next().and_then(|name| name.rsplit_once('.')).is_some_and(|(_, extension)| {
            matches!(
                extension,
                "js" | "css" | "map" | "png" | "jpg" | "jpeg" | "webp" | "svg" | "ico" | "woff" | "woff2" | "ttf"
            )
        })
}

/// Records the app's log: its information, warnings and errors. Laravel already logs each
/// request, which the console shows as requests, and some libraries are too chatty to help.
pub struct LogLayer(pub(crate) Arc<Telemetry>);

const QUIET_TARGETS: &[&str] =
    &["laravel::request", "sqlx", "hyper", "h2", "tungstenite", "tokio_tungstenite", "rustls", "reqwest", "tower"];

impl<S: Subscriber> Layer<S> for LogLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        let level = *metadata.level();
        let target = metadata.target();
        if level > Level::INFO
            || QUIET_TARGETS.iter().any(|quiet| target == *quiet || target.starts_with(&format!("{quiet}::")))
        {
            return;
        }

        let mut message = Message::default();
        event.record(&mut message);
        self.0.record(EntryKind::Log { level: level.to_string(), target: target.to_owned(), message: message.text() });
    }
}

/// An event's message, then its other fields as `name=value`.
#[derive(Default)]
struct Message {
    message: String,
    fields: String,
}

impl Message {
    fn text(self) -> String {
        match (self.message.is_empty(), self.fields.is_empty()) {
            (_, true) => self.message,
            (true, false) => self.fields,
            (false, false) => format!("{} {}", self.message, self.fields),
        }
    }
}

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            if !self.fields.is_empty() {
                self.fields.push(' ');
            }
            let _ = write!(self.fields, "{}={value:?}", field.name());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            if !self.fields.is_empty() {
                self.fields.push(' ');
            }
            let _ = write!(self.fields, "{}={value}", field.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_entries_and_feeds_new_ones() {
        let telemetry = Telemetry::default();
        let mut feed = telemetry.subscribe();
        for device in ["a", "b", "c"] {
            telemetry.record(EntryKind::Phone { connected: true, device: device.to_owned(), ready: false });
        }

        let recent = telemetry.recent(2);
        assert_eq!(recent.len(), 2);
        assert!(recent[0].id < recent[1].id);
        assert!(matches!(&recent[1].kind, EntryKind::Phone { device, .. } if device == "c"));
        assert!(matches!(feed.try_recv().unwrap().kind, EntryKind::Phone { device, .. } if device == "a"));
    }

    #[test]
    fn assets_are_told_apart_from_pages() {
        assert!(is_asset("/build/assets/app-7BlbVRJ7.js"));
        assert!(is_asset("/favicon.ico"));
        assert!(!is_asset("/notes"));
        assert!(!is_asset("/notes/1?tab=details"));
    }
}
