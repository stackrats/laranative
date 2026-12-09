//! The console's page, its feed, and what its buttons do.

use futures_util::stream::{self, StreamExt};
use laravel::container::Inject;
use laravel::http::sse::{Event, EventStream};
use laravel::http::{Json, Redirect};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::DevServer;

/// The console: the app, the phone and the devices. What the app does arrives on its
/// [`stream`], and the page polls for the devices.
pub(crate) async fn console(server: Inject<dyn DevServer>) -> Page {
    inertia::render(
        "Console",
        props! {
            overview => server.overview(),
            devices => server.devices().await,
            pairing => server.pairing(),
        },
    )
}

/// Everything the dev server has kept, then each new entry as it happens, as `entry` events.
pub(crate) async fn stream(server: Inject<dyn DevServer>) -> EventStream {
    // Following first, then reading what's kept, so nothing recorded in between is missed...
    let live = server.follow();
    let kept = server.entries();
    let last = kept.last().map_or(0, |entry| entry.id);
    let live = live.filter(move |entry| std::future::ready(entry.id > last));

    EventStream::new(stream::iter(kept).chain(live).map(|entry| Event::new("entry", Json(entry)))).without_end_event()
}

#[derive(Deserialize)]
pub(crate) struct DeviceAction {
    serial: String,
    action: String,
}

/// Do something on a device: open the app in LaraNative Dev, install it, or press back or home.
pub(crate) async fn act(
    Params(DeviceAction { serial, action }): Params<DeviceAction>,
    server: Inject<dyn DevServer>,
) -> laravel::Result<Redirect> {
    say(server.act(serial, action).await)?;
    Ok(Redirect::back())
}

#[derive(Deserialize)]
pub(crate) struct Emulator {
    name: String,
}

pub(crate) async fn start_emulator(
    Params(Emulator { name }): Params<Emulator>,
    server: Inject<dyn DevServer>,
) -> laravel::Result<Redirect> {
    say(server.start_emulator(name).await)?;
    Ok(Redirect::back())
}

/// Pair a phone for wireless debugging: the page shows the QR code it scans, and how it's going.
pub(crate) async fn start_pairing(server: Inject<dyn DevServer>) -> laravel::Result<Redirect> {
    if let Err(error) = server.start_pairing() {
        say(Err(error))?;
    }
    Ok(Redirect::back())
}

/// What happened, for the Devices panel to say, once.
fn say(result: Result<String, String>) -> laravel::Result<()> {
    let said = match result {
        Ok(message) => json!({ "message": message }),
        Err(error) => json!({ "error": error }),
    };
    inertia::flash("device", said)
}
