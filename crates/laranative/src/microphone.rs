//! Recording audio, such as a voice note.
//!
//! [`start`] records until [`stop`] (or `max_seconds`), then [`RECORDED`] brings the file, which
//! [`crate::camera::media`] reads too.
//!
//! The app needs the `microphone` plugin, for its permission: `laranative plugin add microphone`.

use serde_json::{Value, json};

use crate::{Error, call};

pub use laranative_catalog::media_event::RECORDED;
pub const CANCELLED: &str = "LaraNative\\Microphone\\Cancelled";

/// Start recording, as M4A, for at most `max_seconds`.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn start(id: impl Into<String>, max_seconds: Option<u32>) -> Result<(), Error> {
    call("Microphone.Start", json!({ "id": id.into(), "event": RECORDED, "format": "m4a", "maxDuration": max_seconds }))
        .await
        .map(|_| ())
}

/// Stop recording: [`RECORDED`] follows with the file.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn stop() -> Result<(), Error> {
    call("Microphone.Stop", json!({})).await.map(|_| ())
}

/// # Errors
///
/// Fails outside a native app.
pub async fn pause() -> Result<(), Error> {
    call("Microphone.Pause", json!({})).await.map(|_| ())
}

/// # Errors
///
/// Fails outside a native app.
pub async fn resume() -> Result<(), Error> {
    call("Microphone.Resume", json!({})).await.map(|_| ())
}

/// `idle`, `recording` or `paused`.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn status() -> Result<String, Error> {
    Ok(call("Microphone.GetStatus", json!({}))
        .await?
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("idle")
        .to_owned())
}

/// How loud it is now, from 0 to 1, for a level meter.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn level() -> Result<f64, Error> {
    Ok(call("Microphone.GetLevel", json!({})).await?.get("level").and_then(Value::as_f64).unwrap_or_default())
}
