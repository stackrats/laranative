//! The phone's settings for the app, where the owner allows what it once refused; and the screen:
//! kept awake, and held upright or sideways.

use serde_json::json;

use crate::{Error, call};

/// Open the app's page in the phone's settings.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn open_app_settings() -> Result<(), Error> {
    call("System.OpenAppSettings", json!({})).await.map(|_| ())
}

/// Keep the screen on while the app's open, as a map or a timer would, or (`false`) let it sleep as
/// it does by itself again.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn keep_awake(on: bool) -> Result<(), Error> {
    call("System.KeepAwake", json!({ "on": on })).await.map(|_| ())
}

/// Which way the app's screens are held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Orientation {
    /// Upright, whichever way the phone turns.
    Portrait,
    /// Sideways, as a video or a game is.
    Landscape,
    /// As the phone turns: as the app is by itself.
    Any,
}

/// Hold the app's screens `orientation`, or let them turn again with [`Orientation::Any`].
///
/// # Errors
///
/// Fails outside a native app.
pub async fn lock_orientation(orientation: Orientation) -> Result<(), Error> {
    let name = match orientation {
        Orientation::Portrait => "portrait",
        Orientation::Landscape => "landscape",
        Orientation::Any => "any",
    };
    call("System.Orientation", json!({ "orientation": name })).await.map(|_| ())
}
