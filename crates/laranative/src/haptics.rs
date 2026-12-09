//! Taps and buzzes the owner feels, to confirm an action or flag a problem.
//!
//! The app needs the `haptics` plugin: `laranative plugin add haptics`.

use serde_json::json;

use crate::{Error, call};

/// How firm an impact feels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Impact {
    Light,
    Medium,
    Heavy,
    Soft,
    Rigid,
}

/// What a notification-style buzz means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feedback {
    Success,
    Warning,
    Error,
}

/// A tap, such as when something snaps into place.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn impact(style: Impact) -> Result<(), Error> {
    let style = match style {
        Impact::Light => "light",
        Impact::Medium => "medium",
        Impact::Heavy => "heavy",
        Impact::Soft => "soft",
        Impact::Rigid => "rigid",
    };
    call("Haptics.Impact", json!({ "style": style })).await.map(|_| ())
}

/// A buzz that says how something went.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn feedback(kind: Feedback) -> Result<(), Error> {
    let kind = match kind {
        Feedback::Success => "success",
        Feedback::Warning => "warning",
        Feedback::Error => "error",
    };
    call("Haptics.Notification", json!({ "type": kind })).await.map(|_| ())
}

/// The light tick of a selection changing, such as a picker moving.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn selection() -> Result<(), Error> {
    call("Haptics.Selection", json!({})).await.map(|_| ())
}

/// Vibrate for `milliseconds`.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn vibrate(milliseconds: u32) -> Result<(), Error> {
    call("Haptics.Vibrate", json!({ "duration": milliseconds })).await.map(|_| ())
}
