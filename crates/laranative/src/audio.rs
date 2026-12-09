//! Play audio files through the phone's audio system.

use serde_json::json;

use crate::{Error, call};

/// Start playing a local recording, stopping playback of any previous file.
///
/// # Errors
///
/// Fails outside a native app or when the recording cannot be opened.
pub async fn play(path: &str) -> Result<(), Error> {
    call("Audio.Play", json!({ "path": path })).await.map(|_| ())
}

/// Stop playback.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn stop() -> Result<(), Error> {
    call("Audio.Stop", json!({})).await.map(|_| ())
}
