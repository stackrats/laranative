# LaraNative development guide

## First-time setup on Android

Use a LaraNative checkout with Rust 1.99 or later via rustup, Node.js with npm, Tauri CLI v2, and the Android
SDK, NDK, and JDK. Android Studio includes a JDK. [Tauri toolchain setup](https://v2.tauri.app/start/prerequisites/)

Run these commands from the checkout root.

```sh
cargo install --locked --path apps/cli
cd examples/quest
npm ci
cargo run --locked -p quest -- key:generate
laranative dev --build-client
```

The first run downloads dependencies and builds the app. `key:generate` creates the local
`.env` from the example, and Quest creates and migrates its SQLite database when it starts.
If the toolchain needs setup, run `laranative doctor` for the missing pieces.

The CLI and phone need matching preview support. CLI 0.4.3 pairs with LaraNative Dev 0.1.5 or later.
Install [LaraNative Dev from Google Play](https://play.google.com/store/apps/details?id=com.laranative.dev)
or use your own APK. For the latter, **Get the app** offers an HTTP download over the local
network. Only install a build you trust. The Play build and a local debug-signed APK use
different signing keys. Use a separate test device or emulator for local builds.

In LaraNative Dev, scan **Connect** and verify the computer's address. Restart `laranative dev`
and scan a new code after upgrading from CLI 0.1.x. [Troubleshooting](guide/dev-mode.md#troubleshooting)

## iPhone simulator, USB, or Mast

- **iPhone simulator** uses the same Quest setup with `laranative dev` as the last command.
  On a Mac with Xcode and Tauri's iOS tools, run `cargo tauri ios dev` from `apps/dev-app/native`
  with the simulator selected. Pass the console's complete QR link
  to `xcrun simctl openurl booted` and tap **Open** if iOS asks.
- **USB** needs no Wi-Fi. A scanned QR code tries the Wi-Fi first. When the laptop doesn't answer
  there (another network, a guest Wi-Fi that keeps devices apart, or Nearby devices denied),
  LaraNative Dev tries USB by itself. The phone verifies the same project key over TLS 1.3 on
  both routes before sending credentials. USB traffic reaches a separate listener that always
  refuses console access.
  - **Android**: `laranative dev` gives every device `adb` sees the dev server's port on its own
    loopback (`adb reverse`), so a phone plugged in with USB debugging on reaches the laptop
    through the cable. **Devices → Open in LaraNative Dev** in the console opens the app through
    it.
  - **iPhone**: Apple's USB service, `usbmuxd`, only connects the laptop to a port on the phone.
    So LaraNative Dev waits on the dev server's port on its own loopback, and `laranative dev`
    keeps six connections open to it (`crates/laranative-engine/src/dev/iphones.rs`), each leading
    to the USB listener once the phone starts TLS on it
    (`apps/dev-app/native/src/transport.rs`). iOS can close an app's listening sockets in the
    background, so both of the phone's are opened again when it's back.
  - **The iPhone's cable without an iPhone**: LaraNative Dev waits for the laptop on a simulator
    too when it's launched with `SIMCTL_CHILD_LARANATIVE_DEV_CABLE=1`, and `laranative dev` looks
    for `usbmuxd` at `USBMUXD_SOCKET_ADDRESS` (`UNIX:/path` or `host:port`). A stand-in there that
    lists one phone and connects its ports to the simulator's Mac does the rest.
- **Mast** imports the **Preview Quest on phone** command when you add the
  `examples/quest` folder. Start it after the Android setup above, then open the dev console
  URL from the command output.



## Getting started

```sh
cargo install --locked --path apps/cli # the `laranative` command from this checkout (or `cargo install --locked laranative-cli`)

laranative new my-app --identifier com.example.myapp   # the official skeleton, on SQLite, with LaraNative installed, starting on a native screen
laranative new my-app --starter --identifier com.example.myapp   # ...with the starter kit: Tasks and Account tabs, synced with the app's server
laranative new my-app --vue --identifier com.example.myapp   # ...with web pages too: Inertia and Vue, in the WebView (--react: React)
laranative new my-app --go --identifier com.example.myapp   # a Laravel Go app, from Laravel's CLI, the same way (--starter too)
cd my-app                              # (or, in an existing Laravel Rust app: laranative install --identifier …)
laranative doctor                      # Rust, Node, Tauri CLI, JDK, Android SDK/NDK, devices: what's missing and how to fix it
laranative run android                 # builds the app (and its web pages, if it has any) for the connected phone or emulator, installs it, opens it
laranative run android --native-only   # ...with no WebView at all: an app on native screens alone
laranative run android --watch         # ...then sends each change as you save: views and web files in seconds
laranative run ios                     # on a Mac with Xcode: builds for the iPhone simulator (or --device ID), installs, opens
laranative dev                         # serves the app for LaraNative Dev, restarts on changes, opens the dev console:
                                       # its builds and errors, requests, native calls, the phone's console,
                                       # and the phones and emulators to run it on, preview and inspect

laranative dev --build-client          # build the matching ARM64 client and serve its install QR
laranative run android --native-only  # install a build without a WebView from an app supporting this feature
laranative build android --native-only # produce release APK and AAB from the same build mode

laranative logs android                # the app's log on the phone: its logs, its webview's console, crashes; follows restarts

laranative links add https://example.com   # links to the app's website open the app (App Links, Universal Links): docs/guide/links.md

laranative updates on https://example.com/updates # releases look there for new web pages and views: docs/guide/updates.md
laranative updates publish             # builds the frontend and signs an update, in native/updates, for the web server

laranative icon icon.png --background "#1b1b18" # the app's icon, every size, from one square image
laranative version patch               # 1.2.0 becomes 1.2.1 in .env, and the build number goes up with it

laranative signing android             # once: creates the upload key in ~/.laranative/keys/<app id>/ (back it up)
laranative build android --require-signing # a release APK and Play app bundle, with a signing check before compilation
laranative build ios                   # on a Mac: an IPA for the App Store and TestFlight, signed by your team
```

`new` writes a `.env` that runs on SQLite with a fresh `APP_KEY`, so the app needs no database
server on the laptop either, and pins Rust 1.99 when the default toolchain is older but 1.99 is
installed. `build android` builds for arm64 phones; `--target` replaces that, so list every one
you want: `--target aarch64 --target armv7`.

`doctor` and `run` find the Android SDK, NDK and a JDK (Android Studio's bundled one counts)
where they're usually installed, so `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME` don't need to be
set. With more than one device connected, `run android --device <serial>` picks one.
`--verbose` shows everything Cargo and Gradle print; otherwise the last lines are shown if a
build fails.

### The starter kit

`laranative new my-app --starter` makes an app that's ready to build on, on native screens, with
a tab bar on every screen and two tabs. `--go --starter` makes the same app in Laravel Go.

- **Tasks**: the phone's tasks, in its own SQLite, offline too. Tap + to add one, tap one to tick it
  done, and swipe it away to delete it. Once the phone's signed in, they're kept in step with the
  server (`laranative::tables`, in Go `tables`): as they change, as the screen opens, and as the
  phone comes back online. Each phone the person signs in on has them.
- **Account**: signing in to the app's server with an email and password
  (`laranative::account`, in Go `account`), with errors under the fields, then who's signed in and
  a Sign out button. With the push plugin, the phone's push token goes to the server once it's
  signed in. Signing out forgets the phone's tasks and its push token, on the phone and the
  server, so whoever signs in next sees none of them and gets none of their pushes; tasks made
  offline have a last try at the server first.

The server is the same app, deployed: the routes phones sign in to and sync with, LaraNative's
tables' migration, MySQL beside Postgres, and sending push notifications. In Laravel Rust, the
server's parts are a `server` feature, on by default, which the phone app leaves out.

| Laravel Rust | Laravel Go | What |
| --- | --- | --- |
| `resources/views/layouts/app.html` | The same | The tab bar, which every screen extends |
| `resources/views/tasks.html`, `account.html` | The same, as Go templates | The two tabs' screens |
| `src/http/handlers/tasks.rs`, `account.rs` | `handlers/tasks`, `handlers/account` | The phone's side: the screens, and what their taps do |
| `src/http/handlers/api.rs` | `handlers/api` | The server's side: tokens, the tasks' sync, push tokens |
| `src/models/task.rs`, `database/migrations/` | `models/task.go`, `database/migrations/` | The synced `tasks` table, and LaraNative's tables |
| `src/config/native.rs` | `services/services.go` | Where the server is: `NATIVE_SERVER_URL`, built into the phone app |
| `tests/screens.rs`, `phone.rs`, `server.rs` | `tests/feature/screens_test.go`, `server_test.go`, `tests/phone/phone_test.go` | The screens, signing in and out on a phone as two people in turn, and two phones syncing |

The phone signs in to `NATIVE_SERVER_URL` in `.env`, where the app is deployed. The phone app has
no `.env`, so `laranative-build` builds `.env`'s `NATIVE_*` settings in as the app's built. It
starts as `APP_URL`, the server on your computer, which the Android emulator reaches at `10.0.2.2`.
On a physical phone, set `NATIVE_SERVER_URL` to your test server's HTTPS address. Requests to
that API travel separately from the encrypted preview. Use test accounts and test data for local
development.

```sh
cargo run -- migrate:fresh --seed      # the server's database, with test@example.com, password `password`
cargo run                              # the server, at APP_URL (http://127.0.0.1:8000)
laranative run android --native-only   # the phone app, in another terminal: sign in on its Account tab
```

LaraNative Dev keeps the app's data in `storage/app/database.sqlite`, which the kit's `.env` gives
`cargo run` too. To sign in from LaraNative Dev to a server on the same computer, give the server a
database of its own (`DATABASE_URL=sqlite://storage/app/server.sqlite?mode=rwc cargo run`), as
signing out forgets the phone's whole `tasks` table.

A Laravel Go app's server needs a Postgres or MySQL database. Give it `DATABASE_URL` as you run
it, rather than in `.env`, where `laranative dev` would use it too in place of the phone's SQLite:

```sh
DATABASE_URL=postgres://postgres@127.0.0.1/laravel go run . migrate:fresh --seed
DATABASE_URL=postgres://postgres@127.0.0.1/laravel go run . serve
laranative run android --native-only
```

`cargo test` runs the kit's tests: its screens, as `laranative::testing` checks them; signing in on
a phone, with a fake phone and server, and out again with a task waiting offline, and then in as
someone else, who gets none of the first person's tasks; and the server keeping two phones' tasks
in step, and forgetting a phone's push token as it signs out. In Go,
it's `go test ./...`, with `DATABASE_URL` set, as Laravel Go's tests need a database: the screens
are checked against the screens the builders make, and the fake phone has a package of its own,
as a bridge, once installed, is the test binary's.

### Quick runs on a phone

`laranative run android` installs only what changed. Measured on an example app using nearly every
native feature, on the emulator:

| What changed | How it reaches the phone | Time |
| --- | --- | --- |
| Nothing | No build to speak of, no install: the app restarts | about 8 s |
| A view, a translation, or a file in `public/` (`--watch`) | Sent as a file into the app's Laravel directory; the app restarts | about 2.5 s |
| The frontend's sources (`--watch`) | The frontend built, the files it changed sent; the app restarts | about 5 s |
| The app's Rust | The app built and installed | about 19 s |

What makes it so, in every app's `native/` folder:

- `.cargo/config.toml` optimizes the libraries an app uses, Laravel Rust and Tauri among them,
  in its debug builds for phones, while the app's own code isn't, so it still compiles quickly:
  an example app's library went from 137 MB to 88 MB, and its APK from 298 MB to 161 MB. The first
  build after that compiles every library once more.
- `capabilities/` is watched by Tauri's build, and while it's missing Cargo relinks the app's
  library on every build, twice. `laranative run` adds either to an app made before they were.
- A debug run builds the frontend only when something it's built from changed: a build rewrites
  `public/build`, which the app's library embeds.

The app's Rust can't reach the phone without an install. Tauri loads the library from
generated Kotlin it rewrites as it builds, and Android finds a native method in the installed
library before any other copy, so a library sent on its own wouldn't run. For changes in
seconds, Rust included, `laranative dev` with LaraNative Dev builds on the laptop instead.

## The ecosystem

| | Owner | What it is |
| --- | --- | --- |
| **Laravel Rust** | Laravel (upstream) | The framework. LaraNative 0.x tracks Laravel Rust 0.x. |
| **LaraNative** (this repository) | Open source, MIT | The runtime, the API apps call, the dev server and LaraNative Dev app, plugins. |
| **BuildBridge** | Separate product | Builds, signs and ships the iOS and Android apps from Linux. The recommended release path. |

## Layout

| Path | What |
| --- | --- |
| `crates/laranative` | **What your app depends on.** `laranative::dialog::toast(..)`, `laranative::dialog::alert(..).show()`, `laranative::device::info()`, `laranative::call("Any.Function", params)`, and the `NativeEvent` your listeners receive. Every call returns `Error::Unavailable` outside a native app, so the same app still deploys to a server. |
| `crates/laranative-runtime` | Runs the app inside the phone app. `NativeApp::start` prepares the app's files and starts it with its framework (`backend::Framework`: Laravel Rust's `ApplicationBuilder`, which sets its environment, key and database, runs migrations, and boots it); `NativeApp::handle` sends a webview request through the browser to the app. Everything but `laravel_rust.rs` is the same for any framework: see [`backends.md`](backends.md). `tauri` feature: serves it through a Tauri URI scheme and connects the native bridge. `dev` feature: the app's dev server for LaraNative Dev, which `laranative dev` runs behind its own. |
| `crates/tauri-plugin-laranative` | The native bridge, a Tauri mobile plugin. Its Kotlin and Swift run the phone's features by name, from one registry with the plugins', and stream their events back to Rust. `ios-api` is the plugin interface's Swift package, `LaraNative`; on Android it's the bridge's `NativePlugin`. |
| `plugins/` | **LaraNative's own plugins**, a crate each (`laranative-plugin-scanner`...): its manifest, Android library and Swift package. See "Writing a plugin". |
| `examples/plugins/battery-saver` | A plugin of someone else's, as an example: Kotlin, Swift, a Rust API and a Go API. Gallery includes it. |
| `crates/laranative-dev-protocol` | The messages between the dev server and LaraNative Dev, and the connect link the QR code holds: `https://laranative.com/connect#url=…&token=…&key=…`, its details in the fragment, which browsers never send to the server; or `laranative-dev://connect?url=…&token=…&key=…` in the app's own scheme. |
| `crates/laranative-engine` | **Everything the tooling does, as a library any client can drive**: `doctor`, `toolchain` (finds the SDK, NDK, JDK and devices), `project` (recognises a Laravel Rust app and its workspace), `new` (the skeleton, on SQLite, installed), `install` (writes `native/` from its `templates/native`, edits `Cargo.toml`), `frontend`, `android` (generate, debug and release builds, install, launch), `signing` (upload key, Gradle signing), `dev` (owns the port phones use and runs the app behind it, restarting it on changes; serves the dev console, LaraNative Dev's APK, and the device tools: `adb` devices and their webviews, live preview, Chrome's DevTools, the phone's console, and on a Mac the iOS simulators' screens). Jobs report progress as `Event`s and never print. Apps never depend on it. |
| `apps/dev-console` | **The dev console**, which `laranative dev` serves at `/_laranative`: a Laravel Rust app with Vue pages through Inertia. Its built pages are committed, and embedded in `laranative`. See "Seeing what the app is doing". |
| `apps/cli` | **`laranative`**: a thin client of the engine. `new`, `install`, `doctor`, `run android`, `run ios`, `dev`, `icon`, `version`, `signing android`, `build android`, `build ios`, `updates`, `dev-app build [--store]`, `dev-app signing`. |
| `crates/laranative-engine/templates` | What `laranative install` writes into an app's `native/`: `name.tmpl` files have their `{{placeholders}}` filled. |
| `apps/dev-app` | **LaraNative Dev** (`com.laranative.dev`), built with LaraNative, as any app is: its own screens are a Laravel Rust app (the home screen, a template; recent dev servers, a model), and `native/` is its phone shell. Scan a dev server's QR code and the shell runs that app from your laptop in place of its own, with native calls tunnelled back; back from the app's first screen, its own come back. The app asks the shell to connect, and the shell reports how it's going, through `app::connection`; the runtime's `tauri::connect_while` gives its own app the taps only while no laptop's app is showing. Install it once; use it with any project. |
| `examples/notes` | A Laravel Rust app from the official skeleton, switched to SQLite, with a notes page (Inertia + Vue) that uses native features. Laid out as a LaraNative app (below). |
| `go/` | **LaraNative for Go** (`laranative.com/go`): `laranative`, the API a Laravel Go app calls, with `view` for native screens, as builders or as templates in `resources/views`; `laranative/phone`, which builds the app as a library the phone app loads; and `laranative/suite`, the runtime suite's routes. See [`backends.md`](backends.md). |
| `abi/` | **LaraNative's application interface**: `laranative.h`, the C functions an application in any language implements as a library, and `example/minimal.c`, the smallest one. The spec is [`abi.md`](abi.md). |
| `conformance/` | The app API as data (`*.json`), which Laravel Rust writes and Laravel Go is checked against, and the runtime suite's routes ([`runtime.md`](../conformance/runtime.md)), which every framework serves. |
| `examples/hello-go` | A Laravel Go app (`laravel new --go`) running inside an Android app, with a native screen written as a template (`/places`). Under `laranative dev`, a change to its Go is rebuilt by Go alone, in a few seconds, while the app keeps serving. |
| `examples/quest` | **Quest**, the showcase: a checkpoint quest for teams, with Vue pages, a native settings screen, and nearly every native feature (below). |
| `docs/backends.md` | The boundary between the shell and the app's framework: Laravel Rust, and how Laravel Go came in. |
| `docs/abi.md` | The application interface's spec: its functions, memory rules, setup, and how its version changes. |
| `docs/research.md` | What we checked in Laravel Rust, and why. |
| `.research/` | Clones of `laravel/rust` and `laravel/rust-framework` (ignored by Git). |

Planned: a desktop client (a Mast-style control centre over the same engine), iOS through
BuildBridge's engine, and docs at laranative.com.

## A LaraNative app

```
my-app/                    a normal Laravel Rust app, still deployable to a server
  Cargo.toml               + laranative = "0.4"
  .env                     + the phone app's ID and version (NATIVE_APP_ID, NATIVE_APP_VERSION)
  src/app.rs               + LaraNative's service provider: its settings, and the laranative:* commands
  src/…                    handlers call laranative::dialog::alert(..), listeners get NativeEvent
  resources/views/         pages' views, and screens' templates
  native/                  the phone app (committed; written by `laranative install`)
    Cargo.toml             depends on my-app and laranative-runtime; feature `dev` adds the dev server
    src/lib.rs             starts the app in-process and opens its first screen (`start: "/"`)
    src/bin/dev.rs         the dev server: `cargo run -p <app>-native --bin dev --features dev`
    tauri.conf.json        app ID (com.laranative.notes), name, icons
    gen/android/           the Android project Tauri generates (gen/apple/ for iOS)
```

**Its settings are in `.env`**, as the rest of the app's are, and `laranative` writes them into
`native/` as it builds:

| Key | What it is |
| --- | --- |
| `APP_NAME` | The name under the app's icon |
| `NATIVE_APP_ID` | Its ID, reverse-DNS, as `com.example.notes`: the stores make it permanent |
| `NATIVE_APP_VERSION` | Its version, as the stores show it: `1.2.0` |
| `NATIVE_APP_VERSION_CODE` | Its build number, higher for each upload. Without it, the version's: 1.2.3 is 1002003 |
| `NATIVE_*`, any | The app's own settings for the phone, such as `NATIVE_SERVER_URL`: built in, and the phone's Laravel has them (Rust and Go). Nothing else in `.env` goes with the app |
| `NATIVE_SPLASH_BACKGROUND` | The splash screen's colour, as `#1b1b18`: Android 12 and later show the icon on it |
| `NATIVE_SPLASH_BACKGROUND_DARK` | Its colour in dark mode; the other's if it isn't set |
| `NATIVE_ICON_BACKGROUND` | The colour behind the icon on iOS, whose icons can't be see-through: white if it isn't set |

The environment's own variables come first, as Laravel's `env()` has them, so a build can set its
own: `NATIVE_APP_VERSION_CODE=42 laranative build android`. A key that isn't set leaves `native/`
as it is, so `tauri.conf.json` keeps what was last built, and a clone with no `.env` builds as it
did. A new app ID waits until `native/gen` is deleted, as the Android and Xcode projects were made
for the old one; the next build makes them again, with LaraNative's changes. `laranative run`
installs a debug build over one with a higher build number.

**The icon** is one square image, a PNG at 1024 pixels or an SVG, which `laranative icon` keeps
as `native/app-icon.png` (or `.svg`). Each build makes every size Android and iOS want from it
(with Tauri's `icon` command) when it's changed, or when the Android or Xcode project is new.
Without one, the app has the icons in `native/icons`, which are LaraNative's until it changes them:
Tauri puts its own in an Android or Xcode project it makes, so `laranative` copies the app's over
them. The iOS ones are RGB, with no alpha channel, as App Store Connect turns down one that has it.

**The version** moves on with `laranative version major|minor|patch`, or `laranative version 2.0.0`;
`laranative version build` keeps the version and raises the build number, to upload the same
version again. Where `.env` sets the build number, each raises it by one; otherwise it follows the
version. `laranative version` alone shows both.

**An App Store build** comes from `laranative build ios`, on a Mac with Xcode: an IPA signed by
your team (`bundle.iOS.developmentTeam` in `native/tauri.conf.json`, or `APPLE_DEVELOPMENT_TEAM`),
with Xcode's automatic signing, for Transporter or `xcrun altool --upload-app`.

**Its commands are in its console**, as Laravel's are, named after the package as Horizon's and
Reverb's are: LaraNative's service provider, which `laranative install` adds to `src/app.rs`, adds
`laranative:dev`, `laranative:run`, `laranative:build`, `laranative:plugin`, `laranative:links`,
`laranative:updates`, `laranative:signing`, `laranative:logs` and `laranative:doctor`, so they show in
`laravel list`.
`laravel laranative:run android --native-only`, or `cargo run -- laranative:run android
--native-only`, is `laranative run android --native-only`: each passes what it's given to the
`laranative` CLI (from the `PATH`, or `LARANATIVE`), so `laranative:run --help` lists what it
takes. The CLI itself is quicker, as it doesn't build the app first to run the command.

## How a request travels

```
webview  ──laravel://localhost/notes──►  Tauri URI scheme  ──►  NativeApp::handle
                                                                  ├─ cookie jar (the bridge is the browser)
                                                                  ├─ Sec-Fetch-Site for the CSRF check
                                                                  ├─ Host
                                                                  └─ Backend::handle  ──►  Laravel Rust: its router, middleware, handler
```

On Android and Windows the origin is `http://laravel.localhost`; on Linux, macOS and iOS it's
`laravel://localhost`.

## What the runtime does for the app

- **Files.** `public/` (the built frontend) and `resources/views/` are compiled into the app and
  installed into `<app data>/laravel/`, only when they change. That directory is `APP_BASE_PATH`.
  A `--native-only` build carries only the views, for screens' templates.
- **Environment.** No `.env` is read. SQLite in `storage/app/database.sqlite`; database sessions
  (lasting 30 days, as a phone app keeps you signed in), cache and queue; log mail, broadcasting
  and SMS. `Options::env` overrides any of them.
- **Key.** `APP_KEY` is generated on first launch and kept in `storage/app.key`.
- **Migrations** run on every launch (`migrate --force`, in-process), before the app boots.
- **Cookies.** Webviews don't keep cookies from custom-scheme responses reliably, so the runtime
  keeps them and sends them back with each request. It saves them in
  `storage/framework/cookies` too, so a session (a login) outlives the app being closed or stopped
  by the system.
- **The status bar** follows the page: light icons when its `<meta name="color-scheme">` says
  `dark` (or its `theme-color` is dark), dark icons when it says `light`, the system's choice
  otherwise. Android sets the status and navigation bars; iOS the window's interface style.
- **Queued jobs** run in the app's own process: with the database queue and the skeleton's jobs
  table, a background task runs `queue:work --stop-when-empty` whenever jobs are waiting. The same
  happens under `laranative dev`, so there's no worker to start while developing.
- **CSRF.** Requests that name the app's origin, or no origin at all, are marked
  `Sec-Fetch-Site: same-origin`. WebKit's `XMLHttpRequest` to a custom scheme sends neither
  `Origin` nor `Referer`. A request naming another origin fails the check: a `403` with
  `X-CSRF-Error: token-mismatch`, which a tap on a native screen tells the phone as `419`, its
  status for "The page expired", and the dev console flags. The webview is kept on the app's origin
  (`NativeApp::is_app_url`), which is what makes that safe.
- **Redirects.** For Inertia requests the runtime follows same-origin `301`–`303` redirects itself.
  WebKit doesn't follow them for XHR on a custom scheme, and Android can't return them from an
  intercepted request.
- **Request bodies on Android.** Android's WebView never gives native code the body of an
  intercepted request. On Android, `laranative_runtime::tauri::window` injects `body_shim.js`, which
  wraps `fetch` and `XMLHttpRequest`: it sends a same-origin request's body ahead over Tauri IPC
  (`laranative_stash_body`), and the scheme handler puts it back by the `x-laranative-request-id`
  header.

## Native features

Laravel code calls them through `laranative`, on Android and iOS alike, and gets a typed answer:

```rust
let position = laranative::geolocation::current_position().await?;     // asks first if it must
laranative::camera::take_photo("find-12-3").await?;                     // PhotoTaken follows, as an event
if laranative::biometrics::prompt("Open organiser mode").authenticate().await? { /* … */ }
laranative::secure_storage::set("vault-key", &key).await?;              // Keystore / Keychain
laranative::notifications::notification(7, "Come back").after(week).show().await?;
let token = laranative::push::register().await?;                        // for your server to send to
```

| Feature | `laranative::` | Native code | `plugin add` brings |
| --- | --- | --- | --- |
| dialog, device | `dialog`, `device` | LaraNative's | — |
| camera, microphone | `camera`, `microphone` | LaraNative's | permissions, usage descriptions |
| share, file, browser, clipboard, network, system | same names | LaraNative's | — |
| contacts, calendar | `contacts`, `calendar` | LaraNative's (the system's contact picker and calendar screen) | — |
| secure-storage | `secure_storage` | LaraNative's (Android Keystore, iOS Keychain) | — |
| background | `background` | LaraNative's (WorkManager, BGTaskScheduler) | the runtime's `background` feature; on iOS, the processing background mode and the task's name |
| scanner | `scanner` | the plugin's (CameraX and ML Kit, AVFoundation) | the plugin, camera permission |
| biometrics | `biometrics` | the plugin's (BiometricPrompt, LocalAuthentication) | the plugin, Face ID description |
| geolocation | `geolocation` | the plugin's (LocationManager, CoreLocation) | the plugin, location permissions |
| haptics | `haptics` | the plugin's (the vibrator, UIKit's feedback, Core Haptics) | the plugin |
| notifications | `notifications` | the plugin's (AlarmManager, UNUserNotificationCenter) | the plugin, notification permission |
| push | `push` | the plugin's (Firebase Cloud Messaging, APNs) | the plugin and notifications, the Push Notifications entitlement on iOS; on Android, `native/google-services.json` |
| maps | `view::map` | MapKit on iOS, in every app; the plugin's on Android (MapLibre, with OpenFreeMap's maps) | the plugin, on Android |
| video | `view::video` | AVKit on iOS, in every app; the plugin's on Android (Media3's ExoPlayer) | the plugin, on Android |
| photos | `photos` | the plugin's (MediaStore, PhotoKit) | the plugin, the photo library's add description on iOS |
| review | `review` | the plugin's (Google Play's in-app review, StoreKit) | the plugin |
| purchases | `purchases` | the plugin's (Play Billing, StoreKit 2) | the plugin; products set up in Play Console and App Store Connect |
| sync | `sync` | none: Rust, in the app (Yrs) | the `sync` feature of the app's `laranative` crate |

