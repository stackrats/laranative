# Native features

Your Laravel code calls the phone's features through `laranative`, and gets a typed answer, on Android and iOS alike. This page covers calling them, errors and permissions, and the features every app has.

## Calling a feature

```rust
laranative::dialog::toast("Saved").await?;
let info = laranative::device::info().await?;
```

```go
err := dialog.Toast(r.Context(), "Saved")
info, err := device.GetInfo(r.Context())
```

Call them from handlers, listeners, jobs or commands. Each is `async`, and returns a `Result` with `laranative::Error`.

A call that opens something over the app, such as an alert or the camera, returns once it's showing. What the person does with it arrives later, as an [event](events.md).

All of it is LaraNative's own Kotlin and Swift, and none of it needs a WebView.

## Outside the phone

Outside a native app, such as in tests or on a server, every call returns `Error::Unavailable`, so the same app still deploys to a server. `laranative::is_available()` says which it is:

```rust
if laranative::is_available() {
    laranative::dialog::toast("Note saved").await?;
}
```

While a phone is connected to `laranative dev`, it's `true` for every request, even one from a browser on your computer.

## Errors

| Error | When |
| --- | --- |
| `Error::Unavailable` | The app isn't running in a native app |
| `Error::Native { function, code, message }` | The phone's function failed, such as `PERMISSION_DENIED` or `NOT_CONFIGURED` |
| `Error::UnexpectedResult { function, details }` | The phone's answer wasn't what it should be |

Each says what happened in its message, so a screen can show it:

```rust
match laranative::contacts::phone_number().await {
    Ok(Some(picked)) => session.flash("status", format!("{}: {}", picked.name, picked.value)),
    Ok(None) => session.flash("status", "No one picked"),
    Err(laranative::Error::Unavailable) => session.flash("status", "That needs the phone: open the app."),
    Err(error) => session.flash("status", error.to_string()),
}
```

## Permissions

- **The phone's own pickers and screens need none**: files, contacts and the calendar. The app sees only what the owner picks or adds.
- **Features that need one ask when they must**: `geolocation::current_position` and `geolocation::watch`, a notification's `show`, `scanner::scan` and `push::register` ask the first time. A refusal is a `PERMISSION_DENIED` error, or, for the scanner, `None`.
- **The app declares what it may ask for** with `laranative plugin add`, which writes Android's permissions and what iOS says when it asks: [Modules](modules.md).
- **`system::open_app_settings()`** opens the app's page in the phone's settings, where the owner can allow what they once refused.

## Routes that wait on the person

A call that waits on the owner (a permission, a picker, a scan, a face) can take longer than Laravel's 30-second route timeout, which suits a server, not a person. Give those routes longer:

```rust title="src/routes/web.rs"
use laravel::http::middleware::Timeout;
use laravel::time::ToSpan;

let waiting = || Timeout::after(5.minutes());
route.post("/join/scan", home::scan).middleware(waiting());
route.post("/phone/file", phone::pick_file).middleware(waiting());
```

## In every app

These are built into every app. The camera, the microphone and background work need `laranative plugin add` too, for their permissions and settings.

### Dialogs

```rust
laranative::dialog::toast("Saved").await?;

laranative::dialog::alert("Delete all notes?", "This can't be undone.")
    .button("Cancel")
    .button("Delete all")
    .id("clear-notes")
    .show()
    .await?;
```

A toast is a short message at the bottom of the screen. An alert returns once it's showing; the button tapped arrives as `dialog::BUTTON_PRESSED`, with its `index`, its `label`, and the alert's `id`. With no buttons, it has one OK, in the phone's language. [Events](events.md#an-alerts-answer)

### The device

```rust
let info = laranative::device::info().await?;       // name, model, platform, os_version, manufacturer, is_virtual...
let battery = laranative::device::battery().await?; // battery_level (0 to 1), is_charging
laranative::device::vibrate().await?;
laranative::device::flashlight(true).await?;        // the torch, and false for off
```

The device's details don't change while the app runs, so `info` asks once and remembers. Each is an `Option`, as a phone may not say.

