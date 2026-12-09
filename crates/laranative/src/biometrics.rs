//! Proving the phone's owner is holding it: Face ID, a fingerprint, or the device's PIN.
//!
//! ```no_run
//! # async fn example() -> Result<(), laranative::Error> {
//! if laranative::biometrics::prompt("Unlock your private notes").authenticate().await? {
//!     // The owner confirmed it.
//! }
//! # Ok(())
//! # }
//! ```
//!
//! The app needs the `biometrics` plugin: `laranative plugin add biometrics`.

use serde::Deserialize;
use serde_json::json;

use crate::{Error, call};

/// What the device can do.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Whether a biometric is enrolled and ready.
    pub is_available: bool,
    /// What kind: 0 none, 1 fingerprint (or Touch ID), 2 face, 3 iris.
    #[serde(default)]
    pub biometry_type: u8,
    /// Why it isn't available, when it isn't.
    #[serde(default)]
    pub error: Option<String>,
}

/// Whether biometrics are available, and which.
///
/// # Errors
///
/// Fails outside a native app, or without the `biometrics` plugin.
pub async fn status() -> Result<Status, Error> {
    let value = call("Biometrics.Status", json!({})).await?;
    serde_json::from_value(value).map_err(|error| Error::UnexpectedResult {
        function: "Biometrics.Status".to_owned(),
        details: error.to_string(),
    })
}

/// Ask the owner to confirm, saying why: `reason` shows in the system's prompt.
pub fn prompt(reason: impl Into<String>) -> Prompt {
    Prompt { reason: reason.into(), title: None, subtitle: None, cancel_title: None, allow_device_credential: true }
}

/// A biometric prompt, to [`authenticate`](Prompt::authenticate).
#[derive(Debug, Clone)]
#[must_use]
pub struct Prompt {
    reason: String,
    title: Option<String>,
    subtitle: Option<String>,
    cancel_title: Option<String>,
    allow_device_credential: bool,
}

impl Prompt {
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn cancel_title(mut self, title: impl Into<String>) -> Self {
        self.cancel_title = Some(title.into());
        self
    }

    /// Whether the device's PIN, pattern or password may stand in for a biometric. On by default,
    /// so phones without one can still confirm.
    pub const fn allow_device_credential(mut self, allow: bool) -> Self {
        self.allow_device_credential = allow;
        self
    }

    /// Show the prompt: `true` once the owner confirms, `false` if they cancel or it fails.
    ///
    /// # Errors
    ///
    /// Fails when biometrics aren't available, outside a native app, or without the plugin.
    pub async fn authenticate(self) -> Result<bool, Error> {
        let parameters = json!({
            "reason": self.reason,
            "title": self.title,
            "subtitle": self.subtitle,
            "cancelTitle": self.cancel_title,
            "allowDeviceCredential": self.allow_device_credential,
        });
        match call("Biometrics.Prompt", parameters).await {
            Ok(_) => Ok(true),
            Err(Error::Native { code, .. }) if is_refusal(&code) => Ok(false),
            Err(error) => Err(error),
        }
    }
}

/// The codes for the owner not confirming, rather than biometrics not working.
fn is_refusal(code: &str) -> bool {
    matches!(code, "userCancel" | "systemCancel" | "appCancel" | "authenticationFailed" | "userFallback")
}
