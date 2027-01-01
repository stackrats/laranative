# Changelog

What's changed in each release. LaraNative follows semantic versioning; while it's at 0.x, a minor
version (0.2) can change how apps are written, and says how to update in its notes.

## 0.4.3

Update the `laranative` command and run `cargo update` in your app (in its `native/` folder for a
Laravel Go app), then build it again. Nothing in the app needs changing.

- **Fixed: an Android app with a web view went blank** when Android restarted its activity, as it does
  for a new font size, display size or wallpaper colour. It shows what it did before, with its native
  screens where they were. Apps with no web view (`--native-only`) weren't affected.
- **Fixed: `center` and `end` text stayed at the start of the line on Android** when it was shorter than
  the line. It's where iPhones have it now.
- **LaraNative Dev opens a demo**: **Try the demo** shows a small Laravel app on LaraNative's own server,
  for a phone with no `laranative dev` to connect to. It takes LaraNative Dev 0.1.6.
- **Fixed: the scanner could answer with the wrong number** for a barcode far off or at an angle. A plain
  barcode, such as a book's, now has to read the same three times running, and Android looks at a
  sharper picture. QR codes correct themselves, so they're read as soon as before.
- **A new app tells coding agents more**: that the guide is at laranative.com/llms.txt, as Markdown, and
  how to test forms and screens. Its `.env.example` has the app's name and SQLite, as its `.env` does.
- **`assert_screen`'s `value` takes an empty input**: `.value("title", "")`.

## 0.4.2

