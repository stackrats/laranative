# Modules

Some of the phone's features are built into an app only when it includes them, with one command each. This page covers `laranative plugin`, what it changes in the app, and each module.

## Adding and removing

```sh
laranative plugin list                       # what there is, and what the app includes
laranative plugin add scanner geolocation    # adds them, with what Android and iOS need
laranative plugin remove scanner             # and takes them out again
```

Rebuild the app afterwards, with `laranative run android` or `run ios`, for the change to reach the phone. LaraNative Dev has every module already but push (it can't receive your app's pushes), so under `laranative dev` they work straight away.

An app links the native libraries for the plugins it includes. Some built-in features, such as the camera and microphone, use the same command to enable their permissions.

## What a plugin changes

Each module is a plugin, as anyone's can be ([Writing a plugin](plugins.md)): a crate, `laranative-plugin-<name>`, which carries its Android library and its Swift package. `laranative plugin add` turns on what each needs, and only that:

- **Its native code**: the plugin's crate, in `native/Cargo.toml`. The app's next build includes its Android library and its Swift package, found as the app starts; an app without it has none of its code, nor its libraries.
- **What it builds on**: push brings notifications.
- **Android's permissions**, in a marked block of the Android project's manifest.
- **What iOS says when it asks the owner**, in `native/Info.ios.plist`, which is merged into the app's `Info.plist`. Descriptions you write there yourself win.
- **Push's entitlement**, in the Xcode project.

The app's plugins are listed under `[package.metadata.laranative]` in `native/Cargo.toml`. Remove a plugin to clear its generated settings and any dependencies that no other plugin needs. Dependencies added explicitly stay installed. The same commands work for plugins from a folder or crates.io. For example, run `laranative plugin add ./plugins/battery-saver`.

## The plugins

| Name | What it adds | Its code |
| --- | --- | --- |
| `camera` | The camera's permissions: photos, videos and the library | Built into every app |
| `microphone` | The microphone's permission | Built into every app |
| `background` | Work that runs once the phone's online, even with the app closed | Built into every app; this adds its settings |
| `scanner` | QR codes and barcodes, read with the camera | A module |
| `biometrics` | Face ID, a fingerprint, or the phone's PIN | A module |
| `geolocation` | Where the phone is, and where it goes | A module |
| `haptics` | Taps and buzzes | A module |
| `notifications` | Notifications, now, later, or every day or week, and badges | A module |
| `push` | Notifications from your server | A module, which brings `notifications` |
| `maps` | Maps in native screens, on Android | A module |
| `video` | Video in native screens, on Android | A module |
| `photos` | Saving photos and videos to the phone's library | A module |
| `review` | The phone's own request for a rating | A module |
| `purchases` | In-app purchases and subscriptions | A module |
| `sync` | Documents several phones edit, which merge | Rust, in the app itself: [Shared documents](shared-documents.md) |

