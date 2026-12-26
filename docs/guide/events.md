# Events

What happens on the phone later, such as an alert's button tapped, a photo taken, or the network coming back, reaches your app as a native event. This page covers listening for them, screens that load again after one, and every event's name.

## Listening

A native event is a `laranative::NativeEvent`, which the app's listeners get as any other event:

```rust title="src/listeners/mod.rs"
use laranative::NativeEvent;
use laravel::event::{Event, listener};

#[listener]
pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
    // Results waiting to send go now, rather than at their next retry...
    if laranative::network::came_online(&event) || laranative::background::is_run(&event) {
        crate::outbox::send_waiting().await?;
    }
    Ok(())
}
```

A `NativeEvent` has its `name` and its `payload`, as JSON. `event.is(name)` says whether it's the one named, and `event.string(key)` and `event.integer(key)` read its payload. Most features have a helper that reads their events for you, such as `camera::media`, `notifications::tapped` and `network::came_online`.

In Laravel Go, a listener takes a `laranative.NativeEvent`, with `Is`, `Text`, `Integer` and `Field`:

```go title="listeners/listeners.go"
var All = []laravel.Listener{
	laravel.Listen(func(ctx context.Context, event laranative.NativeEvent) error {
		if network.CameOnline(event) {
			// ...send what's waiting...
		}
		return nil
	}),
}
```

## An alert's answer

An alert returns as soon as it shows. The button tapped arrives later, with the id the alert was given, so a listener can tell its alerts apart:

```rust title="src/http/handlers/notes.rs"
const CLEAR_ALERT: &str = "clear-notes";

pub async fn clear() -> laravel::Result<Redirect> {
    laranative::dialog::alert("Delete all notes?", "This can't be undone.")
        .button("Cancel")
        .button("Delete all")
        .id(CLEAR_ALERT)
        .show()
        .await?;
    Ok(Redirect::to("/"))
}

pub async fn clear_if_confirmed(event: &NativeEvent) -> laravel::Result<()> {
    let confirmed = event.is(laranative::dialog::BUTTON_PRESSED)
        && event.string("id") == Some(CLEAR_ALERT)
        && event.integer("index") == Some(1);
    if confirmed {
        Note::query().delete().await?;
    }
    Ok(())
}
```

```rust title="src/listeners/mod.rs"
#[listener]
pub async fn clear_notes_when_confirmed(event: Event<NativeEvent>) -> laravel::Result<()> {
    notes::clear_if_confirmed(&event).await
}
```

The camera, the microphone and the library work the same way: the id you give comes back with what was taken.

## Screens that load again

A screen can load again once the app's listeners have handled an event, keeping what's been typed into it. A checkpoint's screen shows its photo as soon as it's kept:

```rust
Screen::new(checkpoint.title.clone())
    .reload_on(laranative::camera::PHOTO_TAKEN)
    .reload_on(laranative::microphone::RECORDED)
```

```html
<reload-on event="LaraNative\Camera\PhotoTaken"/>
<reload-on event="LaraNative\Microphone\Recorded"/>
```

Your app can say an event of its own happened, such as data that came in from your server: its listeners hear it, and the screens that reload on it load again.

```rust title="Laravel Rust"
laranative::view::notify("App\\Messages\\Arrived", json!({ "count": 3 })).await?;
```

```go title="Laravel Go"
err := view.Notify(ctx, `App\Messages\Arrived`, map[string]any{"count": 3})
```

`laranative::tables` does this as rows come in from your server, with `tables::CHANGED`.

## Web pages

After the listeners have run, a web page gets the event as a `native-event` DOM event: [Web pages](web-pages.md#the-phones-features-from-a-page).

## In dev mode

Under `laranative dev`, events travel from the phone to your computer, where the app and its listeners run. Files an event names, such as a photo just taken, are uploaded with it, so the listener reads them there.

## The events

| Rust | Go | The event's name | Its payload |
| --- | --- | --- | --- |
| `dialog::BUTTON_PRESSED` | `dialog.ButtonPressed` | `LaraNative\Dialog\ButtonPressed` | `index`, `label`, and the alert's `id` |
| `camera::PHOTO_TAKEN` | `camera.PhotoTaken` | `LaraNative\Camera\PhotoTaken` | The photo: read it with `camera::media` |
| `camera::VIDEO_RECORDED` | `camera.VideoRecorded` | `LaraNative\Camera\VideoRecorded` | The video: `camera::media` |
| `camera::MEDIA_SELECTED` | `camera.MediaSelected` | `LaraNative\Camera\MediaSelected` | The photos and videos picked: `camera::media` |
| `camera::PHOTO_CANCELLED` | `camera.PhotoCancelled` | `LaraNative\Camera\PhotoCancelled` | |
| `camera::VIDEO_CANCELLED` | `camera.VideoCancelled` | `LaraNative\Camera\VideoCancelled` | |
| `camera::PERMISSION_DENIED` | `camera.PermissionDenied` | `LaraNative\Camera\PermissionDenied` | |
| `microphone::RECORDED` | `microphone.Recorded` | `LaraNative\Microphone\Recorded` | The recording: `camera::media` |
| `microphone::CANCELLED` | `microphone.Cancelled` | `LaraNative\Microphone\Cancelled` | |
| `network::CHANGED` | `network.Changed` | `LaraNative\Network\Changed` | `connected`, and `type`, such as `wifi`: `network::came_online` |
| `system::PAUSED` | `system.Paused` | `LaraNative\System\Paused` | |
| `system::RESUMED` | `system.Resumed` | `LaraNative\System\Resumed` | `seconds` away: `system::resumed` |
| `geolocation::MOVED` | `geolocation.Moved` | `LaraNative\Geolocation\Moved` | The position: `geolocation::moved` |
| `notifications::TAPPED` | `notifications.Tapped` | `LaraNative\Notifications\NotificationTapped` | `id` and `data`: `notifications::tapped` |
| `push::TOKEN_GENERATED` | `notifications.TokenGenerated` | `LaraNative\Push\TokenGenerated` | `token` |
| `push::RECEIVED` | `notifications.PushReceived` | `LaraNative\Notifications\PushReceived` | `title`, `body` and `data`: `push::received` |
| `background::RUN` | `background.Run` | `LaraNative\Background\Run` | |
| `tables::CHANGED` | `tables.Changed` | `LaraNative\Tables\Changed` | `table` |
| `sync::CHANGED` | | `LaraNative\Sync\Changed` | `document` |

The names are the same from Rust and Go. The phone also sends `LaraNative\View\Action` for each tap on a native screen, which LaraNative turns into a request: apps don't need to listen for it.
