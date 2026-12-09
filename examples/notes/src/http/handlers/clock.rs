//! The time where Laravel runs, streamed as it ticks: server-sent events, which the notes page
//! reads with `EventSource`, from the app inside the phone as from a server.

use std::time::Duration;

use laravel::http::Json;
use laravel::http::sse::EventStream;
use laravel::stream::{self, StreamExt};

/// `{"time": "14:03:27 UTC"}`, in the app's timezone, now and then every second, until the page
/// stops listening.
pub async fn stream() -> EventStream {
    let ticks = stream::iter(0..).then(|tick| async move {
        if tick > 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        Json(serde_json::json!({ "time": laravel::now().strftime("%H:%M:%S %Z").to_string() }))
    });
    EventStream::new(ticks)
}