The phone's own pickers and screens need no permission, since the app sees only what the owner
picks or adds:

```rust
let files = laranative::file::picker().types(["application/pdf"]).pick().await?;   // copied into the app's storage
let picked = laranative::contacts::phone_number().await?;                         // Some(Picked { name, value })
laranative::calendar::event("The finale").starts(at).location("The park").add().await?; // Saved, Cancelled, or Opened
laranative::system::keep_awake(true).await?;
laranative::system::lock_orientation(laranative::system::Orientation::Portrait).await?;
laranative::notifications::set_badge(3).await?;                                   // iOS: Android has no count to set
laranative::file::open(&receipt).await?;                                          // the phone's own viewer
laranative::system::privacy_screen(true).await?;                                  // FLAG_SECURE; on iOS, a cover
laranative::device::flashlight(true).await?;
laranative::geolocation::watch().distance(25.0).start().await?;                   // Geolocation\Moved follows
laranative::notifications::notification(8, "Write a few lines").daily(20, 30).show().await?;
```

- **The app being left and opened** (`System\Paused`, `System\Resumed`) is the bridge's
  `AppWatcher` on each platform: the process's lifecycle on Android, which another app's screen
  opened from this one, such as the camera's, stops too; and on iOS entering the background and
  coming back, with a background task of up to 5 seconds so the app can answer `Paused`.
- **The privacy screen** is `FLAG_SECURE` on Android, on the activity's window and its alerts', and
  put on again as an activity is made again. iOS has nothing that stops a screenshot, so a plain
  window covers it from the moment it stops being active.
- **Following the phone** (`Geolocation.Watch`) is Android's `LocationManager` (its fused provider
  from Android 12, GPS and the network's before) and a `CLLocationManager` of its own on iOS. It
  rests in the background, so it needs no background location permission, which the stores ask
  about.
- **Reminders** on Android are two inexact alarms each, as Play keeps exact ones for clocks and
  calendars: one within ten minutes, which waits while the phone's idle, and one that doesn't, but
  that Android may take an hour over. Whichever goes off first shows it.
- **Reminders that come round** are set one at a time on Android, again as each shows, as the
  phone restarts, as its clock or time zone changes, and as the app starts (a force stop drops
  them); on iOS, a `UNCalendarNotificationTrigger` that repeats.
- **LaraNative Dev puts things back** as a preview is left: the torch, the privacy screen, the
  screen's hold and its keeping awake, following the phone, and audio. Reminders stay, as an app's
  would.

- Picked files are copied into the app's storage (`files/picked` on Android, Application Support
  on iOS), and are the app's to keep or delete; in dev mode they're uploaded to the laptop, as a
  photo is. Routes that wait on a picker want a longer timeout, as the scanner's do.
- **Maps and video** are parts of native screens: `map().pin(pin(lat, lng).title(..).on(..))`
  and `video(src)`, a website's or a file on the phone. iOS draws them with MapKit and AVKit, in
  every app; on Android they need their module's libraries, and without them say how to add them.
  Android's maps are OpenFreeMap's, which need no key.
- **Purchases** come with the store's token, for the app's server to check with Google Play or the
  App Store before it gives what was bought; then `purchases::finish`. In LaraNative Dev the store
  has none of the app's products: try them in a build of the app, on Play's internal testing or
  TestFlight.
