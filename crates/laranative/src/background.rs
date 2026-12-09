//! Work that runs once the phone is online, even with the app closed, such as an outbox: the
//! `background` plugin (`laranative plugin add background`).
//!
//! Ask with [`when_online`] when something is waiting on the network. Once the phone is online,
//! it gives the app some time in the background: Android's WorkManager runs Laravel without the
//! app's screens, and iOS launches the app in the background for a processing task. Either way,
//! the app's listeners get [`RUN`], and queued jobs run after them.
//!
//! ```ignore
//! #[listener]
//! pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
//!     if laranative::background::is_run(&event) || laranative::network::came_online(&event) {
//!         outbox::send_pending().await?;
//!     }
//!     Ok(())
//! }
//! ```
//!
//! The phone decides when: Android soon after the network is back, iOS when it suits the battery,
//! which may be hours. Native calls that need the app's screens, such as alerts, are unavailable
//! then; secure storage and the network's status work.

use serde_json::json;

use crate::{Error, NativeEvent, call};

/// The phone gave the app time in the background, as [`when_online`] asked.
pub const RUN: &str = laranative_catalog::BACKGROUND_RUN;

/// Ask the phone for time in the background once it's online, even if the app is closed by then.
/// Asking again before then asks once. iOS may decline, when the owner turned Background App
/// Refresh off, and on the simulator: the work then waits until the app's next open.
///
/// # Errors
///
/// Fails outside a native app, or without the `background` plugin.
pub async fn when_online() -> Result<(), Error> {
    call("Background.WhenOnline", json!({})).await.map(|_| ())
}

/// Whether `event` is the phone's time in the background, [`RUN`].
pub fn is_run(event: &NativeEvent) -> bool {
    event.is(RUN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_is_told_apart() {
        let event = |name: &str| NativeEvent { name: name.to_owned(), payload: json!({}) };
        assert!(is_run(&event("LaraNative\\Background\\Run")));
        assert!(!is_run(&event("LaraNative\\Network\\Changed")));
    }
}
