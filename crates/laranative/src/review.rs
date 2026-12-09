//! The phone's own request for a rating, from inside the app: Google Play's in-app review on
//! Android, the App Store's on iOS. The `review` plugin.
//!
//! Ask at a good moment, such as after a quest is finished, rather than as the app opens. The
//! phone decides whether it shows, and how often (a few times a year), and doesn't say whether it
//! did, or what the owner chose: so a button can't count on it.

use serde_json::json;

use crate::{Error, call};

/// Ask for a rating, if the phone thinks it's a good time.
///
/// # Errors
///
/// Fails outside a native app, or without the review plugin.
pub async fn request() -> Result<(), Error> {
    call("Review.Request", json!({})).await.map(|_| ())
}