- **A rating** (`review::request`) shows when the phone thinks it's a good time, a few times a year,
  and doesn't say whether it did.
- **Adding to the calendar** says what became of the event: `Outcome::Saved` or
  `Outcome::Cancelled` on iOS, which waits for the owner, and `Outcome::Opened` on Android, whose
  calendars don't say whether the owner saved it, so the call answers once their screen shows. An
  answer with none of the three is an error, never taken as saved. (Go: `calendar.Saved`,
  `calendar.Cancelled`, `calendar.Opened`.)
- On iOS, adding to the calendar needs iOS 17, where its screen needs no permission. Holding the
  app upright or sideways keeps it so where its screens are LaraNative's own window (a
  `--native-only` app); with a web view, the window is Tauri's, so the app turns, and turns again
  with the phone.

All of it is LaraNative's own code, none of it Tauri plugins', and none of it waits for a WebView.
Some is in every app, in the bridge (`crates/tauri-plugin-laranative`). The rest is in plugins
(scanner, biometrics, geolocation, haptics, notifications, push, maps, video, photos, review,
purchases): native code an app includes only when it uses it, so an app's code holds no camera or
location code it doesn't use (the App Store asks why for each such API an app's code calls). Each
is in `plugins/<name>`, in the same shape as anyone else's plugin ("Writing a plugin", below): a
crate of its own, `laranative-plugin-<name>`, with its manifest (`laranative-plugin.toml`), an
Android library and a Swift package (maps and video have none: iOS draws them with MapKit and AVKit,
in every app). The bridge names none of them.

`laranative plugin add camera scanner …` turns on what each needs, and only that, from its
manifest (for LaraNative's own, `laranative-catalog`, which a test holds to the manifests):

- for a plugin, its crate, in the mobile builds' dependencies of `native/Cargo.toml`, from where
  the bridge comes from (the same checkout's `plugins/`, or the same version), and what it builds
  on (push brings notifications);
- for a feature that's the app's own Rust (`sync`), the cargo feature of the app's `laranative`
  crate, in its own `Cargo.toml`, so its server has it too;
- the Android permissions, and what a plugin adds inside `<application>`, in marked blocks of the
  Android project's manifest, and a plugin's Maven library, if its library is one, in a marked block
  of its `build.gradle.kts`, kept in step before each build;
- the iOS usage descriptions and other `Info.plist` entries, in `native/Info.ios.plist`, which Tauri
  merges into the app's `Info.plist` (what you write there yourself wins), and entitlements, such as
  push's, in the Xcode project's. The camera, microphone and calendar are described in every app, as
  the bridge has the code that asks, and App Store Connect goes by the code. `LaraNativeUnusedUsage`
  lists the ones there for that alone, so the bridge still says a plugin isn't installed.

`laranative plugin remove` takes all of it away again, what builds on it, and what came only with
it: removing push takes away the notifications it brought, but not notifications the app added
itself. `native/Cargo.toml` remembers which came with another, as `[package.metadata.laranative]
required`. Both work everything out first (a crate from crates.io is fetched and read in a project
of its own, and each manifest is checked) and then write every file they change together: one that
fails part way, on a plugin whose manifest doesn't hold together or an Android project with no
`<application>`, leaves every file as it was. An app made when the
plugins were features of the bridge (`tauri-plugin-laranative = { features = ["scanner"] }`)
depends on their crates instead the next time it's built or changes its plugins; one made before
they were LaraNative's own loses its dependencies on Tauri's plugin crates the same way.

`laranative plugin list` shows them all, and the app's others.

How a call travels:

```
Laravel handler ── laranative::camera::take_photo(..) ──► laranative::Bridge ──► tauri-plugin-laranative
                                                                                │ "call"
           one registry, by name: NativeFunctions["Camera.GetPhoto"] ◄─────────┘ Kotlin / Swift
             the bridge's own (Camera.*, Dialog.*, …), registered as it starts
             each plugin's (Scanner.*, BatterySaver.*, …), registered by its NativePlugin
Laravel #[listener] ◄── dispatch_native_event ◄── Channel ◄── EventSink (PhotoTaken, NotificationTapped, …)
page ◄── `native-event` DOM event (after the listeners have run)
```

- Every function, the bridge's and plugins', is in one registry by name on each platform, behind
  one interface: `NativeFunction` on Android (`NativeFunctions`), `NativeFunction` in the Swift
  package `LaraNative` on iOS (`crates/tauri-plugin-laranative/ios-api`). Each answers with JSON,
  and sends events for what comes later (a photo taken, a button pressed) through `EventSink`.
  Every call goes through it, those that wait for the system's own screens too: the file and
  contact pickers, the calendar's screen, the screen kept awake, its orientation, and audio are
  functions like the rest, which answer when the owner's done. The bridge's Rust names none of
  them, and no plugin: it passes each call to the registry, and says how to add the plugin a
  function needs when the registry hasn't got it.
- Each name has one owner. LaraNative's own functions are registered first, then each plugin's,
  in order of the plugins' names, on both platforms: a plugin's registration of a name that's
  taken (a function, or on Android a part of native screens) is left out, and the log says whose
  it is and whose was left out. On iOS the app's build hands the bridge each plugin's name with its
  entry; on Android, `laranative` writes which plugin each `NativePlugin` class is into the app's
  manifest (`<meta-data android:name="com.laranative.bridge.plugins">`, from each plugin's
  `META-INF/services`), so the same plugin wins on both. `laranative plugin add` refuses such a
  plugin in the first place.
- How the bridge finds plugins. On Android, Tauri's build includes each plugin crate's library in
  the app's Gradle build (the crate's build script, `laranative_build::plugin()`, says where it
  is), and the bridge finds its `NativePlugin` with `ServiceLoader`, through the library's
  `META-INF/services`. On iOS, the app's build script (`laranative_build::rust_app()`, or
  `go_app()`) builds each plugin's Swift package and links it, with a list of what each exports,
  `laranative_plugin_<name>`, which the bridge's Rust hands its Swift as the app starts. Nothing in
  the bridge names a plugin, and an app without one carries none of its code or libraries.
- A function the registry hasn't got, of one of LaraNative's own plugins, says how to add it:
  `NOT_INSTALLED`, "`Scanner.Scan` needs the scanner plugin: run `laranative plugin add scanner`".
  Native screens' maps and videos, without their plugin on Android, say so in their place.
- Calls that wait on the owner (a permission prompt, a scan, a biometric) can take longer than
  Laravel's 30-second route timeout, which suits servers: give those routes longer, as
  `route.post(..).middleware(Timeout::after(5.minutes()))`. The scanner plugin ends a scan itself:
  its cancel button, Android's back button, or two minutes without a code.
- Some plugins report things by themselves, through `EventSink`, as events of their own: a
  notification tapped (`notifications::TAPPED`, with the `extra` it was shown with, including the
  tap that opened the app, which the plugin keeps until Rust listens), a push token
  (`push::TOKEN_GENERATED`), a push that arrived while the app was open (`push::RECEIVED`). Quest
  opens a quest when its time-limit reminder is tapped.
