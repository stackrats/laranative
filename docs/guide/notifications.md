# Notifications and push

Notifications are reminders the phone shows, now, later, or every day or week, even with the app closed. Push notifications come from your server. This page covers both, and what happens when one's tapped.

## Notifications

```sh
laranative plugin add notifications
```

```rust
use std::time::Duration;

laranative::notifications::notification(7, "Revisit the waterfall")
    .body("You saved it a week ago.")
    .after(Duration::from_secs(7 * 24 * 60 * 60))
    .extra(serde_json::json!({ "waypoint": 3 }))
    .show()
    .await?;
```

A notification has an id of the app's choosing and a title, and shows now, or later with `at(time)` or `after(delay)`. `extra` is data for the app when it's tapped. `show` asks the owner for permission first, if it hasn't been asked, and is a `PERMISSION_DENIED` error when they refuse.

| Function | What it does |
| --- | --- |
| `notifications::cancel(&[7])` | Cancels scheduled notifications, by their ids, those that come round again included |
| `notifications::pending()` | The notifications scheduled and not shown yet, and those that come round again |
| `notifications::is_permitted()` | Whether the app may show notifications |
| `notifications::request_permission()` | Asks the owner to let it |
| `notifications::set_badge(3)` | Puts a count on the app's icon, or none for 0 |

To save the battery, Android may show a scheduled notification up to ten minutes late, or an hour while the phone's been left alone for a long time, as overnight. Google Play keeps exact times for clocks and calendars.

A badge's count is iOS's. Android shows a dot for the app's notifications by itself, with no count to set, so there `set_badge` does nothing.

Quest schedules a quest's reminders as it starts: five minutes left, and time's up, which show even with the app closed.

## Every day, or every week

```rust
use laranative::notifications::{Weekday, notification};

notification(8, "Write a few lines").daily(20, 30).show().await?;
notification(9, "Put the bins out").weekly(Weekday::Tuesday, 19, 0).show().await?;
```

The hour is from 0 to 23, and the time is the phone's own: half past eight in the evening wherever the phone is, through daylight saving, and after the phone restarts. It comes round until the app cancels it, and showing another with the same id replaces it, such as when the owner changes the time.

A reminder set in LaraNative Dev keeps coming after the preview ends: cancel it from your app, or remove LaraNative Dev's notifications in the phone's settings.

## When one's tapped

Tapping a notification sends `notifications::TAPPED` to the app's listeners, with the notification's `extra`. That includes the tap that opened the app.

```rust title="src/listeners/mod.rs"
#[listener]
pub async fn open_when_tapped(event: Event<NativeEvent>) -> laravel::Result<()> {
    if let Some(tap) = laranative::notifications::tapped(&event) {
        if let Some(id) = tap.data["quest"].as_i64() {
            laravel::cache::put("open-next", id, 10.minutes()).await?;
        }
    }
    Ok(())
}
```

A `Tap` has the notification's `id` (none for a push) and its `data`. Quest keeps the quest to open, and its first screen redirects there.

## Push

```sh
laranative plugin add push
```

Push brings notifications with it. Your server sends a push to Firebase Cloud Messaging for Android phones, or APNs for iPhones, addressed to the phone's token. Once the phone has [signed in](accounts.md), it sends its token to your server:

```rust
let account = laranative::account::current().await?.expect("signed in");
laranative::push::share_token(&account).await?;
```

`share_token` asks for permission if it must, gets the phone's push token, and posts it to your server's `/api/laranative/push-tokens`, which keeps it ([Sending from your server](#sending-from-your-server)). `push::register()` gets the token alone, for a server of your own design. The token can change: `push::TOKEN_GENERATED` says when, with the new one as its `token`. `push::is_configured()` says whether the app can get a token, without asking anything, and `push::unregister()` stops pushes coming.

- **On Android**, the app needs its Firebase project. Put its `google-services.json`, from the Firebase console for the app's ID, in `native/`, and the build uses it. Without it, `register` fails with `NOT_CONFIGURED`, rather than crashing.
- **On iOS**, `laranative plugin add push` gives the app the Push Notifications entitlement, and the token is the phone's APNs token, so your server sends to APNs for iPhones.

Push hasn't yet been tried end to end with a Firebase project, or on a real iPhone, so check it on your own phones before you count on it.

## Sending from your server

Your server keeps each user's phones' tokens, and sends to all of them. Turn on the crate's `push-server` feature in the server's build (as Notebook's `server` feature does, so the phone's build leaves it out), make the tokens' table in a migration, and add the route behind the phones' tokens:

```rust title="database/migrations/2026_12_09_000001_create_laranative_tables.rs"
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    laranative::account::migrate(tx).await?;
    laranative::push::server::migrate(tx).await
}
```

```rust title="src/http/handlers/account.rs"
// POST /api/laranative/push-tokens, behind Authenticate::via::<DeviceTokens>()
pub async fn push_token(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    laranative::push::server::keep_token_from(&request, user.id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
```

Then send to a user's phones:

```rust
use laranative::push::server::{self, Message};

let message = Message::new("Task shared", "Buy milk").data("task", &task.uuid).badge(1);
server::send(user.id, &message).await?;
```

Or as a notification, through Laravel's notifications, queued or not: implement `Receives<Push>` for your user, with their ID as the route, and give the notification a `#[via(Push)]` method that returns a `Message`.

A token Firebase or APNs says is no longer the phone's (the app was removed, say) is forgotten as it says so. The services' keys are your server's settings:

```ini title=".env"
FIREBASE_CREDENTIALS=storage/firebase.json   # the service account key, from the Firebase console
APNS_KEY=storage/AuthKey_ABC123.p8           # an APNs key, from Apple's developer site
APNS_KEY_ID=ABC123
APNS_TEAM_ID=TEAM456789
APNS_TOPIC=com.example.notes                 # the app's ID: NATIVE_APP_ID, if it isn't set
APNS_SANDBOX=false                           # true for builds from Xcode or laranative run ios
```

Keep the keys out of Git. In Laravel Go, the same is `laranative.com/go/push`: `ShareToken`, `KeepTokenFrom`, `Send`, `Migrate`, and `push.Channel()` for `laravel.Options.NotificationChannels`.

A push token belongs to the session the phone shared it in. When the phone signs out, revoking its token forgets that push token too, so it gets no more of that person's notifications: automatically in Laravel Rust, and in Laravel Go by calling `push.ForgetTokensFrom(r)` in the sign-out route, beside `account.RevokeToken(r)`.

## When a push arrives

- **With the app open**, a push shows as a notification, and the app's listeners get `push::RECEIVED`. `push::received(&event)` reads its `title`, `body` and `data`.
- **With the app in the background, or closed**, the phone shows it. Tapping it opens the app and sends `notifications::TAPPED`, with the push's data.

```rust
if let Some(push) = laranative::push::received(&event) {
    // push.title, push.body, push.data: what the server sent with it
}
```

LaraNative Dev can't receive your app's pushes, as they're addressed to your app: try push in a build of your own.

## In Laravel Go

Notifications and push are both in `laranative.com/go/notifications`: `NewNotification(id, title).Body(..).After(..).Extra(..).Show(ctx)`, or with `.Daily(hour, minute)` or `.Weekly(time.Tuesday, hour, minute)` for one that comes round again, `Cancel`, `Pending`, `IsPermitted`, `RequestPermission`, `SetBadge`, `RegisterForPush`, `CanPush` and `UnregisterForPush`, with `TapOf(event)` and `PushOf(event)` to read their events.
