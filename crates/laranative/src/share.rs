//! The system's share sheet: send a link, some text or a file to another app.

use serde_json::{Value, json};

use crate::{Error, call};

/// Share a link, with a title and some text; with no link (`""`), just the text.
///
/// # Errors
///
/// Fails outside a native app, or when there's nothing to share: no link and no text.
pub async fn url(title: &str, text: &str, url: &str) -> Result<(), Error> {
    let answer = call("Share.Url", json!({ "title": title, "text": text, "url": url })).await?;
    shared("Share.Url", &answer)
}

/// Share a file in the app's storage, such as a photo, with a message.
///
/// # Errors
///
/// Fails outside a native app, or for a file outside the app's storage.
pub async fn file(title: &str, message: &str, path: &str) -> Result<(), Error> {
    let answer = call("Share.File", json!({ "title": title, "message": message, "filePath": path })).await?;
    shared("Share.File", &answer)
}

/// The share sheet's answer: an `error` when it didn't open.
fn shared(function: &str, answer: &Value) -> Result<(), Error> {
    match answer.get("error").and_then(Value::as_str) {
        Some(error) => Err(Error::Native {
            function: function.to_owned(),
            code: "SHARE_FAILED".to_owned(),
            message: error.to_owned(),
        }),
        None => Ok(()),
    }
}
