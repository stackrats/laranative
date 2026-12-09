//! Opening links: in the phone's browser, in a browser over the app, or to sign in elsewhere and
//! come back through a deep link.

use serde_json::json;

use crate::{Error, call};

/// Open `url` in the phone's browser.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn open(url: &str) -> Result<(), Error> {
    call("Browser.Open", json!({ "url": url })).await.map(|_| ())
}

/// Open `url` in a browser over the app, which the owner closes to come back.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn open_in_app(url: &str) -> Result<(), Error> {
    call("Browser.OpenInApp", json!({ "url": url })).await.map(|_| ())
}

/// Open a sign-in page whose redirect comes back to the app as a deep link.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn open_auth(url: &str) -> Result<(), Error> {
    call("Browser.OpenAuth", json!({ "url": url })).await.map(|_| ())
}
