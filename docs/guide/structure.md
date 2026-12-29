# Directory structure

A LaraNative app is a Laravel app with its phone app beside it, in `native/`. This page says what's where, in the app and on the phone.

## The Laravel app

A Laravel Rust app keeps the skeleton's layout. These are the parts a LaraNative app uses most:

| Path | What it holds |
| --- | --- |
| `src/routes/web.rs` | The routes your screens visit and submit to |
| `src/http/handlers/` | Handlers, which answer with screens, redirects or pages. The first screen is `welcome.rs` |
| `resources/views/` | Screens' templates, and pages' views. The phone app carries them |
| `lang/` | Translations, if the app has any: [Languages](languages.md). The phone app carries them |
| `src/listeners/` | Listeners, including those for what the phone reports: [Events](events.md) |
| `src/models/` | Models |
| `database/migrations/` | Migrations, which run on the phone as the app starts |
| `public/` | Files such as images. The phone app carries them |
| `tests/` | Tests, which check screens as Laravel's check pages |
| `src/app.rs` | The app's setup, with LaraNative's service provider |
| `.env` | Settings, the phone app's among them: [App settings](settings.md) |
| `native/` | The phone app |

`Cargo.toml` depends on the `laranative` crate, which is what your code calls.

## The phone app

`laranative install` (or `laranative new`) writes `native/` once. It's part of your app from then on, committed with it.

| Path | What it holds |
| --- | --- |
| `native/src/lib.rs` | The phone app: its name, and how the Laravel app starts |
| `native/src/bin/dev.rs` | The dev server, which `laranative dev` runs |
| `native/Cargo.toml` | The phone app's crates, and the [modules](modules.md) the app includes |
| `native/tauri.conf.json` | The app's ID, name, version and icons, which `laranative` writes from `.env` as it builds, and the [links that open it](links.md) |
| `native/Info.ios.plist` | What iOS asks the owner, for each permission. `laranative plugin add` writes it |
| `native/PrivacyInfo.xcprivacy` | What the iPhone app collects, and why it uses some of iOS's features: [the privacy manifest](building.md#what-apple-checks), which the first iOS build writes |
| `native/icons/` | The app's icons |
| `native/gen/android/`, `native/gen/apple/` | The Android project and the Xcode project, made as the app first builds |

`native/src/lib.rs` says how the app opens:

```rust title="native/src/lib.rs"
laranative_runtime::app! {
    name: "Gallery",
    framework: app::configure(),
    start: "/",
    native_only: true,
}
```

- `framework` starts the Laravel app: Laravel Rust's `app::configure()`.
- `start: "/"` opens the app on its native screens, at that route.
- `native_only: true` lets `laranative run android --native-only` build it with no WebView, carrying its views and `public`'s files, but not the frontend's build.

An app made with `--vue` or `--react` has neither `start` nor `native_only`, and opens on its first page.

## On the phone

The phone app keeps the Laravel app's files in its own data:

| Where | What |
| --- | --- |
| `laravel/` | `public/`, `resources/views/` and `lang/`, installed only when they change. This is `APP_BASE_PATH` |
| `storage/app/database.sqlite` | The app's database: [The app's database](database.md) |
| `storage/app.key` | Its `APP_KEY`, made on its first launch |
| `storage/logs/crash.log` | What a crash left, for the next start to report |

## A Laravel Go app

A Laravel Go app keeps Laravel Go's layout, with the same `native/` beside it:

| Path | What it holds |
| --- | --- |
| `routes/web.go`, `routes/api.go` | Routes |
| `handlers/` | Handlers. The first screen is `handlers/welcome/welcome.go` |
| `listeners/listeners.go` | Listeners |
| `database/migrations/` | Migrations |
| `phone/main.go` | The phone build: the app as a library that the phone app loads |
| `native/` | The phone app, as above |

[LaraNative for Go](go.md) says more.
