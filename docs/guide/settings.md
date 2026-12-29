# App settings

The phone app's settings are in `.env`, as the rest of the app's are, and `laranative` writes them into `native/` as it builds. This page covers those keys, the files in `native/` you may want to edit, and the environment variables the tools read.

## The app's name, ID and version

```ini title=".env"
APP_NAME="Quest"
NATIVE_APP_ID=com.example.quest
NATIVE_APP_VERSION=1.2.0
NATIVE_APP_VERSION_CODE=7
```

| Key | What it is | Written to |
| --- | --- | --- |
| `APP_NAME` | The name under the app's icon | Tauri's `productName`, Android's `strings.xml`, iOS's `CFBundleDisplayName` |
| `NATIVE_APP_ID` | Its ID, reverse-DNS, as `com.example.quest`. The stores make it permanent | Tauri's `identifier` |
| `NATIVE_APP_VERSION` | Its version, as the stores show it: `1.2.0` | Tauri's `version` |
| `NATIVE_APP_VERSION_CODE` | Its build number: a whole number, higher for each upload | Tauri's `bundle.android.versionCode` and `bundle.iOS.bundleVersion` |

- **Without a build number**, it comes from the version: 1.2.3 is 1002003.
- **The environment's own variables come first**, as Laravel's `env()` has them, so a build can set its own: `NATIVE_APP_VERSION_CODE=42 laranative build android`.
- **A key that isn't set leaves `native/` as it is**, so `tauri.conf.json` keeps what was last built, and a clone with no `.env` builds as it did.
- **A new app ID waits until `native/gen` is deleted**, as the Android and Xcode projects were made for the old one. The next build makes them again.

`laranative install` adds `NATIVE_APP_ID` and `NATIVE_APP_VERSION` to `.env` and `.env.example`.

## Your own settings, on the phone

The phone app has no `.env` of its own. Its settings that start with `NATIVE_` are built into it, as Vite builds `VITE_` settings into a page, and the app's Laravel has them as it starts, in Laravel Rust and Laravel Go alike:

```ini title=".env"
NATIVE_SERVER_URL=https://notebook.example.com
NATIVE_SUPPORT_EMAIL=help@notebook.example.com
```

```rust
#[derive(Debug, Clone, Section)]
pub struct Native {
    #[env("NATIVE_SERVER_URL")]
    pub server_url: Option<String>,
}
```

`APP_LOCALE` and `APP_FALLBACK_LOCALE`, the app's [languages](languages.md), go with it too, and nothing else in `.env` does, so keep secrets, such as database passwords and API keys, in other keys: anyone can read what's built into an app. The build's own environment comes first, as Laravel's `env()` has it, so a build can set its own: `NATIVE_SERVER_URL=https://staging.example.com laranative build android`. A change to them builds the app again.

## The icon and the splash screen

```ini title=".env"
NATIVE_SPLASH_BACKGROUND=#fdfdfc
NATIVE_SPLASH_BACKGROUND_DARK=#1b1b18
NATIVE_ICON_BACKGROUND=#1b1b18
```

| Key | What it is |
| --- | --- |
| `NATIVE_SPLASH_BACKGROUND` | The splash screen's colour, as `#1b1b18`. Android 12 and later show the icon on it |
| `NATIVE_SPLASH_BACKGROUND_DARK` | Its colour in dark mode: the other's, if it isn't set |
| `NATIVE_ICON_BACKGROUND` | The colour behind the icon on iOS, whose icons can't be see-through: white, if it isn't set |

Without a splash colour, each phone shows its own: white, or black in dark mode.

The icon is one square image, kept as `native/app-icon.png` (or `.svg`), which `laranative icon` puts there: [The icon and the splash screen](building.md#the-icon-and-the-splash-screen). Each build makes every size from it, into `native/icons` and the Android and Xcode projects.

## What iOS asks

When iOS asks the owner for a permission, it says why, from `native/Info.ios.plist`, which is merged into the app's `Info.plist`. `laranative plugin add` writes a description for each permission its plugins need, such as "The camera reads QR codes and barcodes." for the scanner. Write your own there, and yours win.

The camera, the microphone and the calendar have a description in every app, as [Apple wants](building.md#what-apple-checks) one from any app with code that can ask. `LaraNativeUnusedUsage` lists those your app doesn't ask with.

## Other files in native/

| File | What it holds |
| --- | --- |
| `native/tauri.conf.json` | The app's ID, name and version from `.env`; your Apple development team, as `bundle.iOS.developmentTeam`, for running on an iPhone; and the [links that open the app](links.md), which `laranative links` writes |
| `native/Cargo.toml` | The phone app's crates, and the app's plugins, under `[package.metadata.laranative]` |
| `native/updates.json` | Where the app's [updates over the air](updates.md) are, the public half of their key, and the releases they can be for, which `laranative updates` and each release build write |
| `native/PrivacyInfo.xcprivacy` | The iPhone app's [privacy manifest](building.md#what-apple-checks): what it collects, and why it uses some of iOS's features |
| `native/google-services.json` | The app's Firebase project, for [push](notifications.md#push) on Android, from the Firebase console |

## The website's settings

A website that lets the app open its links names the apps in its own `.env`: `LARANATIVE_ANDROID_PACKAGE`, `LARANATIVE_ANDROID_CERT_SHA256`, `LARANATIVE_IOS_APP_ID` and `LARANATIVE_IOS_PATHS`. [The website's part](links.md#the-websites-part)

## The tools' environment

| Variable | What it does |
| --- | --- |
| `ANDROID_HOME`, `NDK_HOME`, `JAVA_HOME` | Where the Android SDK, the NDK and a JDK are, if they're not where they're usually installed |
| `LARANATIVE` | Where the `laranative` command is, for the `laranative:*` commands in an app's console, if it's not on the `PATH` |
| `LARANATIVE_DEV_APK` | The LaraNative Dev build that `laranative dev` offers phones, in place of the one in `~/.laranative/dev-client/` |
| `LARANATIVE_UPDATES_KEY` | The file with the key that signs the app's [updates](updates.md), if it's not in `~/.laranative/keys/<app id>/` |
| `LARANATIVE_TRY_UPDATES` | `1` has a debug build take [updates](updates.md#try-it-first) too |
| `LARAVEL_CLI` | Where Laravel's CLI is, for `laranative new --go` |
| `GO` | Where Go is |
| `APPLE_DEVELOPMENT_TEAM` | Your Apple team's ID, for iOS builds, if `native/tauri.conf.json` doesn't name it |
