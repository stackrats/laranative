//! Push notifications from the app's server: through Firebase Cloud Messaging on Android, APNs
//! on iOS.
//!
//! ```no_run
//! # async fn example() -> Result<(), laranative::Error> {
//! let token = laranative::push::register().await?;
//! // ...and the app's server sends to `token`.
//! # Ok(())
//! # }
//! ```
//!
//! [`register`] asks for permission and returns the phone's push token, for the app's server to
//! send to. The token can change; [`TOKEN_GENERATED`] says when. A push that arrives while the app
//! is open sends [`RECEIVED`] (see [`received`]) and shows as a notification; otherwise the phone
//! shows it, and tapping it sends [`notifications::TAPPED`](crate::notifications::TAPPED) with its
//! data. Android needs the app's Firebase project: its `google-services.json` in `native/`. On
//! iOS, `laranative plugin add push` gives the app the Push Notifications entitlement; the
//! token is the phone's APNs token.
//!
//! The app needs the `push` plugin, which brings `notifications`: `laranative plugin add push`.

use serde_json::{Value, json};

use crate::{Error, NativeEvent, call};

#[cfg(feature = "push-server")]
pub mod server;

/// The server's route for phones' push tokens, which [`share_token`] posts to.
pub const TOKENS_PATH: &str = "/api/laranative/push-tokens";

/// The phone has a push token for the app, new or changed: [`NativeEvent::string`]`("token")`.
pub const TOKEN_GENERATED: &str = laranative_catalog::PUSH_TOKEN;
/// A push arrived while the app was open: see [`received`].
pub const RECEIVED: &str = laranative_catalog::PUSH_RECEIVED;

/// A push notification that arrived while the app was open.
#[derive(Debug, Clone, PartialEq)]
pub struct Push {
    pub title: Option<String>,
    pub body: Option<String>,
    /// The data the server sent with it.
    pub data: Value,
}

/// The push a [`RECEIVED`] event brings.
pub fn received(event: &NativeEvent) -> Option<Push> {
    if !event.is(RECEIVED) {
        return None;
    }
    let text = |key: &str| event.string(key).map(str::to_owned);
    Some(Push {
        title: text("title"),
        body: text("body"),
        data: event.payload.get("data").cloned().unwrap_or(Value::Null),
    })
}

/// Ask for permission if need be, and return the phone's push token for the app's server.
///
/// # Errors
///
/// Fails when permission is refused, when the app has no Firebase project on Android
/// (`NOT_CONFIGURED`) or no push entitlement on iOS, outside a native app, or without the plugin.
pub async fn register() -> Result<String, Error> {
    let function = "Notifications.RegisterForPush";
    let answer = call(function, json!({})).await?;
    answer.get("deviceToken").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| Error::UnexpectedResult {
        function: function.to_owned(),
        details: format!("no deviceToken in {answer}"),
    })
}

/// Whether the app can get a push token, without asking for anything: on Android, whether it's
/// built with its Firebase project. iOS answers yes; its entitlement shows when registering.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn is_configured() -> Result<bool, Error> {
    let answer = call("Notifications.PushConfigured", json!({})).await?;
    Ok(answer.get("configured").and_then(Value::as_bool).unwrap_or(false))
}

/// Stop receiving push notifications: the token stops working.
/// `account::sign_out` calls it, so a signed-out phone gets none of the account's pushes.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn unregister() -> Result<(), Error> {
    call("Notifications.UnregisterForPush", json!({})).await.map(|_| ())
}

/// Register for push ([`register`]), and send the token to the app's server, signed in as
/// `account`, so it can send to this phone: `{"token", "platform"}` to [`TOKENS_PATH`], which the
/// server keeps with
/// [`push::server::keep_token_from`](crate::push::server::keep_token_from). Returns the token.
///
/// # Errors
///
/// Fails as [`register`] does, and when the server can't be reached or refuses the token.
#[cfg(feature = "laravel-rust")]
pub async fn share_token(account: &crate::account::Account) -> laravel::Result<String> {
    let token = register().await.map_err(|error| laravel::Error::msg(error.to_string()))?;
    let platform = match crate::device::info().await.ok().and_then(|info| info.platform) {
        Some(platform) if platform.eq_ignore_ascii_case("ios") => "ios",
        _ => "android",
    };
    let response = account
        .remote(TOKENS_PATH)
        .post()
        .header("accept", "application/json")
        .json(json!({ "token": token, "platform": platform }))
        .await?;
    if !response.successful() {
        return Err(laravel::Error::msg(format!("The server answered HTTP {}.", response.status().as_u16())));
    }
    Ok(token)
}