Dialogs, the device, sharing, files, the clipboard, contacts, the calendar, the browser, the network, secure storage and the screen are in every app, with nothing to add: [Native features](native-features.md#in-every-app).

## The scanner

```rust
match laranative::scanner::scan().await? {
    Some(code) => { /* code.content, code.format, such as QR_CODE or EAN_13 */ }
    None => { /* cancelled, or the camera was refused */ }
}
```

The camera shows full screen until it reads a code. It asks for camera permission the first time. You can cancel with `scanner::cancel()` or use the Android Back button. Scans time out after two minutes on both platforms. Give the route enough time to wait for the result. [Routes that wait on the person](native-features.md#routes-that-wait-on-the-person)

## Biometrics

```rust
if laranative::biometrics::prompt("Open organiser mode").title("Organiser mode").authenticate().await? {
    // The owner confirmed it.
}

let status = laranative::biometrics::status().await?;
// status.is_available, status.biometry_type: 0 none, 1 fingerprint (or Touch ID), 2 face, 3 iris
```

`authenticate` is `true` once the owner confirms, and `false` if they cancel or it doesn't match. The phone's PIN, pattern or password may stand in, so phones without a biometric can still confirm: `.allow_device_credential(false)` says they may not. `subtitle` and `cancel_title` say more on the prompt. It's an error when biometrics aren't available.

## Location

```rust
let here = laranative::geolocation::current_position().await?;
// here.latitude, here.longitude, here.accuracy (metres), here.altitude, here.speed, here.heading, here.timestamp

let metres = laranative::geolocation::distance((here.latitude, here.longitude), (-36.8485, 174.7633));
let degrees = laranative::geolocation::bearing((here.latitude, here.longitude), (-36.8485, 174.7633));
```

| Function | What it does |
| --- | --- |
| `current_position()` | Where the phone is now, accurately, asking for permission first if it must |
| `position(high_accuracy)` | Where it is now, without asking. High accuracy uses GPS, which is slower and uses more battery |
| `recent_position(max_age)` | A position no older than `max_age`, quickly: one the phone has comes back at once, and a new one gets five seconds |
| `permissions()`, `request_permissions()` | Whether the app may use the location, and asking for it |
| `distance(from, to)` | Metres between two positions, along the Earth's surface |
| `bearing(from, to)` | The compass bearing from one to the other, in degrees from north |
| `watch()`, `stop_watching()` | Following the phone as it moves |

### Following the phone

```rust
laranative::geolocation::watch().distance(25.0).start().await?;
```

Each move sends the app's listeners `geolocation::MOVED`, which `geolocation::moved(&event)` reads as a position:

```rust title="src/listeners/mod.rs"
#[listener]
pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
    if let Some(here) = laranative::geolocation::moved(&event) {
        track::add(here).await?;
    }
    Ok(())
}
```

A screen with `.reload_on(laranative::geolocation::MOVED)` follows along. `start` asks for permission first if it must.

| Setting | What it does | By itself |
| --- | --- | --- |
| `.distance(metres)` | Says so each time the phone has gone this far. 0 is every position it has | 10 metres |
| `.interval(duration)` | Says so no more often than this | A second |
| `.high_accuracy(false)` | Uses the network's estimate, to within a street or so, which uses less battery | GPS |

The phone is followed while the app's open, not in the background: leaving the app rests it, and coming back goes on. It stops with `stop_watching()`, or when the app closes. One watch runs at a time, so starting another takes its place.

## Haptics

```rust
use laranative::haptics::{self, Feedback, Impact};

haptics::impact(Impact::Light).await?;       // Light, Medium, Heavy, Soft or Rigid
haptics::feedback(Feedback::Success).await?; // Success, Warning or Error
haptics::selection().await?;                 // the tick of a picker moving
haptics::vibrate(200).await?;                // milliseconds
```

## Notifications and push

[Notifications and push](notifications.md) has them both.

## Maps and video

Parts of native screens: [Maps and video](components.md#maps-and-video). iOS has them in every app; on Android, their modules add MapLibre and Media3.

## Saving to Photos

```rust
laranative::photos::save(&photo.path).await?;
```

Saves a photo or video the app has, such as one the camera took, to the phone's library: in Pictures (or Movies) under the app's name, on Android. iOS asks the owner first. It needs Android 10 or later.

## Ratings

```rust
laranative::review::request().await?;
```

The phone's own request for a rating, from inside the app: Google Play's in-app review, and the App Store's. Ask at a good moment, such as after a quest is finished, rather than as the app opens. The phone decides whether it shows, and how often (a few times a year), and doesn't say whether it did, so a button can't count on it.

## In-app purchases

```rust
use laranative::purchases;

let products = purchases::products(["premium"]).await?;     // id, title, description, price ("$4.99")
if let Some(purchase) = purchases::buy("premium").await? {
    // Your server checks purchase.token with the store, then gives what was bought...
    purchases::finish(&purchase, false).await?;
}
let owned = purchases::owned().await?;                        // for restoring purchases on a new phone
```

Through the phone's store: Google Play Billing on Android, StoreKit 2 on iOS. The products are the app's, set up in Google Play Console and App Store Connect with the same IDs.

- `buy` shows the store's own sheet, and is `None` when the owner cancels.
- A purchase comes with the store's `token`: Google Play's purchase token, or StoreKit's signed transaction. Your server checks it with the store before it gives what was bought.
- Then `finish` it, with `true` for something bought again and again, such as coins. Google Play refunds a purchase that isn't finished within three days.
- A purchase's `state` is `pending` while the store waits on the owner, such as for a card to be approved; `is_purchased()` says once it's paid for.

LaraNative Dev's store has none of your app's products, so try them in a build of your app, on Play's internal testing or TestFlight. Buying needs a store account signed in on the phone.

## In Laravel Go

The same modules, added the same way, with the same functions in Go's packages. `sync` is Laravel Rust's alone for now. [LaraNative for Go](go.md)