The torch goes off by itself when the app closes, and the camera may turn it off, as for a photo or a scan. It's an error on a device with no flash, such as most tablets.

### Sharing

```rust
laranative::share::url("Starter Quest", "Join our quest", "https://quest.example.com/join/PARK42").await?;
laranative::share::file("Our finish", "We found them all", &photo_path).await?;
```

The system's share sheet. A link with `""` for its URL shares just the text. A file is one in the app's storage, such as a photo.

### Files

```rust
let files = laranative::file::picker().types(["application/pdf"]).pick().await?;
let photos = laranative::file::picker().types(["image/*"]).multiple().pick().await?;
```

The phone's own file picker, for files on the phone and the cloud drives it has. Each file picked is copied into the app's storage, as a `PickedFile` with its `path`, `name`, `mime_type` and `size` in bytes, and is the app's to keep, move or delete. None picked is an empty list. In dev mode, picked files are uploaded to your computer, where the app is running.

`file::move_file(from, to)` and `file::copy(from, to)` move and copy files in the app's storage.

`file::open` shows one in the phone's own viewer, such as a PDF the app made:

```rust
laranative::file::open(&receipt_path).await?;
```

On Android it opens in the owner's app for that kind of file, and on iOS in the system's viewer, over the app, where it can be shared and printed too. Either way, they come back to where they were. The file is one of the app's: in `storage/app`, in its temporary folder, or one the owner picked. When nothing on an Android phone opens that kind of file, the error's code is `UNAVAILABLE`: offer `share::file` then. In dev mode, the file goes to the phone with the call, as one that's shared does.

### The clipboard

```rust
laranative::clipboard::write("PARK42").await?;
let copied: Option<String> = laranative::clipboard::read().await?;
```

### Contacts

```rust
if let Some(picked) = laranative::contacts::phone_number().await? {
    // picked.name, picked.value
}
let email = laranative::contacts::email().await?;
```

The phone's own contact picker, for a phone number or an email address. `None` when the owner doesn't pick one.

### The calendar

```rust
let outcome = laranative::calendar::event("The quest's finale")
    .starts(tomorrow)
    .location("The park")
    .notes("Bring the team")
    .add()
    .await?;
```

The calendar opens its own editor with the event filled in. An event ends an hour after it starts unless you set `ends`. Use `all_day()` for an all-day event.

On iOS 17 and later, `add` waits and returns `Outcome::Saved` or `Outcome::Cancelled`. On Android, it returns `Outcome::Opened` once the editor launches. The user can then decide whether to save.

### The browser

```rust
laranative::browser::open("https://laranative.com").await?;        // the phone's browser
laranative::browser::open_in_app("https://laranative.com").await?; // a browser over the app
laranative::browser::open_auth(&sign_in_url).await?;               // a sign-in page that comes back by a link
```

`open_auth` opens a sign-in page whose redirect comes back to the app as a [link that opens it](links.md).

### The network

```rust
let status = laranative::network::status().await?;
if status.connected && !status.is_expensive { /* ... */ }
```

Whether the phone is online, and how: `kind` is `wifi`, `cellular`, `ethernet` or `unknown`; `is_expensive` when data costs, as on most mobile plans; `is_constrained` when the owner asked to save data. As it goes online or offline, `network::CHANGED` arrives, and `network::came_online(&event)` says which.

### Secure storage

```rust
laranative::secure_storage::set("vault-key", &key).await?;
let key: Option<String> = laranative::secure_storage::get("vault-key").await?;
laranative::secure_storage::delete("vault-key").await?;
```

Secrets the phone keeps encrypted, in Android's Keystore and iOS's Keychain: for tokens and keys, rather than the app's database.

### The screen

```rust
use laranative::system::{self, Orientation};

system::keep_awake(true).await?;
system::lock_orientation(Orientation::Portrait).await?;
system::lock_orientation(Orientation::Any).await?;
```

`keep_awake` keeps the screen on while the app's open, as a map or a timer would, until it's `false` again. `lock_orientation` holds the app upright (`Portrait`) or sideways (`Landscape`), or lets it turn again (`Any`). On iOS, holding it works in an app with no WebView; with one, the app still turns with the phone.