- **Push** (`laranative plugin add push`, which brings notifications) goes from your server to
  Firebase Cloud Messaging (Android) or APNs (iOS), addressed to the token `push::register`
  returned. On Android the app needs its Firebase project: put its `google-services.json` (from
  the Firebase console, for the app's identifier) in `native/`, and the build applies Google's
  Gradle plugin while it's there and the app includes push. Without it, `push::register` fails
  with `NOT_CONFIGURED` rather than crashing, before it asks the owner to allow notifications.
  `laranative plugin remove push` takes LaraNative's Firebase wiring out of the Android project
  (the Gradle plugin and its copy of the file), and leaves the app's own `google-services.json`
  in `native/`. LaraNative Dev can't receive an app's pushes, as they're addressed to the app, so
  it hasn't the push plugin (or Firebase): there, `push::register` fails with `NOT_INSTALLED`.
  Signing out (`account::sign_out`) unregisters the phone, and the server forgets the push tokens
  shared with that sign-in, so a signed-out phone gets none of the account's pushes (see
  [centralized data](#centralized-data-signing-in-and-tables-synced-with-the-server)).
- Push is LaraNative's own code, in its plugin. On Android, its own `FirebaseMessagingService`,
  declared in its library's manifest. On iOS, the APNs token's callbacks added to the app's
  delegate, as Firebase adds them; the notification centre's delegate is the notifications
  plugin's, as there's one centre to answer, and it sends the pushes that arrive while the app is
  open, and taps on them. A
  push that arrives while the app's open shows as a notification, and is sent as
  `push::RECEIVED`; one tapped from the background opens the app and is sent as `TAPPED`, with
  its data. On iOS, the token is the APNs token: your server sends to APNs for iPhones. (To send
  through Firebase to both, an iOS app adds Firebase's SDK and hands it the APNs token;
  LaraNative doesn't yet.)
- While developing, files cross between the phone and the laptop: LaraNative Dev uploads the
  phone's files that events and results name (a photo just taken), so listeners read them on the
  laptop, and downloads the app's files that calls name (a photo to share).

## Writing a plugin

A plugin brings native code an app includes only when it uses it: LaraNative's own (the scanner,
maps, push...) and anyone else's are built the same way, and an app adds one with `laranative
plugin add`. [`examples/plugins/battery-saver`](../examples/plugins/battery-saver) is a complete
one, small enough to copy: one function, `BatterySaver.Status`, and one event,
`BatterySaver\Changed`, with Kotlin, Swift, a Rust API and a Go API. Gallery includes it, and shows
it on its phone screen.

```
battery-saver/
  laranative-plugin.toml   its manifest: name, functions, events, what it needs on each phone
  Cargo.toml               the crate, laranative-plugin-battery-saver, with links set to its name
  build.rs                 laranative_build::plugin()
  src/lib.rs               its Rust API, which calls laranative::call
  android/                 its Android library: a Gradle project, with a NativePlugin
  ios/                     its Swift package, with a NativePlugin
  go/                      its Go API, which calls laranative.Call
```

**The crate** carries all of it, so a plugin goes wherever Cargo goes: a folder, Git, crates.io.
It's named `laranative-plugin-<name>`, after the plugin, with `links` the same, and its build
script is `laranative_build::plugin()` (with `laranative-build`'s default features off, so an
app's server never builds Tauri). That checks the manifest, and tells the app's build where the
native code is: Tauri's build includes the Android library in the app's Gradle build, as
`:laranative-plugin-<name>`, and the app's build script links the Swift package on iOS. Its
`src/lib.rs` is its Rust API, if it has one.

**The manifest**, `laranative-plugin.toml`, is the same file for LaraNative's own plugins and
anyone else's (`laranative_catalog::manifest` reads it):

```toml
name = "battery-saver"                  # lowercase letters, digits, hyphens: the crate's name follows
summary = "Whether the phone is saving its battery, and an event when that changes"
functions = ["BatterySaver.Status"]     # the bridge functions it registers
events = ["BatterySaver\\Changed"]      # the native events it sends
components = []                         # the parts of native screens it draws, by node type, such as "gauge"
requires = []                           # LaraNative's own plugins it builds on, added with it

[android]
project = "android"                     # its Android library, a Gradle project in the plugin...
# library = "com.example:battery-saver:1.0.0"   ...or one from Maven instead
permissions = []                        # what the app's manifest declares for it
application = ""                        # XML for the app manifest's <application>, such as a key's <meta-data>

[ios]
package = "ios"                         # its Swift package, a folder in the plugin
product = "BatterySaver"                # the library product the app's build links
plist = ""                              # other Info.plist entries, as plist XML
entitlements = ""                       # entitlements, as plist XML, such as push's aps-environment

[ios.usage]                             # the usage descriptions iOS asks with, by key
# NSMotionUsageDescription = "It counts your steps."
```

A plugin's own libraries, such as a vendor's SDK, are its Gradle project's dependencies and its
Swift package's (which may come from a URL); the manifest names only what the app itself must say.

**What it registers is its own.** Its functions, events and components can't be LaraNative's (a
function a feature or plugin of LaraNative's has, or one starting `View.`; an event starting
`LaraNative\`; a node native screens draw, such as `text` or `map`) or another plugin's the app
includes: `laranative plugin add` says whose it is, and changes nothing. Should two claim a name
anyway, the registries keep the first: LaraNative's own, then each plugin's in order of the
plugins' names, the same on Android and iOS, and the log names both. So list in the manifest all
the plugin registers, and name it something of its own, such as `BatterySaver.*`.

**Installing a plugin trusts it.** Its build script runs on the computer that builds the app, and
its Kotlin and Swift run in the app with all the app may do. `laranative plugin add` checks its
manifest, not what its code does: add a plugin as you'd add any dependency, from people you trust,
at a version you've looked at (`SECURITY.md`).

**On Android**, the library implements `com.laranative.bridge.NativePlugin`, and names the class in
`src/main/resources/META-INF/services/com.laranative.bridge.NativePlugin`, where the bridge finds
it with `ServiceLoader` as the app starts (R8 keeps it: the bridge's rules keep every
`NativePlugin`). Its `build.gradle.kts` depends on `project(":tauri-plugin-laranative")`.

```kotlin
class BatterySaverPlugin : NativePlugin {
    override fun register(plugin: PluginContext) {
        val power = plugin.context.getSystemService(PowerManager::class.java)
        plugin.function("BatterySaver.Status") { JSONObject().put("on", power.isPowerSaveMode) }
        // ...and plugin.send("BatterySaver\\Changed", JSONObject().put("on", ...)) when it changes.
    }
}
```

- A function (`NativeFunction`) gets its call's parameters and answers with a `JSONObject` or a
  `JSONArray`, or throws `NativeError(code, message)`. Each call runs on a thread of its own, so it
  may wait: `answerLater { reply -> ... }` answers from a library's callback, and
  `plugin.onMain { }` runs on the main thread and waits for it.
- `PluginContext` has the plugin's `name`, the app's `activity` now (it can change: don't keep it)
  and `context`, the registry (`function`, false when the name is another's), events (`send`, or
  `EventSink.send` from a service), permission prompts (`allows`, `ask`), and other apps' screens
  (`launch`).
- The hooks are optional: `onListening` (Rust listens now: send what came before, such as the tap
  that opened the app), `onNewIntent`, `onResume`, `onPause`, and `onActivityEnded` (end what's
  under way on the activity, such as a scan).
- A plugin may draw a part of native screens: `plugin.component("map", component)`, a
  `NativeComponent` that makes a view for the screen JSON's nodes of that type, as the maps and
  video plugins do.

**On iOS**, the Swift package depends on LaraNative's plugin interface, the `LaraNative` package,
at `.laranative`, and exports a C function named after the plugin, `laranative_plugin_<name>` with
underscores for hyphens. The app's build copies the package into its own output (`OUT_DIR`), puts
the interface beside it there as `.laranative`, and builds it there: the plugin's folder is only
read, so it can be read-only, or in Cargo's shared cache of crates, and two builds at once don't
write over each other. So a package reaches nothing outside its folder by a relative path.

```swift
// Package.swift: dependencies: [.package(name: "LaraNative", path: ".laranative")]
import LaraNative

final class BatterySaverPlugin: NativePlugin {
    func register(_ plugin: PluginContext) {
        plugin.function("BatterySaver.Status") { call in
            call.answer(["on": ProcessInfo.processInfo.isLowPowerModeEnabled])
        }
    }
}

@_cdecl("laranative_plugin_battery_saver")
public func laranativeBatterySaverPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(BatterySaverPlugin())
}
```

- A function gets a `FunctionCall`, with its `parameters`, and answers it once, now or later, from
  any thread: `call.answer([...])`, `call.answer(list:)`, or `call.fail(FunctionError(code, message))`.
- Events go with `plugin.send(event, payload)`, or `EventSink.send`. `listening()` is the one hook:
  Rust listens now. A plugin that needs the app delegate's callbacks adds them itself, as push does
  for APNs's token, so apps without it don't carry them.
- The app's build script (`laranative_build::rust_app()`, or `go_app()`) builds each plugin's
  package, from its copy, links it, and links a list of their `laranative_plugin_<name>`
  functions with their names, which the bridge registers as the app starts, in order of the names.
  `PluginContext` has the plugin's `name`, and `function` returns false when the name is another's.

**The Rust API** is the crate's: functions that call `laranative::call`, and the names of its
events, for listeners to compare with `NativeEvent::is`. Outside a native app, calls fail with
`Error::Unavailable`, as LaraNative's own do. A test can install a fake phone with
`laranative::install` (the example's does).

```rust
pub async fn is_on() -> Result<bool, laranative::Error> {
    let answer = laranative::call("BatterySaver.Status", json!({})).await?;
    // ...
}
```

**The Go API** is a Go module that calls `laranative.Call`, as `laranative.com/go`'s packages do;
a Laravel Go app requires it in its `go.mod` (with a `replace` for a folder on this computer).

**Adding it to an app:**

```sh
laranative plugin add ./plugins/battery-saver                 # a folder, from where laranative runs
laranative plugin remove battery-saver                        # takes away all add brought
```

The battery-saver example is local. For a plugin published on crates.io, pass `<crate-name>@<version>` in place of the folder path.

Adding one lists it in `native/Cargo.toml` (`[package.metadata.laranative] plugins`), adds its crate
to `native/Cargo.toml`'s mobile builds' dependencies (and, for a Laravel Rust app, to the app's own
`Cargo.toml`, for its Rust API), adds what it `requires`, and writes what its manifest asks for into
the app, as it does for LaraNative's own. `remove` takes all of it out again, the plugins that
require it, and what it alone required. Either changes every file or none. The next build includes
the native code; without the crate, the app has none of it, and nothing names it. A plugin's name
can't be one of LaraNative's own.

**Checking it:** `scripts/check` compiles every plugin's Kotlin in `plugins/` and
`examples/plugins/` with the bridge's, in LaraNative Dev's Android project
(`scripts/plugins.settings.gradle` includes them), and runs ktlint on it; the Swift builds with an
app that includes the plugin, on a Mac. `laranative-catalog`'s tests hold LaraNative's own plugins'
manifests to the catalog, and the engine's add and remove the example.

## Native screens

A route can answer with a native screen instead of a page. The phone draws it with its own
toolkit, Jetpack Compose (Material 3) on Android and SwiftUI on iOS, so it looks and scrolls like
the phone's own apps, with no webview involved:

```rust
use laranative::view::{Screen, button, field, item, section, submit, toggle, visit};

pub async fn settings(user: User) -> Screen {
    Screen::new("Settings")
        .child(section([
            item("Account").subtitle(user.email.clone()).icon("person").on(visit("/account")),
            item("Notifications").icon("notifications").on(visit("/settings/notifications")),
        ]))
        .child(section([field("name").label("Name").value(user.name.clone())]).title("Profile"))
        .child(section([toggle("digest", "Weekly digest", user.digest)]))
        .child(button("Save", submit("/settings").method("PUT")).full_width())
}
```

A screen can be a template instead, in `resources/views` as a page's view is, rendered with
`laranative::view::screen`:

```rust
use laranative::view::{Screen, screen};
use laravel::view::data;

pub async fn settings(user: User) -> laravel::Result<Screen> {
    screen("settings", data! { user })
}
```

```html
<!-- resources/views/settings.html -->
<screen title="Settings" message="{{ session('status') }}">
    <section>
        <item subtitle="{{ user.email }}" icon="person" visit="/account">Account</item>
        <item icon="notifications" visit="/settings/notifications">Notifications</item>
    </section>
    <section title="Profile">
        <field name="name" label="Name" value="{{ user.name }}"/>
    </section>
    <section>
        <toggle name="digest" checked="{{ user.digest }}">Weekly digest</toggle>
    </section>
    <button full-width submit="/settings" method="put">Save</button>
</screen>
```

- **The same screen.** Each element is a builder, named as it is (`rich_text` is `<richtext>`,
  `menu_item` is `<menu-item>`), and each attribute one of its methods (`full_width` is
  `full-width`, `muted` a switch); what's between the tags is what it says: a text's words, a
  button's label, an item's title. A tap's action is an attribute too: `visit`, `submit` or `open`
  with a URL, or `back` or `reload`, with `method`, `replace`, `confirm` and the rest. Any node
  takes a `key`. Markup and builders make the same JSON, which the conformance suite holds them to.
- **A view like any other**, rendered by MiniJinja: layouts with `{% extends %}`, `{% include %}`,
  loops, `session('status')`, `url()` and `route()`. An attribute left empty, as
  `detail="{{ 'Pinned' if row.pinned }}"` renders for a row that isn't, isn't there.
- **Mistakes are named.** An element or attribute that isn't one, a button with no action, a tag
  left open: the screen fails with a 500 naming the line, as `line 4: <item> has no `subtitel``.
- **The phone carries the views**, `--native-only` builds included, and `laranative dev` renders
  them on the computer, so an edit shows when the screen loads again.

[Gallery](../examples/gallery)'s screens are templates; `Screen::from_markup` reads markup from
anywhere else.

### Templates in Go

LaraNative for Go reads the same markup, so a Laravel Go app's screen can be a template too: an
`html/template` file in `resources/views`, rendered with `view.Template`. Here is the screen above:

```go
func Settings(r *web.Request) *web.Response {
	return view.Template(r, "settings", map[string]any{"User": models.CurrentUser(r)})
}
```

```html
<!-- resources/views/settings.html -->
<screen title="Settings" message="{{session "status"}}">
    <section>
        <item subtitle="{{.User.Email}}" icon="person" visit="/account">Account</item>
        <item icon="notifications" visit="/settings/notifications">Notifications</item>
    </section>
    <section title="Profile">
        <field name="name" label="Name" value="{{.User.Name}}"/>
    </section>
    <section>
        <toggle name="digest" checked="{{.User.Digest}}">Weekly digest</toggle>
    </section>
    <button full-width submit="/settings" method="put">Save</button>
</screen>
```

- **The same markup.** `view.FromMarkup` reads it as `Screen::from_markup` does: the same
  screen, and the same mistakes named on the same lines. `go/conformance_test.go` holds it to
  `conformance/markup`, as Rust's suite does.
- **Laravel Go's template**: `{{range}}`, `{{if}}`, layouts with `{{template}}` and `{{block}}`,
  and its helpers, such as `old`, `error`, `session` and `route`. An attribute left empty, as
  `detail="{{if .Pinned}}Pinned{{end}}"` renders for a row that isn't, isn't there.
- **Escaped as a page is.** `html/template` takes `src`, `url`, `background` and `icon` for URLs,
  and keeps a value there only if it's a web address or a path. A file on the phone, or a data
  URL, goes in as a `template.URL`.
- **The phone build embeds the views** (`resources.Views`), so a template screen works there as
  it does on the server. [hello-go](../examples/hello-go)'s `/places` is one.

### Tabs and sheets

```html
<screen title="Quests">
    <tab-bar>
        <tab-item icon="map" url="/">Quests</tab-item>
        <tab-item icon="star" url="/leaderboard" badge="2">Leaderboard</tab-item>
    </tab-bar>
    <floating icon="add" label="New quest" visit="/quests/new" sheet/>
    <button visit="/leaderboard" tab>See the leaderboard</button>
</screen>
```

- **A tab bar** (`Screen::tab_bar([tab_item(icon, label, url)])`) is Material's navigation bar on
  Android and a `TabView` on iOS. Each tab keeps its own screens, and where they were scrolled
  to, while another shows; a tab not yet opened shows at once, and its first screen as it comes.
  Tapping the tab showing goes back to its first screen, and on Android, back on another tab's
  first screen goes to the first tab. The bar shows on the screens that have it, so a template's
  layout gives it to all of a tab's screens; a screen without it covers it. The tab showing is the
  one marked `selected`, or else the one whose URL the screen's path is, or is under.
- **A sheet** (`visit(url).sheet()`) opens the screen over this one, at once, with its screen as it
  comes: a bottom sheet on Android, a sheet on iOS, with a Close button. Screens it leads to open
  in it, and back goes back in it first. A form in it whose redirect leads to a screen under it
  closes it, and that screen shows loaded again (a "New note" sheet back to the notes); a
  redirect elsewhere closes it and opens over the screen under it.
- **`.tab()`** on an action goes to the tab whose first screen is its URL, as tapping it does.
- Tests check them as they check the rest: `screen.taps("Leaderboard", "/leaderboard")` for a tab,
  `screen.opens_sheet("New quest", "/quests/new")` for a sheet.

### Search, long lists and grids

```html
<screen title="Waypoints">
    <search name="q" placeholder="Find a waypoint" value="{{ q }}"/>
    <section key="waypoints" more="{{ waypoints.next_page_url }}">
        {% for waypoint in waypoints %}<item key="{{ waypoint.id }}">{{ waypoint.name }}</item>{% endfor %}
    </section>
    <grid columns="3" spacing="4">
        {% for photo in photos %}<image src="{{ photo.url }}" aspect="1" alt="{{ photo.name }}" visit="/photos/{{ photo.id }}"/>{% endfor %}
    </grid>
</screen>
```

- **A search field** (`Screen::search(search("q"))`) sits under the title: Material's search field
  on Android, `.searchable` on iOS. A moment after the owner stops typing, or on the keyboard's
  search key, the screen loads again with what's typed in its query string (`?q=`, the rest of its
  query kept, and from its first page), and starts at its top. What's typed stays as it is.
- **Rows a page at a time**: a section's `more` is where its next rows are, such as a paginator's
  next page. As it's scrolled to its end, the phone loads it and adds that page's section's rows,
  found by the section's key (or its place), keeping everything else as it is; the last page has
  none, so loading stops.
- **A grid** (`grid([..]).columns(3)`) lays nodes out a row at a time, each row drawn as it
  scrolls in. Images take an action too (`image(..).on(visit(..))`, with an `alt` for screen
  readers), for a grid of photos to open.
- `--native-only` apps carry `public`'s files, such as these images, but not the frontend's build.

### Asking, and answering back

```html
<screen title="Notes" message="{{ session('status') }}">
    {% if session('undo') %}<message-action label="Undo" submit="/notes/{{ session('undo') }}/restore"/>{% endif %}
    <text markdown>Read **the guide** at [laranative.com](https://laranative.com), or [the notes](/notes).</text>
    <item submit="/notes/1/rename" prompt="Rename the note" prompt-name="title" prompt-value="{{ note.title }}"
          prompt-button="Rename">{{ note.title }}</item>
</screen>
```

- **A prompt** (`submit(url).prompt(prompt("Rename the note", "title"))`) asks for some words first,
  in an alert with a field (`AlertDialog` on Android, an alert with a `TextField` on iOS), and the
  submit sends them as `title`, with the screen's own values. It can say more (`message`), hint
  (`placeholder`), start with the words as they are (`value`), and name its button.
- **A message's button** (`Screen::message_action("Undo", submit(..))`) is on the snackbar (or iOS's
  toast), which stays longer for it: an Undo after a delete, say.
- **Markdown** (`text(..).markdown()`) within a line: bold, italic, code and links. A link to one
  of the app's paths opens its screen; a website's opens the browser.

Tests check a screen as Laravel's check a page, with `laranative::testing::AssertScreen`:

```rust
use laranative::testing::AssertScreen;

app.get("/settings").await.assert_screen(|screen| {
    screen.title("Settings").sees("Weekly digest").value("digest", true).taps("Account", "/account");
});
```

`title`, `message` (as flashed), `sees` and `doesnt_see` (any text a person sees), `has` and
`count` (parts by type, as `"item"`), `value` (an input's, as it would send it), `error`, and
`taps` (what a part that says this leads to). A failure says what the screen has instead, and
shows it.

- **Building blocks:** text, images, icons (one name, drawn by Material on Android and SF Symbols
  on iOS), rows, columns, cards, grouped sections, list items, buttons, text fields, switches,
  badges, dividers, empty states, and clocks: `countdown(until)` and `stopwatch(since)` tick on
  the phone, second by second, with nothing sent from the app. And a rich text editor:
  `rich_text(name)`, with bold, italic, underline, strikethrough, headings and lists, its value a
  delta (Quill's format, which Yjs keeps). With `.save(submit(…))`, it saves by itself a moment
  after the person stops typing, quietly, one save at a time; a screen that loads again keeps what
  was typed since the last save. A screen also takes top-bar
  buttons, a floating button, pull to refresh, a dark or light scheme, an accent colour and a
  background colour.
- **Inputs:** `select` (a picker), `segmented`, `checkbox`, `radio`, `slider`, `stepper`, `date`
  (a date, a time or both, with the phone's own pickers) and `chips`. Each sends its value with
  the screen's others as its name, and `.on(action)` runs an action as soon as it changes (a
  slider's when it's let go). One with nothing chosen arrives as `null`. `progress(value)` and
  `spinner()` show how far along something is.
- **On the phone alone:** `tabs`, `disclosure` and `pager` switch, open and swipe with no request
  at all, and keep where they were when the screen loads again; named, `tabs` and `pager` send
  which is showing. `menu` opens a menu of actions.
- **Gestures and animation:** an item's `.swipe([…])` actions are revealed by a swipe from the
  right (a full swipe runs the first), and its `.menu([…])` by pressing and holding it. Whatever
  moves with a finger moves on the phone, and the app hears only where it ended. Give parts a
  `keyed(key, node)` key, such as a row's id, and when the screen loads again the phone animates
  what's new, gone or moved; `text(…).animated()` counts a number to its new value.
  [Gallery](../examples/gallery) shows them all, each screen with a button that shows what it sent.
- **Taps are requests.** `visit` goes to a route: a screen slides in, a page opens in the webview.
  `submit` sends the screen's fields and switches as JSON, and the redirect that follows decides
  what shows. It can refresh the open screen or replace the form with another screen or web page.
  Failed validation puts each message under its field. `confirm` / `confirm_destructive` ask first.
- **Fields** take `.email()`, `.number()`, `.multiline()`, `.password()` for a sign-in password
  the phone's password manager may fill and save, and `.secret()` for one that isn't, such as an
  API token: hidden too, not marked for the password manager, and emptied once its form is sent
  (or iOS offers to save it as a password). Each field carries its name as its test ID (Android's
  resource ID, iOS's accessibility identifier), so a walk-through finds it as `id: 'title'`
  whatever its label says.
- **Screens and pages link to each other.** A page's link to a native route shows the screen,
  Inertia visits included. The phone's back button and the top bar's arrow go back through
  screens, then to the page before them.
- **One session.** The taps go through the same bridge as the webview's requests, with the same
  cookie jar, so signing in on a page signs in the screens too.
- **Images** from the app's own routes travel with the screen (the app has no server to load
  them from); images from websites load from the network.
- `reload_on(event)` loads a screen again once the app's listeners have handled a native event,
  such as a photo arriving from the camera, keeping what's been typed. `message(text)` shows a
  short note as it appears, such as a status flashed to the session.
- **In a browser**, such as on the computer while developing, a screen shows as a plain page.

A new app starts this way: `laranative new` (without `--vue` or `--react`) makes one whose `/` is
a screen, and whose phone app says `start: "/"` and `native_only: true` in `app!`, with a
`native-only` feature, so `laranative run android --native-only` (or `run ios --native-only`)
builds it with no WebView: it carries its views, and `public`'s files its screens show, such as
images, but not the frontend's build. On iOS, the screens are then the app's window.

A mobile app can call `laranative_runtime::tauri::launch_native` from its setup to open a Laravel
route directly in the native renderer. With a WebView (`tauri::init`), it opens an empty page
first, and shows the application's web pages when a native action visits one. With none
(`tauri::init_native`), on Android and iOS alike, it starts the bridge and its plugins and opens
the screens: its builds can omit the frontend entirely. Tauri's own plugins that wait for a
WebView need the WebView.

For LaraNative Dev, `[package.metadata.laranative]` can set `dev-entry = "/?view=native"` in the
application's Cargo manifest to give the QR code a starting route. The pairing link carries it as
`entry`. A CLI built from the checkout can offer a matching APK with `laranative dev --build-client`.

How it works: a page load that gets a screen gets a tiny page holding the screen's JSON
(`#laranative-screen`), which the plugin reads as the page finishes loading and draws over the
webview. A tap sends the native event `LaraNative\View\Action`; the runtime (in the app, or the
dev server in dev mode) makes the request through its browser, follows redirects, inlines images,
and answers the phone with `View.Show`, `View.Errors`, `View.Web` or `View.Failed`. Dev mode works
the same way, so the dev server now keeps the app's cookies itself, as the app does.

### LaraNative's own words

A screen's words are the app's: its titles, labels and messages come from its routes, in whatever
language it chose. Each tap tells the app the phone's languages, as `Accept-Language` (the phone
sends `languages` with the tap, and the runtime says them as a browser does), so Laravel's locale
middleware works for native screens as for pages. Where a screen leaves one out, LaraNative says it, in the phone's language: a
confirmation's and a prompt's buttons, an alert's OK, a search field's placeholder, a sheet's close
button, the date pickers' buttons, what the screen reader says for LaraNative's own controls (back,
clear the search, a stepper's buttons, the editor's tools, a menu with no label), and its own
messages (a tap the app never answered, a failure the app said nothing about, a screen that
couldn't open, with Try again). The runtime sends a failure's HTTP status and the app's message, if
it gave one, and the phone puts it in words. Plugins do the same: biometrics' prompt, the scanner's
Cancel, the reminders' notification channel.

There are eleven languages: English, Spanish, French, German, Portuguese (Brazil), Italian, Dutch,
Japanese, Simplified Chinese, Korean and Arabic. Any other gets English. Each word has a name,
`laranative_…`, the same on both platforms; the bridge's English `values/strings.xml` says where
each shows.

- **Android:** string resources, the bridge's in
  `crates/tauri-plugin-laranative/android/src/main/res/values*/strings.xml` and a plugin's in its
  own library's, so Android picks the phone's language, or the app's own language setting. An app
  replaces any of them with the same name in its own resources, which win over a library's, such as
  `native/gen/android/app/src/main/res/values-de/laranative.xml`:

  ```xml
  <resources>
      <string name="laranative_cancel">Zurück</string>
  </resources>
  ```

  Every name in `values-<language>/` adds a language LaraNative doesn't have.
- **iOS:** the same names, in Swift: the bridge's table is `ios-api/Sources/LaraNativeWords.swift`
  (`Words.laraNative("laranative_cancel")`, which plugins may use too), and a plugin's is its own
  (`BiometricsWords.swift`). They aren't a package's resources, as the app's build links the bridge
  and its plugins as static libraries, and a resource bundle wouldn't be in the app. iOS's own
  matching picks the language: the app's, when the app is localised itself (`.lproj` folders, or
  `CFBundleLocalizations`), and otherwise the first of the phone's languages there are words for.
  An app replaces any of them with a `LaraNative.strings` of its own, in that language's folder of
  its Xcode project, such as `native/gen/apple/<app>_iOS/de.lproj/LaraNative.strings`:

  ```
  "laranative_cancel" = "Zurück";
  ```

  Every name in a language LaraNative doesn't have adds it.
- **Right to left:** in Arabic the screens are mirrored, as Compose and SwiftUI lay them out: from
  the right, with the back arrow and the chevrons the other way round, and new screens sliding in
  from the left. Android does it in every app, as the bridge's manifest says `supportsRtl`. iOS does
  it when the app's own language is right to left, so an app in Arabic or Hebrew lists its languages
  in `CFBundleLocalizations` (in `native/Info.ios.plist`), which puts iOS's own controls, such as a
  search's Cancel, in the phone's language too.

`crates/tauri-plugin-laranative/tests/words.rs` holds every language to every word, on both
platforms and in each plugin, with the same placeholders (`%1$d`). A word may differ between the
platforms, as their own apps say it: Dutch iOS cancels with "Annuleer", Android with "Annuleren".

## Shared documents

With `laranative plugin add sync` (the `sync` cargo feature of the app's `laranative` crate:
it's Rust, on the phone and the server alike), `laranative::sync` keeps documents that several phones edit, online or
not, and that merge by themselves: Yjs documents, through Yrs. Each phone keeps its documents in
its own database (`laranative_sync`, made when it's first needed), as the edits that made them,
and your Laravel app, deployed, is the server they sync through.

```rust
use laranative::sync::{self, Remote};

// On the phone: what's typed, as the least edit that makes it...
let mut note = sync::open("notes/plan").await?;
note.edit_rich_text("body", &delta).await?;

// ...sent to the server, with what others wrote coming back.
let remote = Remote::new("https://example.com/api/sync/notes/plan").bearer(key);
sync::sync("notes/plan", &remote).await?;
sync::watch("notes/plan", remote, Duration::from_secs(120));   // every few seconds, while it's open

// On the server, one route for every document, behind your own auth: what the phone sent,
// validated (`state_vector`, and `update` if it has one), and what it lacks in return.
let request = sync::Exchange { state_vector: input.state_vector, update: input.update };
Ok(Json(sync::exchange(&format!("notes/{id}"), request).await?))
```

- **Edits merge.** Two phones that edit the same note at once, or one offline for a week, end up
  with both edits, the same on each phone, whichever reaches the server first.
- **Offline first.** An edit is kept on the phone before anything is sent; `sync::is_waiting`
  says whether some haven't reached the server yet.
- **Others' edits** arriving dispatch `sync::CHANGED`, so a screen with `reload_on(sync::CHANGED)`
  shows them, keeping what's being typed.
- **The server** keeps each document's edits, and merges them into one once there are 16. It
  sends each phone only what it hasn't got, and nothing of its own back.
- **Rich text** goes to the server as JSON text, as the editor sends it: a JSON body's strings are
  trimmed by Laravel's `TrimStrings`, which would take the newlines that end its lines.

[Notebook](../examples/notebook) is the example: shared notes, the editor, the server's route
behind a key, and commands to play another phone from the computer.

## Centralized data: signing in, and tables synced with the server

The phone keeps its data in its own SQLite, and the server (the same Laravel app, deployed, with
MySQL or Postgres) is where it's shared. The phone never connects to the server's database: it
signs in to the server's routes, for a token of its own, and keeps tables in step with them.

```rust
// On the phone: sign in, once (the token's kept in the Keychain or Keystore), and keep the table in
// step from then on, as this account's: it syncs as rows change, as the phone comes back online,
// and in the background once it's online, even with the app closed.
let account = laranative::account::sign_in("https://example.com", &email, &password).await?;
laranative::tables::keep("tasks", "/api/sync/tasks").await?;

// As a row's saved (a model, with its `uuid` and timestamps)...
laranative::tables::changed("tasks");
// ...and while a screen shows the table, so others' changes arrive.
laranative::tables::watch("tasks", account.remote("/api/sync/tasks"), Duration::from_secs(120));

// Signing out forgets the table: its rows, and where it's up to (see below).
laranative::account::sign_out().await?;

// On the server: signing in, which checks the password and issues the phone's token...
pub async fn sign_in(Valid(form): Valid<SignIn>) -> laravel::Result<Response> {
    let user = User::query().filter(User::email.eq(form.email.trim())).first().await?;
    match laranative::account::issue_token(user.as_ref(), &form.password, &form.device).await? {
        Some(token) => Ok(Json(json!({ "token": token, "name": user.map(|user| user.name) })).into_response()),
        None => Err(laravel::abort_with(401, "The email or password is wrong.")),
    }
}
// (For a user with Laravel's two-factor authentication on, `issue_token` fails, which the phone hears
// as `CodeNeeded`, and signs in again with `sign_in_with_code`. The server checks the code itself, and
// issues the token with `create_token`: docs/guide/accounts.md.)

// ...a guard for the API's routes, which finds who a token's for...
impl RequestGuard for DeviceTokens {
    type User = User;
    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(id) = laranative::account::token_user(request).await? else { return Ok(None) };
        Ok(match id.parse() { Ok(id) => User::find(id).await?, Err(_) => None })
    }
}

// ...and the table's sync, the user's rows alone, and only the columns phones may write.
pub async fn sync_tasks(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Json<tables::Exchange>> {
    let tasks = tables::table("tasks").owned_by("user_id", user.id).columns(["title", "done"]);
    Ok(Json(tasks.sync(&request).await?))
}
```

```rust
route.post("/laranative/tokens", account::sign_in).middleware(Throttle::per_minute(10));
route.delete("/laranative/tokens", account::sign_out);           // laranative::account::revoke_token
route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
    route.post("/sync/tasks", account::sync_tasks);
    route.post("/laranative/push-tokens", account::push_token);  // laranative::push::server::keep_token_from
});

// database/migrations/…_create_laranative_tables.rs: LaraNative's own tables, made by a migration,
// as MySQL needs (it can't make a table in the middle of a request's transaction).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    laranative::account::migrate(tx).await?;       // devices' tokens, on the server
    laranative::push::server::migrate(tx).await?;  // their push tokens, with the `push-server` feature
    laranative::tables::migrate(tx).await           // where each table's up to, on the phone
}

// The synced table's own migration indexes `updated_at`, which the phone finds its changes with.
tx.schema().create("tasks", |table| {
    table.id();
    table.string("uuid").unique();
    table.string("title");
    table.boolean("done");
    table.big_integer("user_id").nullable().index();
    table.big_integer("synced_at").nullable().index();
    table.timestamp("deleted_at").nullable();
    table.timestamps();
    table.index("updated_at");
}).await
```

- **Tokens** are 40 random letters and digits; the server keeps only their SHA-256, with the
  device's name and when it was last used, in `laranative_tokens`. `revoke_all(user)` signs out all
  a user's phones, as after their password changes. A wrong email takes as long to refuse as a
  wrong password.
- **A synced table** has, everywhere, `uuid` (a string, unique: a row's identity; make it with
  `laravel::str::uuid()`), `updated_at` (indexed), and `deleted_at` (nullable: delete a row by
  setting it, so the delete reaches the other phones). On the server it also has the owner's column
  (`user_id`) and `synced_at` (a big integer, indexed). Each database's `id` stays its own: rows
  refer to each other by `uuid`. A table made before `updated_at` was indexed still syncs; a
  migration that adds the index (`table.index("updated_at")`, in `schema().alter`) saves the phone
  reading the whole table to find its changes.
- **A sync** sends the rows the phone changed since it last sent them (found with the index on
  `updated_at`), and keeps those the server changed since it last asked, unless the phone's row is
  newer: the newer edit wins, row by row. The server takes a phone's rows only into its owner's
  rows, only in the columns it allows (as a model's fillable columns), and only where they're newer
  than its own. It checks and writes in one statement (an update whose condition is the owner and
  an older `updated_at`, or an insert where no row has the `uuid`), so two phones sending the same
  row at once leave the newer edit, whichever lands last; the phone keeps what comes the same way,
  so an edit saved as a sync arrives isn't written over.
- **Pages:** the server answers 500 rows at a time (`.page_size(n)` changes it), in the order of
  `synced_at` and then `uuid`, so rows taken at the same moment are neither skipped nor sent twice.
  The phone asks for the next page until there are no more; a sync that stops part way (the phone
  goes offline, say) starts again where it stopped. Once it has every page, the phone's cursor is a
  few seconds before the first page was asked for, so a write the server was still committing comes
  next time.
- **Signing out** (`account::sign_out`), or in as someone else or to another server, forgets every
  table kept in step or watched: watching stops, a sync in flight keeps nothing of what it brings,
  and the table's rows go with where it's up to and what was waiting to go, so nothing of one
  account's reaches the next. Edits waiting to go (made offline) have a last try at the server
  first, as the account that made them; what still can't go is dropped with the rest, and
  `tables::is_waiting` says beforehand whether there's any (an app can warn before signing out).
  `tables::forget(table)` does the same for one table, which then isn't kept in step until `keep`
  says so again: call `keep` after each sign-in. Signing in as the same account again keeps what's
  waiting. A table synced by hand, with `sync` alone, is the app's to forget.
- **Push tokens** are kept with the sign-in they were shared with (`keep_token_from` keeps the hash
  of the request's device token). The server's sign-out route forgets them with the device token:
  `account::revoke_token` does it, with the `push-server` feature, as
  `push::server::forget_tokens_from(request)` does, and `revoke_all(user)` forgets all the user's.
  The phone stops receiving pushes as it signs out (`push::unregister`), as far as it can offline.
  `push::server::migrate` adds the `session` column to a table an earlier version made (on MySQL,
  from a new migration that calls it again); tokens kept before then have no sign-in, so the phone
  unregistering, and the push service then saying the token's gone, is what forgets them.
- **Clocks:** each side sends its time with the exchange, and reads the other's times on its own
  clock, so a phone whose clock is wrong (an hour slow, say) still has its edits ordered by when
  they were made.
- **Types:** times are written as date-times in UTC, which Postgres needs; on the server, the
  table's own column types decide the rest (Postgres's booleans take a phone's SQLite 0 and 1).
- **Offline**, changes wait on the phone (`tables::is_waiting`). A table `keep` keeps in step syncs
  as rows change (`changed`), as the phone comes back online, and, with the `background` plugin,
  in the background once it's online; LaraNative's own listener does it. Rows that came dispatch
  `tables::CHANGED`, so screens with `reload_on(tables::CHANGED)` show them.
- **Rows the server changes itself** (an admin's edit, say) set `synced_at` to
  `tables::version()`, so the phones get them.
- **The exchange** is JSON: from the phone, `cursor` (where it's up to), `after` (where it's up to
  among a sync's pages: empty to start at `cursor`), `rows` and `clock`; from the server, `cursor`,
  `rows`, `clock`, and, part way through, `more: true` and `after`, where the next page starts. That's
  its second version. A phone of the first sends no `after` and gets every row at once, as before,
  and a server of the first ignores `after` and answers with every row, which the phone takes as
  the last page, so either can be updated first.
- **Tried on** SQLite, MySQL 8.4 and Postgres 17: Notebook's tests run on each with
  `LARANATIVE_TEST_DATABASE=mysql://…` (or `postgres://…`), hello-go's with `DATABASE_URL`, and
  LaraNative for Go's own `tables` tests on SQLite: two exchanges racing on a row, pages, an
  interrupted sync, and two people signing in on the same phone in turn.

**Laravel Go** has the same: `laranative.com/go/account` (`SignIn`, `Current`, `SignOut`,
`IssueToken`, `TokenUser`, `RevokeToken`, `RevokeAll`, `Migrate`), `laranative.com/go/tables`
(`Sync`, `Keep`, `ChangedHere`, `Watch`, `Forget`, `IsWaiting`,
`Table(..).OwnedBy(..).Columns(..).PageSize(..).Sync(r)`, `Migrate`, and `Listener()` for the
app's listeners), speaking the same exchange's JSON as the Rust, and `laranative.com/go/push`
(`KeepTokenFrom`, `ForgetTokensFrom`, `ForgetUser`). Package `account` can't forget push tokens
itself, as `push` imports it, so the sign-out route calls both:

```go
func SignOut(r *web.Request) *web.Response {
	if err := account.RevokeToken(r); err != nil {
		return web.Fail(err)
	}
	if err := push.ForgetTokensFrom(r); err != nil {
		return web.Fail(err)
	}
	return web.JSON(map[string]any{})
}
```

and `push.ForgetUser(ctx, user)` goes with `account.RevokeAll(ctx, user)`. [hello-go](../examples/hello-go)
has the routes, a token guard (`auth.Via`) and tests.

[Notebook](../examples/notebook) has it all for Laravel Rust: signing in, the guard, a synced
`tasks` table, and its screens (Tasks, with an Account sheet), with tests of each side
(`tests/accounts.rs`, and `tests/phone.rs`, two people signing in on the same phone in turn). Shared rich text, which several people edit at once, is `laranative::sync`'s,
below.

## Updates over the air

`laranative updates` ([the guide](guide/updates.md)) publishes `public/`, `resources/views/` and `lang/` to
the phones that have a release. Everything the phone does is Rust shared by Android and iOS, in
`laranative-runtime`'s `updates` feature, which apps have off until they turn updates on.

| Part | Where |
| --- | --- |
| What an update is, signing one, and checking one | `laranative-catalog`, `updates` (the format) and `updates-signing` |
| Finding, downloading, installing and leaving them | `laranative-runtime/src/updates.rs` |
| Saying a page is up, or can't be | `laranative-runtime/src/update_shim.js`, in the webview while an update is on trial |
| Building the address and key into the app | `laranative-build`, from `native/updates.json`, as `LARANATIVE_UPDATES` |
| Turning them on, and publishing | `laranative-engine/src/updates.rs` |

- **They install as the app starts, before Laravel does.** A release build reads Vite's manifest and
  its templates once and keeps them, so files changed under a running app would leave its pages
  asking for scripts that aren't there. It's also why an update that fails goes back at the next
  start, and not there and then.
- **The files go where the app's own do.** `Bundle` stamps the folder with what's in it: the app's own
  fingerprint, or `update:<id>`. The stamp goes first and comes back last, so an install that's cut
  short is done again. A build with other files has another fingerprint, which leaves every update.
- **An update is for one build number**, as its pages count on that build's routes. `publish` compares
  a digest of the code compiled in (`src/`, `database/`, `native/`, the manifests) with the one each
  release build writes into `native/updates.json`.
- **`lang/` is for builds after 0.3.0.** Those before refuse an update that names a folder they don't
  know, so each release build writes `translations` into `native/updates.json` when its runtime takes
  them, and `publish` leaves `lang/` out for a release without it, and says so.
- **A start is a try.** Two that show nothing leave the update. One in the background doesn't count:
  on Android that start is `background!`'s, which never tries an update, and on iOS it's the whole
  app with its webview out of sight, which the shim says.
- **TLS trusts the certificate authorities built into the app** (`webpki-root-certs`), on every
  platform, as the phone's own need Android's Java to be set up for them first.

`crates/laranative-runtime/tests/updates.rs` starts the notes example as a phone would, a process for
each start, with a web server of its own: an update found, kept, broken, taken back, and outdated by
a new build. `laranative-engine`'s tests publish them.

## Seeing what the app is doing

While `laranative dev` runs, it records what the app does: each request (method, path, status,
time, Inertia or not, where redirects go), each native call and its result, native events, phones
connecting and leaving, the app's log (information, warnings and errors), each build and restart
with the compiler's errors when it fails, and what phones' webviews print to their console
(`console.log`, uncaught errors with their stack, failed loads).

- **The dev console**, at `http://localhost:8000/_laranative` (this computer only), shows it all
  live, and keeps it across the app's restarts: whether the app is building, running or failed,
  the Connect code and an optional APK download code, the connected phone, tabs for
  requests, native calls, the phone's console and logs, details for any entry, and the problems
  seen most explained with what to do. Light or dark, as the computer is.
- **It's a Laravel Rust app with Vue pages**, through Inertia, as `laranative new --vue` makes
  an app's: `apps/dev-console`. The dev server keeps the plumbing (the phone's WebSocket, the app
  behind it, `adb`, `simctl`, the webviews' DevTools) and mounts the console's routes under
  `/_laranative`, behind its this-computer-only checks; the console asks it for the rest through
  `dev_console::DevServer`, which the dev server implements. Its built pages are committed and
  part of the crate, so `laranative` needs no Node: they're unpacked as the console starts, into
  a new folder in the system's temporary directory that only that run made (a random name,
  readable by you only), which goes when it stops. To work on them, `cargo run -p laranative-dev-console` serves
  the console with a stand-in dev server at `http://localhost:8000/_laranative`, and `npm run
  dev` in `apps/dev-console` reloads it as you edit; `npm run build` there before committing
  (`scripts/check` says when the committed build is stale).
- **Devices**, in the console: the phones and emulators `adb` sees, over USB or wireless
  debugging, and the debug apps in them (LaraNative Dev, or your app from `laranative run
  android`). For each:
  - **Preview**: the device's screen, live in the browser, as it is: native screens, pages, the
    keyboard and the system's own dialogs alike. The device films it (`screenrecord`'s H.264,
    which the browser decodes, starting from a screenshot, as only what changes is filmed). Click
    to tap, drag to swipe, hold to press and hold, scroll to swipe, and type while it's selected;
    Back and Home are the device's. Any app on the device, release builds included.
  - **DevTools**: Chrome's DevTools for the webview (Elements, Console, Network, Sources), in
    the version that matches it, without `chrome://inspect`: an app's pages, not its native
    screens, which the console's Requests and Native tabs follow instead.
  - **Open in LaraNative Dev**: connects the device to this dev server, with no QR code to scan.
  - **Install LaraNative Dev**, and **Start** for the emulators set up in Android Studio.
  - **Pair a phone over Wi-Fi**: a QR code for the phone's Settings → Developer options →
    Wireless debugging → Pair device with QR code (Android 11 and later). The phone then shows
    under Devices without a cable, and reconnects by itself while wireless debugging is on.
- **iOS simulators**, on a Mac with Xcode: the simulators booted there (`xcrun simctl list
  devices booted`) show under Devices too, each with **Preview**: the simulator's screen in the
  same panel as a phone's. It's a screenshot at a time (`simctl io screenshot`, as JPEG): a few a
  second while the screen changes, one a second while it doesn't, only the ones that changed
  sent on, and only while the preview is open. (`simctl io recordVideo` writes its movie only
  once it stops, so it can't stream.) It's view only: Xcode's `simctl` has no supported way to
  tap or type on a simulator, so use the Simulator app for that. When the simulator shuts down,
  the preview says so. Only simulators mirror: showing a plugged-in iPhone's screen needs tools
  Xcode doesn't include. Off a Mac, nothing changes.
- **iPhones** plugged in show under Devices by name, with their iOS version and whether
  LaraNative Dev uses the cable, on any computer with `usbmuxd`.
- **Crashes**: a panic in the app is written to `storage/logs/crash.log` in its data, with when,
  where and the backtrace, as the phone's own log is gone by the time anyone asks. The next start
  reports it in the log, keeps it as `crash.reported.log`, and gives it to the app as
  `NativeApp::last_crash()`, to show or send on.
- **On the phone**, LaraNative Dev puts an **LN** button over the app. It shows a red count when
  something failed; tap it for the same requests, native calls and logs. Drag the button to
  either side, out of the way of the app's own (it stays there); pull the sheet down by its top
  to close it, or up to fill the screen.

## Dev mode: run the app from your laptop, on your phone

```
computer                                              phone
  localhost:8000/_laranative  (local console)
  laranative dev on the LAN or USB   ◄── TLS 1.3 ──►  local relay on 127.0.0.1
  ├─ app on a private port                                ├─ WebView and file requests
  └─ Vite on loopback                                     └─ native bridge WebSocket
  laranative::dialog::toast(..) ── Call ───────────►  Dialog.Toast
  #[listener] NativeEvent     ◄── Event ────────────  alert button tapped
  page reloads after listeners ── PageEvent ───────►  `native-event` DOM event
```

1. On the laptop: `laranative dev` in the app. It prints a QR code (also saved as `dev-qr.svg`
   in `~/.laranative/dev/<app>-<hash>/`, see below) and opens the dev console. It owns the port,
   on this computer's network address and on `localhost`, and runs the app behind it, so the
   console stays up while the app restarts, and pages asked for meanwhile wait for it; if the app
   doesn't build, they show the compiler's errors and reload once it's fixed.
2. Install [LaraNative Dev](guide/installation.md#laranative-dev-for-your-phone). For local
   builds, the **Get the app** code downloads the APK. The CLI looks for `LARANATIVE_DEV_APK`,
   then `~/.laranative/dev-client/LaraNative-Dev.apk`, then the checkout's universal debug APK.
   The optional installer route only serves the APK. It cannot serve a preview over plain HTTP.
3. On the phone, select **Scan QR code** in LaraNative Dev and scan **Connect**. The console
   code also works with the phone's camera. The `https://laranative.com/connect#…` fragment
   carries the server address, token, public key and optional starting route. The website
   receives no fragment in its HTTP request. If the browser opens, the page passes these
   fields to the app through `laranative-dev://connect`.
   With the phone plugged in (or paired for wireless debugging), **Open in LaraNative Dev** under
   Devices in the console does the same without scanning.

   The first time, LaraNative Dev asks before it connects: "Connect to 192.168.1.20:8000?", as
   connecting lets the app on that computer use the phone's camera, location, files and the rest.
   A dev server that isn't on the local network (a private, link-local or loopback address, or a
   `.local` name) gets a warning that someone may be trying to get at the phone. LaraNative's own
   demo (`apps/demo`), which LaraNative Dev knows by its key, doesn't, and the phone refuses what
   it has no need of, such as the camera and files. LaraNative Dev
   remembers a fingerprint of the server origin, token and public key. A change to any of them
   requires a fresh approval. The secure storage for a pairing uses that fingerprint too.

   The phone immediately shows that it's connecting, then whether it's waiting for the first
   build or opening the preview. When the app is visible, the phone confirms the connection
   and the desktop console marks the preview ready. LaraNative Dev's home screen lists the dev
   servers it has opened, to open again with a tap (or swipe one away); back from the app's
   first screen, it's there again. While developing, any of the app's native screens loads again
   when it's pulled down, whether or not it's `refreshable` itself.

   While the app rebuilds, LaraNative Dev's banner says what changed; if it doesn't build, the
   banner shows the compiler's first error, with the rest a tap away, until it's fixed. It sends
   what the page prints to its console (logs, uncaught errors, failed loads) to the dev console
   over the Wi-Fi, so the Console tab works without a cable; with one too, each line shows once.
   When LaraNative Dev is older or newer than the dev server, the console says to update it.
4. Edit the frontend (`resources/`): Vite's hot reload updates the page on the phone as you
   save, without reloading it or restarting the app. Edit Rust code: the watcher rebuilds and
   restarts the app. The native screen stays open with its draft and scroll position while the
   phone reconnects, then refreshes in place. Camera, gallery and microphone results that
   finish during a rebuild are sent on reconnect. Web pages reload when the server returns.

To test without a camera, install the matching LaraNative Dev build in a simulator.
Use **Open in LaraNative Dev** under **Devices** in the console for Android. On macOS,
run `cargo tauri ios dev` from `apps/dev-app/native`, then pass the complete QR link to
`xcrun simctl openurl booted`. If iOS asks to open LaraNative Dev the first time, tap **Open**.

The CLI normally stores the project's private key and token in
`~/.laranative/dev/<app>-<hash of its path>/preview-tls.key`. The QR code and cookies in the
same directory are private as well. Restarting preserves the identity. To revoke all pairings
for one project, stop the server, remove its `preview-tls.key`, then restart and pair again.

`laranative dev --port 8001` serves on another
port than 8000. While a phone is connected, `laranative::is_available()` is true for every
request, including from a browser on the laptop. Ctrl+C stops the app, removes the ports forwarded
to phones, and leaves emulators running.

The CLI serves the local browser at `http://localhost:8000`. For phone traffic it accepts
TLS 1.3 on the LAN and the dedicated USB listener. The phone checks the raw public key from
the pairing code before sending credentials. It exposes a local HTTP relay on `127.0.0.1` for
the WebView, WebSocket and file transfers. Every relay connection uses TLS to reach the CLI.
The inner app server uses `LARANATIVE_DEV_URL` to generate links for that local origin.

The WebView opens `/_laranative/session?token=…&to=<page>` through the relay. A valid token
sets the HttpOnly `laranative_dev_session` cookie and redirects to the page. Native requests
can use the `X-LaraNative-Dev-Token` header. The preview and Vite require authorization.
Keep sensitive files out of `public/`. The status route omits build details for unauthenticated
requests. The phone's WebSocket and its file uploads carry the token themselves, and a file the
phone downloads has an address of its own that only that call named, which works once, for ten
minutes. Files stream either way, up to 512 MB each, a few at a time, and within two minutes; one
that doesn't make it is removed, on the phone and the laptop. Each of the dev server's calls keeps
the connection it came on, with that dev server's secure storage and address for files: when the
connection ends, LaraNative Dev stops the calls still running for it, and drops their answers,
rather than send them to a dev server connected since. A Laravel app's routes under `/resources/`
or `/@vite/` would be Vite's while it runs: see below.

`laranative dev` starts Vite on `127.0.0.1` only, and passes `/@vite/`, `/@fs/`, `/@id/`,
`/resources/`, `/node_modules/` and Vite's hot reload WebSocket on to it, behind the same token.
Once Vite has written its address to `public/hot`, `laranative dev` writes `/` there instead, so
pages load Vite's modules from wherever they came from, `localhost` or the phone's address, and
takes Vite's own address out of what Vite sends (asset URLs in CSS and modules). It writes `/`
again if Vite restarts after its settings change. It stops Vite, and removes `public/hot`, when it
stops; phone builds never install a `public/hot`. `--no-hot` builds the frontend instead, and
again before each restart it needs. A Vite already serving the app (from `npm run dev`) has to be
stopped first; `laranative dev` won't use one, as one started with `--host` serves every file in
the app to the network. Inertia's server-side rendering doesn't follow `public/hot` while
`laranative dev` serves Vite this way.

Running the app's `dev` binary on its own (`npm run dev:native` in `examples/notes`) still serves
it to LaraNative Dev, with its QR code, but without the console or device tools. It listens on
this computer's network address and `localhost`, and shows the app to the same callers, with the
same session.

## Quest, the showcase

`examples/quest` is a whole app built on the native features: a checkpoint quest for teams. Every
screen in the app is native (Compose on Android, SwiftUI on iOS), and it builds with no WebView
(`--native-only`). The same app is the website organisers make quests on, and the leaderboard
results go to: its pages, for browsers, are Vue, through Inertia. [Quest's README](../examples/quest/README.md)

| What it does | Features |
| --- | --- |
| Join a quest by scanning the code at its start line; find checkpoints by scanning theirs | scanner |
| Photograph what a clue asks for, kept with the run | camera, as a native event |
| Sing an answer, and play it back | microphone, native audio |
| How far each checkpoint is, and which way; where each was found | geolocation |
| Five minutes left, and time's up, even with the app closed; a tap opens the quest | notifications |
| A buzz for each find, and each wrong answer | haptics |
| Finish, and open organiser mode, with a face or fingerprint | biometrics |
| Results finished offline go to the leaderboard once the phone's back online, even closed | network, background, the queue |
| Share a result; open a server's leaderboard | share, browser |
| Join links that open the app | links |
| Every screen, and a clock that ticks on the phone | native screens (`countdown`) |
| The settings screen: results waiting, the phone, biometrics | device, system |
| Organiser mode on the phone: a quest made a checkpoint at a time, its codes as PNG | native screens, geolocation |

Follow the [QR quickstart](../README.md#get-started) to preview Quest. To play it with Laravel on
the phone, open a terminal in `examples/quest` and install the app on a connected phone:

```sh
laranative run android
```

## Status (8 December 2026)

| Platform | Result |
| --- | --- |
| `scripts/check` | Pass: Clippy with warnings as errors, 90 Rust tests, both example frontends (types and build), and the bridge plugin's Kotlin. The tests cover: pages and assets with no port, Inertia form save, CSRF rejection of other origins, data and key kept across launches, a native event reaching the app's `#[listener]`, the no-bridge fallback, and the dev server with a simulated phone over a real WebSocket. |
| Linux desktop (WebKitGTK) | The notes page loads, saves and deletes. Laravel boots in about 150–180 ms (debug build). |
| Android emulator (Pixel 8, API 36, x86_64) | The notes page loads, saves, deletes, and keeps its data after the app is killed. Boot: 2.1 s on first launch (installs files, creates the database), about 0.2–0.8 s after (debug build, software GPU). Debug APK is 127 MB; release not measured yet. |
| Android native features | Device info and battery from `Device.GetInfo` / `Device.GetBatteryInfo`; a Snackbar toast on save (`Dialog.Toast`); "Clear all" opens a native alert (`Dialog.Alert`), whose answers come back as events that the app's listener acts on, after which the page reloads. |
| Dev mode (emulator → laptop over the LAN) | The connect link opens LaraNative Dev (cold start and while running); the page loads from the laptop; device info comes from the phone; saving shows the phone's toast and writes the laptop's SQLite; the clear alert's answer runs the laptop's listener and reloads the phone's page; editing a Rust file restarts the server and the phone reconnects and reloads. |
| Dev mode on a real phone (OPPO Reno14 Pro 5G, ColorOS) | The standalone app cold-launched into Places. The Mast preview opened Places and the native Phone screen over a manually forwarded USB connection. |
| The earlier showcase in dev mode (emulator) | Location (via the geolocation module), a photo from the emulator's camera uploaded to the laptop and thumbnailed by the queue, a voice note, the vault (key in the Keystore, note sealed in SQLite), the radar, share, copy, the in-app browser, a reminder notification that arrives a minute later, the delete confirmation, and scanning cancelled with back. Biometrics reports "not set up" (no fingerprint enrolled). |
| The earlier showcase as its own app (emulator, `laranative run android`) | Laravel inside the app; location and haptics through their modules; a photo from the camera kept and thumbnailed by the in-app queue; a reminder that, tapped, opens its waypoint, with the app open or stopped; the Phone page reporting push as needing Firebase. |
| iOS simulator (iPhone 17 Pro) | LaraNative Dev opened the QR link and rendered the earlier showcase's SwiftUI screens. |
| Encrypted previews (Android 16 emulator, 21 December 2026) | Upgraded 0.1.2 to 0.1.3, rejected a legacy link and an incorrect server key, opened Gallery over the network and adb reverse, used a native control and reconnected after restarting CLI 0.2.0. |
| Legacy LaraNative Dev through USB (emulator, before 0.1.3) | A code whose Wi-Fi address didn't answer fell back to USB (`adb reverse`, after the dev server proved it held the token): the notes page loaded from 127.0.0.1, with the phone's device info, and a note saved. The console's Open in LaraNative Dev connected through adb; stopping the dev server removed the reverse. |
| Links (emulator) | `waypoint://about` started Waypoint on the Phone screen; a link while it ran pushed the Vault; an https link (App Link filter, explicit intent) started it on Waypoint sync. |
| The earlier showcase's walk-throughs on iOS (`scripts/e2e --ios`, iPhone 17 Pro simulator, iOS 26.5, on the Mac builder) | Pass, with the same flows: drop, fill in, save and delete on SwiftUI screens; save one with the server out of reach, then once the SSH tunnel opens it arrives exactly once. Links: `waypoint://vault` while running pushed the Vault, `waypoint://about` started it on Phone. The background task registers at launch; the simulator has no background tasks, so `when_online` quietly isn't scheduled there. |
| Streamed responses (emulator) | The notes page's clock, server-sent events from Laravel inside the app, updated every second through the IPC channel; a streamed `fetch` got its first event in 0.1 s and the next a second later, and aborting raised `AbortError`. In dev mode, through `laranative dev`, the same page streamed from the laptop. |
| Plain HTML forms (emulator) | A form without JavaScript of its own, `requestSubmit()` and `form.submit()` each saved a note with its body and landed on `/`; Inertia's form still saved once. |
| LaraNative Dev's design (emulator) | Dark and light: the adaptive launcher icon, the connect screen, a connection's steps falling back to USB, the inspector, the reconnecting banner and a failed connection with its actions. |
| iOS simulator, more | The notes page's clock streamed through the shim in WKWebView. The earlier showcase's vault opened with Face ID (enrolled and matched with BiometricKit's simulator notifications). A push faked with `simctl push` didn't show, even with notifications allowed: push needs a real iPhone. |
| Background sync (emulator) | A waypoint saved in airplane mode, the app left and its process killed: 4 s after the network came back, WorkManager started Laravel without the app's screens (107 ms) and the server had the waypoint, once. |
| The earlier showcase's walk-throughs (`scripts/e2e`, emulator) | Pass: drop, fill in (the validation error first), save, open and delete a waypoint, all on native screens (41 s); save one in airplane mode, nothing reaches the server, then back online it arrives exactly once, sent as the phone reports the network back (about 70 s). |
| Quest walk-throughs (`scripts/e2e`, emulator, 7 December 2026) | Pass, on Vue pages in the webview: the starter quest started as a team, its riddle wrong then right, finished with no biometric set up, and placed first (58 s); a quest joined by its code from the Quest server on the laptop, its riddle solved, finished in airplane mode with nothing reaching the server, then back online its result reached the leaderboard exactly once (about 2 min). |
| Quest on native screens, with no WebView (`laranative run android --native-only`, emulator, 7 December 2026) | Pass: every walk-through (`scripts/e2e`), on Compose screens: the starter quest, and a quest joined from the Quest server, finished in airplane mode, whose result reached the leaderboard exactly once back online. With no WebView process: the scanner (LaraNative's CameraX and ML Kit) opened and cancelled; a photo from the camera arrived as `PhotoTaken` and the screen reloaded with it (`reload_on`); a checkpoint made "here" in organiser mode was "here" when played (geolocation); the time-limit reminders were scheduled; the countdown ticked; a join link opened its quest, from a cold start and while running. Push wasn't part of this run. |
| `laranative new`, native first (emulator, 7 December 2026) | A Laravel Rust app from the skeleton's newest 0.1 release, on a welcome screen with no frontend: its tests pass, and `run android --native-only` opened the screen with no WebView process. A Laravel Go app from `laravel new --go`: `go vet` and its tests pass (against Postgres, as its skeleton's tests need). |
| Plugins as crates, one registry (9 December 2026) | On the Android emulator (`--native-only`): Gallery and Quest each started with only their own plugins, found by `ServiceLoader`, and each APK carried only their libraries (Gallery MapLibre, Media3, Billing and Play's review, none of CameraX, ML Kit, Firebase or AndroidX biometric; Quest the reverse). The example battery saver plugin answered on Gallery's phone screen, and its event reloaded the screen as Battery Saver went on and off; Gallery's map and video came from their plugins; the scanner's camera opened over Quest and the back button cancelled it; finishing a quest went through biometrics, and starting one scheduled its reminders; Play Billing answered the purchases plugin. R8 kept every plugin in Gallery's release build. On the iPhone 17 simulator, through the app's build script: Gallery and Quest linked only their own plugins' Swift and registered them; the battery saver answered, the App Store's rating request showed, and Quest's starter walk-through passed, its reminders scheduled and then cancelled. |
| LaraNative's own modules, no Tauri plugins (8 December 2026) | Quest, every walk-through (`scripts/e2e`), on the Android emulator built with its WebView and with none (`--native-only`), and on the iPhone 17 Pro simulator (iOS 26.5, on the Mac builder) with none: on iOS the screens in a window of their own, with no WebKit process. The scanner, biometrics (on iOS, the passcode, as the simulator has no face enrolled), geolocation, haptics and notifications through LaraNative's Kotlin and its Swift modules. |
| Notebook on Android (`run android --native-only`, emulator, 8 December 2026) | Pass, with no WebView: a note written with a heading, a bulleted list continued with Enter and ended with Enter on an empty item, bold, a numbered list and italic; it synced to a Notebook server on the laptop (`adb reverse`), and a line another phone added there (`note:append`) appeared in the open note within seconds, keeping the cursor and the bold being typed. Edits made at the same moment on both phones both stayed. An edit made offline waited on the phone, said so, and merged once the server was back. Push built in, and answered `NOT_CONFIGURED` with no Firebase project. |
| Notebook on iOS (`run ios --native-only`, iPhone 17 Pro simulator, iOS 26.5, on the Mac builder, 8 December 2026) | Pass, the same walk-through on SwiftUI screens: the editor (TextKit 1, drawing the lists' bullets and numbers), saving as it's typed, synced through an SSH tunnel to the laptop's server; the other phone's line arrived in the open note, and the iPhone's typing at the same moment stayed too. `run ios` builds for the simulator with no development team. |
| Screen templates, settings and commands (Android emulator and iPhone 17 Pro simulator, 8 December 2026) | Gallery's screens as templates make the same JSON their builders did, each screen and state compared; its walk-throughs pass on `run android --native-only` and `run ios --native-only`, the templates carried by the app. `NATIVE_APP_VERSION=0.2.0 NATIVE_APP_VERSION_CODE=2 APP_NAME="Gallery Demo"` built an APK of version 0.2.0, build 2, labelled Gallery Demo, installed over build 1000. `cargo run -- laranative:dev` served the app from its console, and `laravel laranative:plugin list` ran through Laravel's CLI. |
| LaraNative Dev built with LaraNative, the dev console in Vue (Android emulator, 8 December 2026) | LaraNative Dev's home screen is its own Laravel app's, a template, inside it. A link that isn't a dev server's code was refused under its field; a pasted link (and one that opened the app) connected, and Gallery opened from the laptop; back from Gallery's first screen, the home screen listed the dev server as recent, and a tap opened it again; a swipe forgot it. Scan opened LaraNative's scanner; the camera refused, the screen said so with Open app settings. The dev console, Laravel Rust with Vue pages, showed the phone connecting, its taps and screens live, its webview's preview and the emulator's actions. |
| Updates over the air (`scripts/e2e-updates`, Android 16 emulator, 24 December 2026, and an iPhone 17 Pro simulator with iOS 26.5, on CI, 26 December 2026) | Pass on both, for an app with Vue pages and one with React: an update arrived with the next start and stayed; one whose page broke said so, and the start after had the one before it, without downloading the broken one again; `updates revert` went back to the app's own files, and another update came after it. On Android, a release build (0.1.2, signed with the debug key) took one as well, downloading only the files that changed, and `publish` refused while the app's Rust wasn't what was released. A new build left the last one's update behind. Over HTTPS, an expired certificate and a self-signed one were refused. Not tried yet on an iPhone itself, or in a release build for iOS. |
| HTTPS from an app's Rust (Android 15 and 16 emulators, 26 December 2026) | `laravel::http::client`, in a debug build and a minified release build: servers with certificates from Let's Encrypt, Google, Sectigo, SSL.com and DigiCert answered; expired, self-signed, wrong-host and untrusted ones were refused, each for its own reason, and a revoked one in the debug build, which allows plain HTTP. The release build called one in the background too, with the app closed. In 0.2.0, every one of these calls panicked. |
| A Laravel Go app on Android (hello-go, Android 16 emulator, 26 December 2026) | Builds, installs and shows its page. Since 0.1.1 the phone's SQLite driver hadn't compiled, which nothing here noticed, as only a phone's build has it; `scripts/check` looks at it now, where there's an NDK. |
| Out and about (Gallery with no WebView, Android 16 emulator, 27 December 2026) | Pass, with every walk-through of Gallery's (`scripts/e2e-gallery`): each move on the screen as the phone made it, the phone's location left alone while the app was away and followed again once it was back, how long that was, the torch lit, a black screenshot and no picture in the recent apps while it's private, and a PDF in the phone's viewer with Gallery back after it. A daily reminder showed, once, within five minutes of its time, and set its next for the day after; it was set again as the app opened after a force stop, and moved with the time zone. A weekly one was set, and hasn't been waited for. Previewed in LaraNative Dev 0.1.4 from CLI 0.3.0, the same, with the PDF sent from the laptop; and leaving the preview put out the torch, and stopped the privacy screen and following the phone. |
| Out and about (Gallery with no WebView, iPhone 17 Pro simulator with iOS 26.5, in CI, 27 December 2026) | Pass, with every other walk-through of Gallery's: each move on the screen as the phone made it, how long the owner was away, a PDF in the phone's viewer with Gallery back after it, and a reminder set for every day, then for Mondays in its place, then for none. While it's private, nothing of the screen showed behind iOS's question about notifications, and it was back once that was answered. No simulator has a torch, and none of it has been on a real iPhone. |
| Laravel 0.7 (Android 16 emulator, projects made by Tauri's CLI 2.13.1, 29 December 2026) | Pass: new apps in Laravel Rust and Laravel Go open on their welcome screens. The Rust one, with a `lang/es.json` and `APP_LOCALE=es`, showed its text in Spanish; an update over the air changed the translation at the next start but one, and `laranative updates revert` took it back. `scripts/e2e-updates` passes for an app with Vue pages. |
| Real phones, through BuildBridge | The earlier showcase's test build, built and signed by BuildBridge, installed and ran on an OPPO Reno14 Pro 5G and an iPhone 11: Laravel inside the app, the native Places and Phone screens, and on iOS the visible screen setting light or dark. |
| An iPhone's cable (LaraNative Dev 0.1.4 with 0.1.5's changes and Gallery, iPhone 11 with iOS 27.2.1, 31 December 2026) | Pass. With the phone's Wi-Fi off, a scanned code connected over USB and Gallery's screens opened and saved. It reconnected by itself after a drop, and 17 seconds after the cable, out for 9 seconds, was put back. The dev console listed the phone by name. The phone was on a Mac's `usbmuxd`, reached from `laranative dev` on Linux with `USBMUXD_SOCKET_ADDRESS`: Linux's own `usbmuxd` and Windows weren't tried. |
| LaraNative Dev 0.1.5 on Android (Gallery, Android 16 emulator, 31 December 2026) | Pass: a code connected over the network, and one whose address didn't answer connected over `adb reverse`. The dev console had the phone's name both times. |
| LaraNative Dev 0.1.6 on Android (the live demo and the notes example, Android 16 emulator, 1 January 2027) | Pass: **Try the demo** opened it over the internet, and the website's link asked the demo's own question. A new font size, which restarts the activity, kept the demo's tabs, an open sheet and the connection, and a page of the notes example. With the emulator drawing on the computer's Intel graphics, that page was blank after 9 of 32 restarts until something on it changed: its graphics translator couldn't load a program. With `-gpu swiftshader_indirect`, it was drawn all 33 times. The signed bundle sent to Google Play did the same over the version before it, and leaving the demo went back to LaraNative Dev's home screen each time. A real phone wasn't tried. |
| LaraNative Dev 0.1.6 on an iPhone (the live demo, iPhone 17 Pro Max simulator with iOS 26.5, 1 January 2027) | Pass: **Try the demo** opened it over the internet, with both tabs and its sheet, going back left it, and the website's link asked the demo's own question. A real iPhone wasn't tried. |

## Running it

Rust 1.99 is pinned in `rust-toolchain.toml`. Before a commit, run `scripts/check` (about ten
minutes from cold; `--quick` for Clippy and the Rust tests alone).

Laravel Rust is a big compile. `scripts/check` and `scripts/e2e` build with a memory limit
(`scripts/capped`, Linux with systemd): what's free, less 1 GiB, up to 14 GiB, and 6 Cargo jobs. A
build that runs out stops by itself and says so, instead of the kernel stopping something else,
such as an emulator, a VM or the editor. Use it for builds of your own too:
`scripts/capped cargo build`, or `LARANATIVE_BUILD_MEMORY=8G CARGO_BUILD_JOBS=4 scripts/capped ...`.

Quest's walk-throughs run on an Android emulator or phone, or an iPhone simulator on a Mac, with
[Maestro](https://maestro.mobile.dev) (`examples/quest/.maestro`, the same flows for both),
against a Quest server of their own on this computer:

```sh
scripts/e2e --device emulator-5554 --build   # build and install Quest, then walk through it
scripts/e2e --flow offline                    # just one: starter-quest or offline
scripts/e2e --ios <simulator UDID> --mac <ssh host>   # on the Mac's simulator, over SSH
```

`starter-quest` plays the quest every phone has, on its Vue pages: starts it as a team, gets the
riddle wrong, then right, and finishes, first on the phone's own leaderboard. `offline` joins the
server's demo quest by its code, solves its riddle, finishes with the server out of reach, checks
nothing arrived, brings it within reach and passes once the leaderboard has the result exactly
once. On Android "out of reach" is airplane mode, and the phone reaches the server through
`adb reverse`. The simulator has no airplane mode, so the server is just unreachable until an SSH
tunnel gives the Mac its port.

`scripts/e2e-updates` does the same for [updates over the air](#updates-over-the-air), with an app it
makes itself (`--react` for one with React pages): an update that arrives and stays, one that breaks
its page and is gone back from, `updates revert`, and another after it.

```sh
scripts/e2e-updates --device emulator-5554
scripts/e2e-updates --ios <simulator UDID>    # on the Mac itself, from a checkout there
```

`scripts/e2e-gallery` builds Gallery with no WebView and goes through every flow in
`examples/gallery/.maestro`: each kind of screen, and the phone's own features (`outside`).

```sh
scripts/e2e-gallery --device emulator-5554
scripts/e2e-gallery --installed --flow outside   # just one, with the Gallery that's there
scripts/e2e-gallery --ios <simulator UDID>       # on the Mac itself
```

CI goes through Gallery on an Android emulator for each push to `main`, where it also starts the
release build of an app `laranative new` has just made. Started by hand (`gh workflow run ci.yml
--ref <branch>`), it does the iPhone's too: Gallery, and updates over the air with Vue's pages and
then React's, which takes over an hour.

For the simulator, the Mac needs Xcode, Maestro with a JDK (`MAC_JAVA_HOME` if `java_home`
doesn't know it) and Quest's debug build installed: `laranative run ios` in `examples/quest` there
builds and installs it. `E2E_SSH_OPTIONS` passes
ssh options, such as a key and port. Maestro can't drive a real iPhone.

```sh
# Frontend (once, and after frontend changes; the phone app embeds public/ at compile time)
cd examples/notes && npm install && npm run build && cd ../..

# The tests: the notes app, in-process, with no port; and the dev server with a simulated phone
cargo test -p laranative -p laranative-dev-protocol -p laranative-runtime --features laranative-runtime/dev

# Desktop (Linux needs webkit2gtk-4.1)
RUST_LOG=info,laranative_runtime=debug cargo run -p notes-native

# Android (needs ANDROID_HOME, NDK_HOME, JAVA_HOME)
cd examples/notes/native && cargo tauri android build --debug --apk --target x86_64

# LaraNative Dev for phones: a release build (arm64, about a third of the debug build's size)
# into ~/.laranative/dev-client/, which `laranative dev` offers phones ("Get the app", or
# Install LaraNative Dev under Devices). `--target aarch64 --target x86_64` for phones and emulators.
laranative dev-app build

# LaraNative Dev's debug build, for phones (arm64) and the emulator (x86_64); then `adb install -r <apk>`
cd apps/dev-app/native && cargo tauri android build --debug --apk --target aarch64 --target x86_64

# Dev mode: the notes app, its dev console and device tools, restarting on changes
cd examples/notes && cargo run -p laranative-cli -- dev
```

Debug builds of the notes app evaluate `LARANATIVE_EVAL` in the page after three seconds, for
smoke tests.

The notes app still runs as a normal server too: `cd examples/notes && cargo run -p notes` (needs
a `.env` with an `APP_KEY`; `cargo run -p notes -- key:generate`).

## Gotchas found along the way

- **On phones, a stream ends only when the shell says so.** Tauri (2.13) keeps every IPC channel
  there, so native plugins can reach it, and a channel's end never reaches the page. A streamed response that ended left the page waiting: the stream
  command now says `{ end: true }` itself after the body's last part, and the shim closes the body
  then. Rust apps' streams that end, such as `useStream`'s, needed it as much as Go's.

- **Plugins must be direct dependencies.** A Tauri app must depend on `tauri-plugin-laranative`
  (and any other Tauri plugin with Android code, such as `tauri-plugin-deep-link`) directly, not
  only through `laranative-runtime`. Cargo passes `links` metadata only to direct dependents, and
  without it `tauri-build` leaves the plugin's Android library out of the Gradle project, silently.
  The same goes for LaraNative's plugins' crates, which `laranative plugin add` puts in
  `native/Cargo.toml` for that reason; and on iOS, the app's build script links their Swift from
  what their build scripts say, which it hears only from its own crate's direct dependencies.
- **A crate's unused dependencies aren't linked.** Rust links only the crates its code names, so
  a plugin crate that nothing calls can't carry its Swift into an iOS app by itself: the app's own
  build script (`laranative_build`) builds and links each plugin's Swift package into the app's
  library, with the list of their entries, which the bridge's Rust calls.
- **Gradle projects included from an init script don't see the root build's Android plugin**
  (Gradle 8.14, AGP 8.11): `plugins { id("com.android.library") }` fails to resolve there, while
  the same project included from the settings, as Tauri's build includes plugins, builds.
  `scripts/check` applies `scripts/plugins.settings.gradle` from the settings instead.
- **Local network permission.** Android 17 blocks an app's traffic to the local network until it
  holds `ACCESS_LOCAL_NETWORK`, shown in Settings as "Nearby devices", and some phones (OPPO
  ColorOS) enforce it earlier, even for apps targeting Android 16. Blocked connections just time
  out, while Chrome on the same phone works. LaraNative Dev declares the permission (Tauri only
  declares it in debug builds), asks for it before connecting whenever the system defines it
  (`NativeBridge::local_network_access`), and offers "Open app settings" when it's denied.
- **Two Tauri mobile apps can't share a target directory.** Tauri's build script writes
  `TauriActivity.kt` for one app's package and doesn't rerun when the package changes, so the
  second app's Android build fails to find it. `apps/dev-app/native/.cargo/config.toml` gives
  LaraNative Dev its own (`target/dev-app`).
- **Moving the project** leaves absolute paths in cached build-script output (Tauri plugins'
  permission files, `CARGO_MANIFEST_DIR`). After a move, `cargo clean` the affected packages, or
  everything.
- **`serde_json`'s `arbitrary_precision`.** Something in Laravel Rust's dependencies turns it
  on, and then floats inside internally tagged or flattened messages can't be read back. The dev
  protocol sends durations as whole microseconds (`duration_us`) for that reason.
- **HTTPS from Rust needs Java on Android.** reqwest checks certificates with
  `rustls-platform-verifier`, which panics unless it's told where Java is first, and calls a Kotlin
  class it expects in the app. The bridge plugin does both as it starts, and before background work
  (`Https.kt`, `laranative-runtime`'s `https.rs`), with the crate's Kotlin kept in the plugin
  (`CertificateVerifier.kt`). Set up as the crate says, without its list of 380 hosts allowed plain
  HTTP, it works in a debug build and calls every Let's Encrypt and Google certificate revoked in a
  release build, which can't fetch the lists of those that are; so ours refuses only what Android says
  is revoked. The crate, its Kotlin and `laranative-build`'s `VERIFIER` go together: when Cargo takes a
  new version, a test fails until they do, and an app whose `Cargo.lock` has another is warned as it
  builds.
- **wry's Android main pipe can crash a slow phone.** Asking the webview for its URL
  (`window.url()`) times out on a busy phone, and the late answer panics inside wry. LaraNative
  Dev tracks which page is showing from page loads instead, and sends the inspector its entries in
  batches every 250 ms rather than one script per entry.
- **Chrome blocks Google's hosted DevTools from reaching `localhost`.** A webview names the
  DevTools that match its version, on `chrome-devtools-frontend.appspot.com`; opened from there,
  their WebSocket to this computer fails with `ERR_BLOCKED_BY_LOCAL_NETWORK_ACCESS_CHECKS`. The
  console serves them from its own address instead, fetched once per version into
  `~/.laranative/devtools/`.
- **A webview's DevTools socket answers HTTP/1.1 only.** An HTTP/1.0 request to `/json/list`
  gets no answer at all.
- **Hand edits in `apps/dev-app/native/gen/android`**, which Tauri's config can't express:
  keep `usesCleartextTraffic` false and reference `@xml/network_security_config` from the manifest.
  The base policy denies cleartext. The only exceptions are `127.0.0.1`, `laravel.localhost` and
  `tauri.localhost`, each with `includeSubdomains="false"`. The manifest declares
  `ACCESS_LOCAL_NETWORK`, and the theme's `windowBackground` is the connect
  screen's (`values*/colors.xml`), so it doesn't flash white first. Reapply them if the project is
  regenerated; its icons come from `apps/dev-app/native/icons/source` (`cargo tauri icon`).
  (`laranative dev-app build` adds its own: release builds signed with the debug key, or with the
  upload key `LARANATIVE_UPLOAD_KEY` names for `--store`. [`publishing.md`](publishing.md).)
- **LaraNative Dev's Xcode project, `apps/dev-app/native/gen/apple`, is kept too**, for what Tauri
  leaves out of one it makes (`cargo tauri ios init`): `PrivacyInfo.xcprivacy`, in `project.yml` and
  the Xcode project, and its icons, from `icons/ios`. `laranative` adds both to an app's, but LaraNative
  Dev isn't a Laravel app, so Tauri builds it alone. `ARCHS` is changed too: Tauri writes `arm64` on
  Apple silicon, and `x86_64` as well on an Intel Mac, whose project then fails to link for a simulator
  on Apple silicon (`library 'app' not found`). Ours takes the Mac's own. A test checks all three.
- **LaraNative Dev's release build keeps its webview inspectable**, or the dev console couldn't
  preview it or open DevTools on it. On Android that's Tauri's `devtools` feature. On iOS the feature
  also sets `developerExtrasEnabled`, which is private, and App Review can refuse an app for that, so
  the app sets `WKWebView.isInspectable` itself.
- **A Swift package's privacy manifest doesn't reach the app.** Tauri links each package as a static
  library, and leaves its resources behind. So the manifest is the app's own file,
  `native/PrivacyInfo.xcprivacy`, which `laranative` makes from its template and lists in the Xcode
  project. A build warns if the app's leaves out a reason LaraNative's code needs.

- **A stopped app's tapped notification came as a new intent nobody heard.** Android keeps an
  app's task after stopping its process, and brings the task back for the tap: the activity
  starts with its old intent and gets the notification's as a new one, a second before LaraNative
  registers the plugins that read it. `laranative` adds `setIntent(intent)` to the app's
  `MainActivity.onNewIntent`, so plugins that load later read the newest intent.
- **Tauri's plugins start with the WebView.** On Android and iOS alike, most set themselves up
  as the WebView loads (`load(webview:)`), so an app with none never had them: the scanner,
  biometrics, notifications and push. Their native code is LaraNative's own now, which doesn't
  wait. (`tauri-plugin-notifications` 0.4 also dropped scheduled notifications with an `extra` on
  Android.)

## Known gaps

- On Android, HTTPS from an app's Rust doesn't find out that a certificate has been revoked, unless the
  app allows plain HTTP, where certificate authorities say so. Android's own HTTPS doesn't either.
- The tab bar, sheets, search, rows a page at a time, grids, prompts, message buttons, Markdown,
  maps, video, and the pickers, calendar, screen and store functions (8 December 2026) were tried
  on the Android emulator. CI builds their Swift, but not all of them have been tried on an iPhone or
  its simulator.
- Purchases connect to Google Play's Billing on the emulator, which answers that its Play Store
  has no account signed in; buying needs a signed-in Play account and products in Play Console
  (or App Store Connect, or a StoreKit configuration in Xcode). Saving to Photos needs Android 10.

- Keep the Connect code private. The encrypted connection covers the phone preview. The
  local browser console, optional APK download and your own API have separate transports.
- With no WebView (`--native-only`), links that open the app on Android come through LaraNative's
  own Kotlin, as the deep-link plugin's start with the WebView; on iOS they come as the app's own.
- Push is built and runs without a Firebase project on Android (`push::register` says
  `NOT_CONFIGURED`), but hasn't been tried with one yet, nor with APNs on a real iPhone.
- On iOS, a long text standing on its own on a screen (not in a section or card) is drawn a little
  wider than its row, and its edges are clipped, though its frame is right. Seen on the iPhone 17
  Pro simulator on iOS 26.5 with no WebView; not yet tried with one.
- The camera and microphone are in every app's code, though only the apps that add them ask for
  them; on iOS they'd be better as plugins too, as the scanner is.
- iOS builds and runs. The earlier showcase app, built and signed by BuildBridge on its macOS
  builder, ran on an iPhone 11, and LaraNative Dev runs on the iPhone simulator. Face ID works on the simulator;
  the camera, microphone, scanner and push need a real iPhone and haven't been tried yet, and
  iPhones can't install LaraNative Dev until it's on TestFlight. Desktop has no bridge functions, so `laranative::is_available()` is
  false there.
- Native calls from a page render cost a round trip each. `laranative::device::info()` is asked
  once and remembered (forgotten when another phone connects in dev mode); battery, network and
  the rest are asked each time.
- On Android, request bodies go over IPC as base64. Measured on the emulator: about 40 ms a
  megabyte (8 MB in about 0.4 s; 128 MB in about 5 s), no slower than posting the bytes themselves
  through a WebMessageListener, which was tried and taken out for that.
- A webview gets a custom scheme's response whole, so responses that stream go over IPC instead
  (`stream_shim.js`): `fetch` with `Accept: text/event-stream` (Laravel's `useStream`) or an
  `X-LaraNative-Stream` header, and `EventSource` (`useEventStream`), get the head, then each piece
  as the app writes it, through a Tauri channel. Other responses are buffered, so a download can't
  show its progress.
- Scheduled tasks run while the app is open: the ones due as it starts, then each minute, through
  `schedule:run` in the app's process (closures, jobs and the app's commands; `exec` and `shell`
  tasks need processes a phone doesn't give apps). Ticks repeat while it runs, as on a server:
  the runtime starts them as `serve` does, through Laravel Rust's core, which doesn't re-export
  that yet (worth a public API upstream).
- Queued jobs run while the app is open (an in-process worker on the database queue). With the
  `background` plugin, `laranative::background::when_online()` asks for time in the background
  once the phone is online, even with the app closed, and the app's listeners get
  `laranative::background::RUN`, then its queued jobs run. Android starts Laravel without the app's
  screens for it (WorkManager), so only secure storage, the network and the device answer native
  calls then. iOS runs it when it suits the battery (a processing task), which may be hours, and
  never on the simulator. Quest sends results finished offline this way.
- `NativeApp::start` uses `laravel::testing::MakesConsoleRequests` to run migrations, because the
  migrator isn't public. Worth asking upstream for a public API.
