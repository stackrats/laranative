use laranative::NativeEvent;
use laravel::event::{Event, listener};

use crate::connection;
use crate::models::Server;

/// An app opened from a laptop, which the shell reports: keep its dev server, to open again.
#[listener]
pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
    if !event.is(connection::OPENED) {
        return Ok(());
    }
    let (Some(url), Some(link)) = (event.string("url"), event.string("link")) else {
        return Ok(());
    };
    Server::opened(url, link).await
}
