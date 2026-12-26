use laranative::NativeEvent;
use laravel::event::{Event, listener};

use crate::events::ExampleEvent;
use crate::http::handlers::outside;

#[listener]
pub async fn handle_example(event: Event<ExampleEvent>) {
    tracing::info!(id = event.id, "Example event received");
}

/// What the phone tells the app by itself: that it moved, and that its owner came back.
#[listener]
pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
    outside::note(&event).await
}
