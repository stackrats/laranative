//! Whether the phone is online, and how.

use serde_json::{Value, json};

use crate::{Error, NativeEvent, call};

/// The phone went online or offline. [`came_online`] says which: an app with work waiting on the
/// network, such as an outbox, can send it then, instead of at its next retry.
pub const CHANGED: &str = "LaraNative\\Network\\Changed";

/// The phone's connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub connected: bool,
    /// `wifi`, `cellular`, `ethernet` or `unknown`.
    pub kind: String,
    /// Whether data costs, as on most mobile plans.
    pub is_expensive: bool,
    /// Whether the owner asked to save data.
    pub is_constrained: bool,
}

/// The phone's connection now.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn status() -> Result<Status, Error> {
    let answer = call("Network.Status", json!({})).await?;
    let flag = |key: &str| answer.get(key).and_then(Value::as_bool).unwrap_or_default();
    Ok(Status {
        connected: flag("connected"),
        kind: answer.get("type").and_then(Value::as_str).unwrap_or("unknown").to_owned(),
        is_expensive: flag("isExpensive"),
        is_constrained: flag("isConstrained"),
    })
}

/// Whether `event` says the phone just went online, from [`CHANGED`]; `false` for any other event.
///
/// ```ignore
/// #[listener]
/// pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
///     if laranative::network::came_online(&event) {
///         outbox::send_pending().await?;
///     }
///     Ok(())
/// }
/// ```
pub fn came_online(event: &NativeEvent) -> bool {
    event.is(CHANGED) && event.payload.get("connected").and_then(Value::as_bool) == Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phone_coming_online_is_told_apart_from_going_offline() {
        let event = |name: &str, connected| NativeEvent {
            name: name.to_owned(),
            payload: json!({ "connected": connected, "type": "wifi" }),
        };
        assert!(came_online(&event(CHANGED, true)));
        assert!(!came_online(&event(CHANGED, false)));
        assert!(!came_online(&event("LaraNative\\Camera\\PhotoTaken", true)));
    }
}
