//! The phone's settings for the app, where the owner allows what it once refused; the screen:
//! kept awake, held upright or sideways, and kept private; and when the owner leaves the app and
//! comes back to it.

use std::time::Duration;

use serde_json::{Value, json};

use crate::{Error, NativeEvent, call};

/// The owner came back to the app, from another or from the home screen: [`resumed`] says how long
/// they were away. The app opening afresh isn't one.
pub const RESUMED: &str = "LaraNative\\System\\Resumed";

/// The owner left the app, for another or for the home screen, or locked the phone. The app may be
/// closed any time after, without another word: it's when to save what isn't saved. The phone
/// gives the app a few seconds for it.
pub const PAUSED: &str = "LaraNative\\System\\Paused";

/// How long the owner was away, when `event` says they came back ([`RESUMED`]): an app that keeps
/// secrets may ask who it is again, and one that shows news may fetch it.
///
/// ```ignore
/// #[listener]
/// pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
///     if laranative::system::resumed(&event).is_some_and(|away| away > Duration::from_secs(5 * 60)) {
///         vault::lock().await?;
///     }
///     Ok(())
/// }
/// ```
pub fn resumed(event: &NativeEvent) -> Option<Duration> {
    if !event.is(RESUMED) {
        return None;
    }
    let seconds = event.payload.get("seconds").and_then(Value::as_u64).unwrap_or_default();
    Some(Duration::from_secs(seconds))
}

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

/// Keep what the app shows private, or (`false`) let it be seen as other apps are, until the app
/// closes: turn it on as a private page opens, and off as it closes, or once for the whole app.
///
/// On Android, screenshots, screen recordings and the list of recent apps show nothing of it. iOS
/// lets no app stop a screenshot, so there the app is covered in the list of recent apps, and
/// whenever the owner is on their way out of it.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn privacy_screen(on: bool) -> Result<(), Error> {
    call("System.PrivacyScreen", json!({ "on": on })).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coming_back_says_how_long_the_owner_was_away() {
        let event = |name: &str, payload| NativeEvent { name: name.to_owned(), payload };
        assert_eq!(resumed(&event(RESUMED, json!({ "seconds": 90 }))), Some(Duration::from_secs(90)));
        assert_eq!(resumed(&event(RESUMED, json!({}))), Some(Duration::ZERO));
        assert_eq!(resumed(&event(PAUSED, json!({}))), None);
    }
}
