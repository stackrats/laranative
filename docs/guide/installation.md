# Installation

What your computer needs to build LaraNative apps, and how to install the `laranative` command and LaraNative Dev.

## What you need

| For | You need |
| --- | --- |
| Every app | Rust, installed with rustup, and Git, which `laranative new` downloads the Laravel Rust skeleton with |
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
laranative doctor
```

`laranative doctor` checks Rust and its Android targets, the Tauri CLI, the JDK, the Android SDK and NDK, Node.js, and the phones and emulators connected. For anything missing, it says how to fix it. It finds the SDK, the NDK and a JDK (Android Studio's own counts) where they're usually installed, so `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME` don't need to be set.

For an app with no web pages, `laranative doctor --native-only` leaves Node.js out.

## LaraNative Dev, for your phone

Install [LaraNative Dev from Google Play](https://play.google.com/store/apps/details?id=com.laranative.dev) to preview your app on Android. Run `laranative dev` on your computer, then scan **Connect** in the dev console with LaraNative Dev.

To build LaraNative Dev yourself, run this from a checkout of the repository.

```sh
cargo run --locked -p laranative-cli -- dev-app build
```

It's built for phones (arm64) and kept in `~/.laranative/dev-client/`, where `laranative dev` offers it to them. For phones and the Android emulator both, give the build command both targets with `--target aarch64 --target x86_64`.

With a CLI built from the checkout, you can also run `laranative dev --build-client` to build it before showing the install code. [Dev mode](dev-mode.md) says how it gets onto the phone.

Check [LaraNative Dev downloads](https://laranative.com/#download) for iPhone availability. On a Mac with Xcode, you can also [run LaraNative Dev on the iPhone simulator](dev-mode.md#the-iphone-simulator).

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
| `laranative:signing` | Sets up signing for releases |
| `laranative:logs` | Follows the app's log on a phone |
| `laranative:doctor` | Checks the computer has what LaraNative needs |

Each passes what it's given to the `laranative` command, found on the `PATH` or where the `LARANATIVE` environment variable says, so `laranative:run --help` lists what it takes. The `laranative` command itself is quicker, as it doesn't build the app first.
