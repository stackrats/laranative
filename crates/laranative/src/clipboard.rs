//! Copying and pasting text.

use serde_json::{Value, json};

use crate::{Error, call};

/// Copy `text`.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn write(text: &str) -> Result<(), Error> {
    call("Clipboard.WriteText", json!({ "text": text })).await.map(|_| ())
}

/// The text copied last, if any.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn read() -> Result<Option<String>, Error> {
    let text =
        call("Clipboard.ReadText", json!({})).await?.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
    Ok((!text.is_empty()).then_some(text))
}
