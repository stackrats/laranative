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

Once LaraNative 0.1 is published, the command is one install, `cargo install laranative-cli` (or `cargo binstall laranative-cli`, for one already built), and LaraNative Dev comes from Google Play and the App Store. Until then, both come from a checkout of its repository. In the checkout:

```sh
cargo install --path apps/cli   # the laranative command
laranative doctor               # checks your setup and says what's missing
```

`laranative doctor` checks Rust and its Android targets, the Tauri CLI, the JDK, the Android SDK and NDK, Node.js, and the phones and emulators connected. For anything missing, it says how to fix it. It finds the SDK, the NDK and a JDK (Android Studio's own counts) where they're usually installed, so `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME` don't need to be set.

For an app with no web pages, `laranative doctor --native-only` leaves Node.js out.

Apps that this command makes use the LaraNative crates from the same checkout, so keep it where it is.

## LaraNative Dev, for your phone

LaraNative Dev is an app for your phone that runs your app from your computer while you work on it. Build it once, from the checkout:

```sh
laranative dev-app build
```

It's built for phones (arm64) and kept in `~/.laranative/dev-client/`, where `laranative dev` offers it to them. For phones and the Android emulator both, give each target: `laranative dev-app build --target aarch64 --target x86_64`.

You can also leave it until the first time you run `laranative dev --build-client`, which builds it before it shows the code to install it. [Dev mode](dev-mode.md) says how it gets onto the phone.

LaraNative Dev is for Android phones for now. iPhones can't install it until it's on TestFlight; the iPhone simulator can run it, built from the checkout ([The iPhone simulator](dev-mode.md#the-iphone-simulator)).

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
