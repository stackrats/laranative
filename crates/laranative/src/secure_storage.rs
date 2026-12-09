//! Secrets the device keeps encrypted: the Android Keystore and the iOS Keychain. For tokens and
//! keys, rather than the app's database.

use serde_json::{Value, json};

use crate::{Error, call};

/// Keep `value` under `key`.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn set(key: &str, value: &str) -> Result<(), Error> {
    call("SecureStorage.Set", json!({ "key": key, "value": value })).await.map(|_| ())
}

/// The value under `key`, if there is one.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn get(key: &str) -> Result<Option<String>, Error> {
    Ok(call("SecureStorage.Get", json!({ "key": key })).await?.get("value").and_then(Value::as_str).map(str::to_owned))
}

/// Forget the value under `key`.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn delete(key: &str) -> Result<(), Error> {
    call("SecureStorage.Delete", json!({ "key": key })).await.map(|_| ())
}