- **iPhones work over USB**, as Android phones do. Plugged into a Mac, or a Linux or Windows computer
  with Apple's USB service, LaraNative Dev uses the cable when the Wi-Fi doesn't reach the computer.
  It takes LaraNative Dev 0.1.5. See [the guide](docs/guide/dev-mode.md#over-usb).
- **The dev console lists the iPhones plugged in**, and whether they use the cable.
- **Fixed: the dev console called every phone "A phone"**, not by its name. It takes LaraNative Dev
  0.1.5 too.
- **Buttons and icons on the accent colour are white on iPhone**, as iOS's own are and as on Android.
  They were black on all but the darkest accents. On a light accent they stay black.
- **Fixed: LaraNative Dev's "Reconnecting" banner covered the screen's title on iPhone.**
- **Fixed: LaraNative Dev's recent list left out the app just closed**, until LaraNative Dev was
  opened again.
- **LaraNative Dev's permission messages on iPhone** say what each one is for, with an example.

## 0.4.1

App Store Connect refuses an iPhone app built with 0.4.0 or earlier. Update the `laranative` command, run
`cargo update` in your app and build again, then commit the two files the build writes in `native/`.
Nothing else changes for an app on 0.4.0.

- **Fixed: iPhone apps had no privacy manifest.** LaraNative's never reached the app. An app has its
  own now, `native/PrivacyInfo.xcprivacy`, which the next iOS build writes: add what your app
  collects. See [the guide](docs/guide/building.md#what-apple-checks).
- **Fixed: an iPhone app with no icon of its own had Tauri's**, and not the ones in `native/icons`. So
  did an Android app. It's put right as the Android and Xcode projects are made, so an app you've
  built already keeps Tauri's until it has its own, with `laranative icon`. The stand-in for new apps is
  LaraNative's mark now.
- **Fixed: every iPhone app explains the camera, microphone and calendar**, in
  `native/Info.ios.plist`, as Apple wants of any app with code that can ask for them, whether it does
  or not. A plugin's words, or yours, take their place.
- **An iPhone app's icons have no alpha channel**, which App Store Connect turns down.
- **Fixed: two texts in a row were far apart on iPhone**, each at the start of an equal share of the
  row. Each has the width of its words now, as on Android. A spacer between them still pushes the
  second to the end.
- **LaraNative Dev for iPhone uses Apple's public setting** to let the dev console look at its pages,
  and explains the calendar.

## 0.4.0

LaraNative is built for Laravel Rust 0.7 and Laravel Go 0.7. Update an app's `laravel-rust` (or
`go.laravel.com`) to 0.7 with LaraNative, following Laravel's upgrade guide
([Rust](https://laravel.com/rust/docs/upgrading), [Go](https://laravel.com/go/docs/upgrading)).
What's likeliest to matter to a phone app: in Laravel Rust, a `config::app::App` your code writes out
in full has a new field, `asset_url`; and in Laravel Go, two `numeric.Decimal`s are compared with
`Equal`, not `==`. `laranative new` starts from Laravel's 0.7 skeletons.

- **Translations on the phone.** A Laravel Rust app carries its `lang/` folder, so its screens speak
  the languages the website does. It carried none before, and showed the text untranslated. The app has
  `APP_LOCALE` and `APP_FALLBACK_LOCALE` from `.env` too, in Laravel Go as well. There's nothing to
  turn on: update LaraNative and build again. See [the guide](docs/guide/languages.md).
- **Updates over the air bring translations**, to releases built from now on. Phones on a release built
  with 0.3.0 can't take them: `laranative updates publish` leaves `lang/` out of an update for one of
  those, and says so.
- **Signing in with two-factor authentication.** For a user with Laravel's own turned on,
  `laranative::account::issue_token` no longer gives a phone a token for a password alone: the phone's
  `sign_in` fails with `CodeNeeded`, to ask for the code, and `sign_in_with_code` takes it. The server
  checks it with Laravel's `TwoFactor::verify`, and issues the token with `create_token`. In Laravel
  Go: `ErrCodeNeeded`, `SignInWithCode` and `CreateToken`. Go's `IssueToken` still checks a password
  alone, so a Go server whose users have two-factor authentication on should check the code itself, as
  [the guide](docs/guide/accounts.md#in-laravel-go) shows.
- **`ASSET_URL` stays on the website.** Laravel 0.7 loads the built frontend from it. A phone carries its
  own, so its build and `laranative dev` leave it out.
- **`laranative dev` puts `.env` in the process's environment** before the app starts, as Laravel does
  from 0.7, so libraries that read it from there find it.
- **Laravel Go's native event listeners and background ticks** are background work of Laravel's now:
  `laravel.OnFinish` works in them, a panic is reported as Laravel reports one, a task's `Jitter` is
  kept to, and the time in the background waits for the work they started.
- **Fixed: a new app with `--vue` came with React's `package-lock.json`**, which `npm ci` refuses, as
  the app's own CI runs it.
- **Fixed: `laranative doctor` didn't see an Android platform with a minor version**, such as
  `android-37.0`.
- **Fixed: a phone's name could be cut in the middle of a letter** by Laravel Go's `IssueToken`, past
  120 bytes, which Postgres refuses.
- **Fixed in the guide: `NATIVE_UPDATE`**, the update the app's running, is read with a config section.
  `std::env::var`, as it said, never has it.
- Android libraries: `core-ktx` 1.17, WorkManager 2.10 and Media3 1.10.2, the newest that apps on
  Kotlin 1.9 build with.

## 0.3.0

LaraNative is built for Laravel Rust 0.6 and Laravel Go 0.6. Update an app's `laravel-rust` (or
`go.laravel.com`) to 0.6 with LaraNative, following Laravel's upgrade guide for 0.5 and 0.6
([Rust](https://laravel.com/rust/docs/upgrading), [Go](https://laravel.com/go/docs/upgrading)).
What's likeliest to matter to a phone app: a few models' tables have new names by default (`Feedback`
is `feedback` now, not `feedbacks`), so name the old table on the model if the phones that have your
app have the old one; dispatching a job returns an `Option`; and signing in is held to five attempts
a minute. `laranative new` starts from Laravel's 0.6 skeletons.

- **Updates over the air.** An app can take new web pages (`public/`, with the frontend's build) and
  views from your own web server, without a build from the stores, on Android and iOS alike:
  `laranative updates on https://example.com/updates`, a release, then `laranative updates publish`.
  Each update is signed with your key, is for one build number, and installs the next time the app
  starts. One that doesn't show anything is left, and the phone goes back to what it had. Off unless
  you turn it on: an app without it has none of its code, and builds as before. See
  [the guide](docs/guide/updates.md).
- **Reminders that come round again.** `notification(8, "Write a few lines").daily(20, 30)`, or
  `.weekly(Weekday::Tuesday, 19, 0)`, by the phone's own clock, until it's cancelled.
- **Reminders on Android come closer to their time:** within ten minutes while the phone's in use, where
  Android could take up to an hour. They're also set again as the app starts, after a force stop
  dropped them.
- **Following the phone as it moves.** `geolocation::watch()` sends `geolocation::MOVED` while the
  app's open, as often as you say, and needs no background location permission.
- **Leaving the app and coming back.** `system::PAUSED` and `system::RESUMED`, which says how long the
  owner was away: to save a draft, ask who it is again, or fetch what's new.
- **A privacy screen.** `system::privacy_screen(true)` keeps the app out of screenshots, recordings and
  the list of recent apps on Android, and covers it in the list of recent apps on iOS.
- **Opening a file.** `file::open(path)` shows a PDF, or any file of the app's, in the phone's viewer.
- **The torch.** `device::flashlight(true)`. All six are in Laravel Go too, and in dev mode
  they need LaraNative Dev 0.1.4.
- **LaraNative Dev puts the phone back** as you leave a preview: the torch, the privacy screen, the
  screen held upright or awake, following the phone, and audio all stop with it.
- **A file the owner picked can be shared** with `share::file`, on both platforms.
- **Fixed: in dev mode, a file by its path from the app's base path** (`config().app.base_path`) couldn't be
  shared, as that's `.` on your computer: the phone was asked for one of its own.
- **Fixed: the keyboard left a gap above it on Android**, as tall as the tab bar, on screens that have
  one.
- **Fixed: a screen could miss an event it reloads on**, if the event came while the screen waited for
  the answer to a tap: turn on following in a form, say, and the phone's first position never showed.
  It loads again once it has its answer now, and so does the screen the tap led to.
- **Fixed: HTTPS from an app's Rust on Android.** Every call to an `https://` server with
  `laravel::http::client`, and so signing in and syncing tables with one, panicked with "Expect
  rustls-platform-verifier to be initialized". Android's own certificates are checked now, in the app
  and in its background work, with nothing to add to an app: update LaraNative and build it again. If
  the build then warns that `Cargo.lock` has another version of `rustls-platform-verifier`, run the
  `cargo update` it gives.
- **Fixed: Laravel Go apps build for phones again.** Since 0.1.1, LaraNative for Go's SQLite driver for
  phones didn't compile, so no Laravel Go app built for Android or iOS. It also tells Laravel when a
  commit that failed certainly didn't happen now, as Laravel's own driver does.
- **Fixed: new apps build for Android with Tauri's CLI 2.12 and later.** Those give an app's Android
  project Kotlin 2.2 and the Android Gradle Plugin 9, where LaraNative's screens didn't compile
  ("requires Kotlin version 1.9.25"), and a release build would have closed as it opened. Android
  projects made with an older CLI build as they did, and needn't be made again. If your own plugin's
  `build.gradle.kts` sets `kotlinOptions`, change it to `kotlin { compilerOptions { jvmTarget = ... } }`,
  as the battery-saver example does: Kotlin 2.2 calls the old form an error.

## 0.2.0

**Update both sides of a phone preview.** LaraNative Dev 0.1.3 and CLI 0.2.0 use TLS 1.3
over Wi-Fi and USB. The phone verifies the project key from the pairing code before sending
data. Restart `laranative dev` and scan a new code. Older pairing codes no longer work.
Each project keeps its key outside the source tree and reuses it across restarts.

LaraNative is built for Laravel Rust 0.4 and Laravel Go 0.4, which change how apps are written.
Update an app's `laravel-rust` (or `go.laravel.com`) to 0.4 with LaraNative, following Laravel's
upgrade guide for each version on the way ([Rust](https://laravel.com/rust/docs/upgrading),
[Go](https://laravel.com/go/docs/upgrading)). For an app with LaraNative, that's also:

- **Laravel Rust:** `migrate` functions, LaraNative's included, take `&mut Transaction<'_>` (was
  `AnyTransaction`). A `RequestGuard`, such as the one an app writes for `laranative::account`'s
  device tokens, takes `request: &mut Request`.
- **Laravel Go:** the app's `User` implements `auth.Authenticatable` (`AuthIdentifier`,
  `AuthPassword`, `AuthRememberToken`), as `laravel new --go` now writes it.
- **A form's expired session** is still "The page expired" on the phone. Laravel answers it with a
  `403` and `X-CSRF-Error: token-mismatch` now, rather than a `419`; a tap on a native screen tells
  the phone it as before, and the dev console flags it from the header.
- `laranative new` starts from Laravel Rust's 0.4 skeleton, and `laranative new --go` from Laravel
  Go's: the starter kit and the examples follow them, without the fallback workarounds that 0.3
  made unnecessary, and with the skeletons' guidance for coding agents, its upgrade skill included.
- Transactions on the phone's SQLite take the write lock as they begin, in Laravel Rust as they did
  in LaraNative for Go, so two writers wait in turn rather than fail.

## 0.1.1

Production hardening, Play Billing 8.0.0, StoreKit 2 updates, Go FFI safety, and store-readiness fixes:

- **Android & iOS bridges / plugins:**
  - Keep `BackgroundRust` and `**.Rust` JNI entrypoints in `tauri-plugin-laranative`'s R8/ProGuard consumer rules for minified release builds.
  - Upgrade Android `purchases` to Google Play Billing 8.0.0 with auto-service reconnection, `BillingResponseCode.OK` checks, safe offer-token selection, and out-of-band purchase events; observe StoreKit 2 `Transaction.updates` and tighten `Purchases.Finish` on iOS.
  - Remove `SCHEDULE_EXACT_ALARM` from `notifications` (Play Store policy), add `BOOT_COMPLETED` reminder rescheduling, and add Apple `PrivacyInfo.xcprivacy` manifests.
  - Harden `apps/dev-app` for store submission: add Privacy Policy link, remove `NSAllowsArbitraryLoads`, set `ITSAppUsesNonExemptEncryption = false`, disable Android Auto Backup, and remove unused `LEANBACK_LAUNCHER`.
  - Buffer pre-listen native events (including background FCM token refreshes), guard Android 14+ foreground services, cap remote image downloads, restrict external intent URL schemes, and fix lifecycle/threading bugs in `scanner`, `maps`, `video`, `audio`, `microphone`, `geolocation`, `dialogs`, and `biometrics`.
- **Security & runtime reliability:**
  - Block unsafe URL schemes and class attribute injection in browser screen previews; reject control characters in connect tokens and cleartext file uploads on `https://` URLs; fix `LibraryApp` null-pointer and `dlclose` lifetime safety; cap sync timestamps/batches/queries; validate APNs device tokens and continue push delivery on per-device failures; tighten dev-server origin checks, timeouts, and atomic `0600` secret files; fix Xcode paths with spaces in `laranative-build`.
- **LaraNative for Go & C ABI:**
  - Add panic recovery, NULL checks, and length bounds across all CGO exports and background goroutines; fix duplicate-answer deadlocks, startup-failure hangs, and stream error framing; propagate JSON unmarshal errors across SDK packages; validate APNs P-256 keys; preserve patch versions (`v0.1.1`) in generated `go.mod` files.
- **Packaging & CI:**
  - Fix Windows `jq` CRLF in the Release workflow, compile every plugin's Kotlin and Swift in CI, add explicit `exclude` lists to `tauri-plugin-laranative` and `laranative-runtime`, and unify workspace crate versions.

## 0.1.0

The first release.

### Native screens

- Routes answer with screens that the phone draws with Jetpack Compose on Android and SwiftUI on
  iOS. Write them as builders, in Rust or Go, or as templates in `resources/views`, with loops,
  conditions, layouts and includes: MiniJinja in Rust, Go's templates in Go. All three produce the same screen JSON, which the conformance
  suite checks.
- Lists, sections, items, grids, cards, images, Markdown text, maps and video.
- Navigation: a tab bar whose tabs keep their own screens, sheets with stacks of their own, push,
  replace and back, and placeholders while a screen loads.
- Search, lists that load more as they scroll, pull to refresh, swipe actions and menus.
- Forms with every kind of field, validation errors, and `old()` input. Prompts, confirmations,
  and messages with an action, such as Undo.
- LaraNative's own words (default buttons, what the screen reader says for its controls, its
  messages) in the phone's language: English, Spanish, French, German, Portuguese (Brazil),
  Italian, Dutch, Japanese, Simplified Chinese, Korean and Arabic, which an app can change or add
  to. In Arabic the screens are mirrored, right to left. Taps on native screens send the phone's
  languages as `Accept-Language`, so an app translates its own screens as it would a website.

### Native features

- Built into every app: dialogs, the device's details, audio, the microphone, the camera and photo
  library, sharing, picking contacts, adding calendar events, files and file picking, the browser,
  the clipboard, the network's status, secure storage, keeping the screen on, the screen's
  orientation, and background work.
- Plugins, added with `laranative plugin add` and only in apps that use them: the QR and barcode
  scanner, biometrics, location, maps, video, store reviews, in-app purchases, saving to Photos,
  haptics, notifications and badges, and push.
- Anyone can write a plugin the same way: a crate with a manifest (`laranative-plugin.toml`), an
  Android library and a Swift package, which `laranative plugin add` takes from a folder or from
  crates.io, and `laranative plugin remove` takes out again. `examples/plugins/battery-saver` is
  one, with a Rust API and a Go API.
- Adding or removing plugins changes every file it needs to, or none: it works everything out
  first, a crate from crates.io included, and writes the files together, so a plugin that isn't
  one, or a project it can't change, leaves the app as it was. Removing a plugin takes away what
  came only with it, such as the notifications push brought, and removing push takes LaraNative's
  Firebase wiring out of the Android build, while the app keeps its `google-services.json`.
- Each function, event and part of native screens has one owner. `laranative plugin add` refuses
  a plugin that claims one of LaraNative's or another plugin's, and the registries on both phones
  keep the first, LaraNative's own and then plugins in order of their names, and log both owners.
  Installing a plugin trusts its build script and native code: `SECURITY.md` says what that means.
- On iOS, each plugin's Swift package builds from a copy in the build's own output, so a plugin's
  folder can be read-only, or in Cargo's shared cache, and two builds don't write over each other.
- Every native call goes through the one registry, the system's pickers and screens too, and
  answers when it's done. The scanner plugin ends a scan by itself, and the push plugin says when
  the app has no Firebase project, before asking to show notifications.
- Adding to the calendar says what became of the event: saved or cancelled on iOS, and opened on
  Android, whose calendars don't say whether it was saved. It used to say `true` for all three.

### Data

- Each app has its own SQLite database, with Laravel's migrations, models and queries.
- `laranative::account` signs a phone in to your server and keeps the token in its Keychain or
  Keystore. The server keeps only each token's hash.
- `laranative::tables` keeps tables in step with your server's MySQL or Postgres: row by row, the
  newer edit wins, even when the phone's clock is wrong, and it syncs by itself when the phone
  comes back online.
  - The server checks and writes a phone's row in one statement, so two phones sending the same
    row at once leave the newer edit; the phone keeps what comes the same way.
  - The server answers in pages, 500 rows each unless `Table::page_size` (in Go, `PageSize`) says
    otherwise, in the order of `synced_at` and `uuid`. The phone asks until it has them all, and an
    interrupted sync starts again where it stopped. The phone finds its own changes with the index
    on `updated_at`, which a synced table's migration adds (`table.index("updated_at")`).
  - The exchange's second version adds `after` and `more`. A phone of the first version sends no
    `after` and gets every row at once, as before; a server of the first ignores it, and the phone
    takes its answer as the last page.
- A table kept in step is the signed-in account's. Signing out, or in as someone else or to
  another server, forgets it (its rows, where it's up to, what was waiting, its watching, and a
  sync in flight), so nothing of one account's reaches the next. Edits waiting to go have a last
  try at the server first; what still can't go is dropped. `tables::forget` (in Go, `Forget`) does
  the same for one table. `Account` keeps the email it signed in with.
- `laranative::push::server` sends push notifications from your server, to Android phones through
  Firebase and to iPhones through APNs. It keeps each user's phones' tokens, forgets the ones the
  services say are gone, and works as a Laravel notification channel. In Go, it's `push`.
  - Each push token is kept with the sign-in it was shared with, and forgotten as that signs out:
    `account::revoke_token` does it with the `push-server` feature, as
    `push::server::forget_tokens_from` does; in Go, the sign-out route calls
    `push.ForgetTokensFrom`. The phone unregisters from push as it signs out. `migrate` adds the
    new `session` column to a table an earlier version made.

### Tools

- `laranative new`, `dev`, `run android|ios` (with `--native-only` and `--watch`), `plugin add`
  and `doctor`.
- `laranative new --starter`, a starter kit to build on, in Laravel Rust or Laravel Go (`--go`): Tasks
  and Account tabs on native screens, signing in to the app's own server, tasks kept in step with
  it, and tests of each.
- `NATIVE_*` settings in `.env` are built into the phone app, as its own settings, such as
  `NATIVE_SERVER_URL`: nothing else in `.env` goes with it.
- `laranative build android` and `build ios` for the stores, `icon` for every size of the app's
  icon from one image, `version` to move the version and build number on, and a splash screen
  colour in `.env`.
- The dev console, which shows your app's screens, logs and requests, and mirrors an Android phone's
  screen, or on a Mac an iOS simulator's, view only.
- LaraNative Dev, an app for your phone that previews your app while you work on it, over Wi-Fi or
  USB.

### Laravel Go

- LaraNative for Go, at `laranative.com/go`: screen builders and templates, native features, `account` and
  `tables`, with the same names and screen JSON as the Rust crate.
