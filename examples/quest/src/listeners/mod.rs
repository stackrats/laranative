use laranative::NativeEvent;
use laravel::event::{Event, listener};

use crate::http::handlers::{checkpoints, home};

/// What the phone reports later: a photo taken, a voice answer recorded, a reminder tapped, the
/// phone back online, time in the background.
#[listener]
pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
    // Results waiting to send go now, rather than at their next retry, even with the app closed...
    if laranative::network::came_online(&event) || laranative::background::is_run(&event) {
        crate::sync::send_waiting().await?;
    }
    home::open_when_tapped(&event).await?;
    checkpoints::keep_photo(&event).await?;
    checkpoints::keep_voice(&event).await
}