```rust
system::privacy_screen(true).await?;
```

`privacy_screen` keeps what the app shows private until it's `false` again, or the app closes. Turn it on as a private page opens and off as it closes, or once for the whole app.

- **On Android**, screenshots, screen recordings and the list of recent apps show nothing of the app.
- **On iOS**, no app can stop a screenshot. The app is covered in the list of recent apps, and whenever the owner is on their way out of it.

### Leaving the app and coming back

`system::PAUSED` arrives as the owner leaves the app, for another or for the home screen, or locks the phone. `system::RESUMED` arrives as they come back, and `system::resumed(&event)` says how long they were away:

```rust title="src/listeners/mod.rs"
#[listener]
pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
    if event.is(laranative::system::PAUSED) {
        drafts::save().await?;
    }
    if laranative::system::resumed(&event).is_some_and(|away| away > Duration::from_secs(5 * 60)) {
        vault::lock().await?;
    }
    Ok(())
}
```

The phone may close the app any time after `PAUSED`, without another word, so that's when to save what isn't saved. It gives the app a few seconds for it: leave anything longer to [background work](background.md). The app opening afresh sends neither. On Android, a screen that isn't the app's own, such as the camera's, the file picker's or the browser's, counts as leaving.

A screen with `.reload_on(laranative::system::RESUMED)` loads again each time the owner comes back to it.

### Audio

```rust
laranative::audio::play(&recording_path).await?;
laranative::audio::stop().await?;
```

Plays a recording on the phone, stopping any other.

### The camera

`laranative plugin add camera`, for its permissions.

```rust
laranative::camera::take_photo("checkpoint-3").await?;
laranative::camera::record_video("checkpoint-3", Some(30)).await?;
laranative::camera::pick("profile", laranative::camera::Kind::Images, 1).await?;
```

The camera opens over the app, and the photo comes later, as `camera::PHOTO_TAKEN` (or `PHOTO_CANCELLED`). A video comes as `VIDEO_RECORDED`, and photos or videos picked from the library as `MEDIA_SELECTED`. The id you give comes back with it, to say which of the app's things it's for. `camera::media(&event)` reads what came:

```rust title="src/listeners/mod.rs"
#[listener]
pub async fn keep_photo(event: Event<NativeEvent>) -> laravel::Result<()> {
    if !event.is(laranative::camera::PHOTO_TAKEN) {
        return Ok(());
    }
    for photo in laranative::camera::media(&event) {
        // photo.path, photo.mime_type, photo.id, photo.taken_at, photo.latitude, photo.longitude
    }
    Ok(())
}
```

A screen waiting for it loads again once the listener's done, with `.reload_on(laranative::camera::PHOTO_TAKEN)`. In dev mode, the photo is uploaded to your computer, so the listener reads it there.

### The microphone

`laranative plugin add microphone`, for its permission.

```rust
laranative::microphone::start("answer-3", Some(60)).await?; // records M4A, for at most 60 seconds
laranative::microphone::stop().await?;                       // microphone::RECORDED follows
```

`pause`, `resume`, `status` (`idle`, `recording` or `paused`) and `level` (how loud it is now, from 0 to 1, for a meter) help along the way. The recording arrives as `microphone::RECORDED`, read with `camera::media(&event)`, as a photo is.

### Background work

`laranative plugin add background`: [Background work](background.md).

## In the apps that include them

The scanner, biometrics, location, haptics, notifications, push, maps, video, saving to Photos, ratings and in-app purchases are modules, added with one command each: [Modules](modules.md).

## Any function, by name

Each feature is a function on the phone, called by name with JSON, such as `Dialog.Toast`. `laranative::call` calls one directly, and returns its answer as JSON:

```rust
let answer = laranative::call("Network.Status", serde_json::json!({})).await?;
```

The typed functions above are the better way: this is for what they don't cover.

## In Laravel Go

Each feature is a package of `laranative.com/go`, with the same functions in Go's style, each taking a `context.Context`: [LaraNative for Go](go.md#the-packages).
