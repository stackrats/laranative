# Installation

What your computer needs to build LaraNative apps, and how to install the `laranative` command and LaraNative Dev.

## What you need

| For | You need |
| --- | --- |
| Every app | Rust 1.99 or later, installed with rustup, and Git for downloading the Laravel Rust skeleton |
| Android | Android Studio, for the Android SDK, the NDK and a JDK |
| The phone app's build | The Tauri CLI, version 2: `cargo install tauri-cli --version "^2" --locked` |
| Web pages | Node.js and npm |
| Laravel Go apps | Go 1.27 or later, and Laravel's CLI |
| iOS | A Mac with Xcode |

An app on native screens alone needs no Node.js.

## The laranative command

Install the `laranative` command from crates.io and check your setup.

```sh
cargo install --locked laranative-cli
laranative --version
laranative doctor
```

`laranative doctor` checks Rust and its Android targets, the Tauri CLI, the JDK, the Android SDK and NDK, Node.js, and the phones and emulators connected. For anything missing, it says how to fix it. It finds the SDK, the NDK and a JDK (Android Studio's own counts) where they're usually installed, so `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME` don't need to be set.

For an app with no web pages, `laranative doctor --native-only` leaves Node.js out.

## LaraNative Dev, for your phone

Install [LaraNative Dev from Google Play](https://play.google.com/store/apps/details?id=com.laranative.dev) to preview your app on Android. Check the version at the bottom of its home screen.

**CLI 0.4.2 pairs with LaraNative Dev 0.1.5 or later.** The phone verifies your computer's key and encrypts previews over Wi-Fi and USB. When upgrading, update both tools, restart `laranative dev` in your project and scan a fresh **Connect** code. [Older codes won't work](dev-mode.md#troubleshooting).

LaraNative Dev 0.1.4 works with CLI 0.4.2 too, but the dev console calls the phone "A phone". So does 0.1.3, which is also without what 0.3 added on the phone: the torch, opening a file, the privacy screen, hearing the app being left and opened, following the phone as it moves, and notifications that come round. Asking it for one is a `FUNCTION_NOT_FOUND` error, and a notification that comes round shows once, straight away. They work in a build of your own app whichever you have.

If your phone still has 0.1.2 and Play doesn't offer the update yet, use `laranative run android` to install your own app on a connected device, or build the matching companion yourself.

Check [LaraNative Dev downloads](https://laranative.com/#download) for iPhone availability. On a Mac with Xcode, you can also [run LaraNative Dev on the iPhone simulator](dev-mode.md#the-iphone-simulator).

### Building the Android companion

Run the build from a [LaraNative checkout matching your CLI](https://github.com/stackrats/laranative/tree/v0.4.2).

```sh
cargo run --locked -p laranative-cli -- dev-app build
```

By default, the command builds an arm64 APK and saves it in `~/.laranative/dev-client/` for `laranative dev` to serve. Add `--target aarch64 --target x86_64` to support both arm64 phones and x86_64 emulators.

The local APK uses a debug signing key, so Android won't install it over the Google Play version. Use an emulator or a separate test device to keep your Play installation and saved servers intact.

If the CLI was built from that checkout, `laranative dev --build-client` builds the APK before showing the install code. [Dev mode](dev-mode.md#connecting-a-phone) explains how to install it.

## Upgrading an existing app

Updating the CLI leaves your project's dependencies unchanged. LaraNative 0.4 targets Laravel Rust 0.7 and Laravel Go 0.7. Follow the [release notes](https://github.com/stackrats/laranative/releases) and the upgrade guide for each Laravel version you cross.

- **Rust apps** should update `laravel-rust` to `0.7` and the LaraNative crates in `Cargo.toml` and `native/Cargo.toml` to `0.4`, including the build crate, runtime, Tauri bridge and first-party plugins. A `config::app::App` your code writes out in full has a new field, `asset_url`. See [upgrading Laravel Rust](https://laravel.com/rust/docs/upgrading).
- **Go apps** should update `go.laravel.com` to the 0.7 series and `laranative.com/go` to `v0.4.2`. Update the LaraNative crates in `native/Cargo.toml` as above. Compare a `numeric.Decimal` with `Equal`, as `==` no longer compiles, and panics between two `any` values that hold one. See [upgrading Laravel Go](https://laravel.com/go/docs/upgrading).

If your `.env` sets `ASSET_URL`, your website's pages now load their built assets from there. The phone app and `laranative dev` leave it out: a phone carries its own.

Coming from an earlier LaraNative, also follow the release notes of [0.3](https://github.com/stackrats/laranative/releases/tag/v0.3.0) and [0.2](https://github.com/stackrats/laranative/releases/tag/v0.2.0). From before 0.3, a few models' tables have new names by default, such as `feedback` for `Feedback`, so name the old table on the model if yours is one: the phones that have your app have the old one.

Run your [tests](testing.md), then try a fresh preview and a build of your own app.

## The commands in your app's console

Once LaraNative is in a Laravel Rust app, its commands are in the app's console too, named `laranative:*`, as Horizon's and Reverb's are. LaraNative's service provider, which `laranative install` adds to `src/app.rs`, adds them:

```sh
cargo run -- laranative:dev
laravel laranative:run android --native-only
```

| Command | Does |
| --- | --- |
| `laranative:dev` | Serves the app for LaraNative Dev, and opens the dev console |
| `laranative:run` | Builds the app and runs it on a phone, an emulator or a simulator |
| `laranative:build` | Builds a release, for the stores |
| `laranative:plugin` | Adds, removes and lists the app's native features |
| `laranative:links` | The links that open the app |
| `laranative:updates` | Publishes updates over the air: the app's web pages and views |
| `laranative:signing` | Sets up signing for releases |
| `laranative:logs` | Follows the app's log on a phone |
| `laranative:doctor` | Checks the computer has what LaraNative needs |

Each passes what it's given to the `laranative` command, found on the `PATH` or where the `LARANATIVE` environment variable says, so `laranative:run --help` lists what it takes. The `laranative` command itself is quicker, as it doesn't build the app first.
