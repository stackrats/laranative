use laranative::NativeEvent;
use laravel::event::{Event, listener};

use crate::events::ExampleEvent;
use crate::http::handlers::notes;

#[listener]
pub async fn handle_example(event: Event<ExampleEvent>) {
    tracing::info!(id = event.id, "Example event received");
}

#[listener]
pub async fn clear_notes_when_confirmed(event: Event<NativeEvent>) -> laravel::Result<()> {
    notes::clear_if_confirmed(&event).await
}
