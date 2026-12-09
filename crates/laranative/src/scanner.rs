//! Scanning QR codes and barcodes with the camera.
//!
//! ```no_run
//! # async fn example() -> Result<(), laranative::Error> {
//! if let Some(code) = laranative::scanner::scan().await? {
//!     println!("{} ({})", code.content, code.format);
//! }
//! # Ok(())
//! # }
//! ```
//!
//! The app needs the `scanner` plugin: `laranative plugin add scanner`.

use serde::Deserialize;
use serde_json::json;

use crate::{Error, call};

/// What the camera read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Code {
    pub content: String,
    /// Such as `QR_CODE` or `EAN_13`.
    pub format: String,
}

/// Show the camera full screen until it reads a code, asking for the camera first if it hasn't
/// been asked. `None` when the owner cancels or refuses the camera.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn scan() -> Result<Option<Code>, Error> {
    let state = |value: &serde_json::Value| {
        value.get("camera").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned()
    };
    let mut camera = state(&call("Scanner.CheckPermissions", json!({})).await?);
    if camera != "granted" {
        camera = state(&call("Scanner.RequestPermissions", json!({})).await?);
    }
    if camera != "granted" {
        return Ok(None);
    }

    match call("Scanner.Scan", json!({ "windowed": false })).await {
        Ok(value) => serde_json::from_value(value).map(Some).map_err(|error| Error::UnexpectedResult {
            function: "Scanner.Scan".to_owned(),
            details: error.to_string(),
        }),
        Err(Error::Native { message, .. }) if message.to_lowercase().contains("cancel") => Ok(None),
        Err(error) => Err(error),
    }
}

/// Stop a scan in progress.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn cancel() -> Result<(), Error> {
    call("Scanner.Cancel", json!({})).await.map(|_| ())
}
