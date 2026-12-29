# Building for Android and iOS

`laranative run` builds your app, with Laravel inside it, installs it on a phone, an emulator or a simulator, and opens it. `laranative build` makes the builds you upload to Google Play and the App Store. This page covers both, builds with no WebView, and signing.

## Android

```sh
laranative run android
```

This builds a debug build for the connected phone or emulator, installs it, and opens it. It installs only what changed: with nothing changed, the app just restarts.

| Option | What it does |
| --- | --- |
| `--native-only` | Builds the app with no WebView at all: an app on native screens alone |
| `--watch` | Keeps running, and sends each change as you save |
| `--device <serial>` | Picks a device, from `adb devices`, when more than one is connected |
| `--verbose` | Shows everything Cargo and Gradle print. Otherwise, the last lines show if a build fails |

With `--watch`, a view, a translation, or a file in `public/`, goes straight to the phone, and the app restarts, in a few seconds. A change to the frontend's sources is built and sent the same way. A change to the app's Rust is built and installed, which takes longer: the phone has to install it. For changes in seconds, Rust included, use [dev mode](dev-mode.md).

`laranative run android` installs a debug build over one with a higher build number.

`laranative logs android` follows the app's log on the phone: [The dev console](dev-console.md#the-apps-log-on-the-phone).

## iOS

On a Mac with Xcode:

```sh
laranative run ios                          # the booted simulator, or else the newest iPhone simulator
laranative run ios --simulator "iPhone 17 Pro"
laranative run ios --device "Ada's iPhone"  # an iPhone connected to the Mac
laranative run ios --native-only
```

The simulator needs no signing. An iPhone needs the app signed for development, with your team in `native/tauri.conf.json`, as `bundle.iOS.developmentTeam`. `xcrun devicectl list devices` lists the iPhones connected, by name.

## With no WebView

```sh
laranative run android --native-only
laranative run ios --native-only
```

A `--native-only` app has no WebView at all, so its screens are all native. It carries its views, for screens written as templates, and `public`'s files its screens show, such as images, but not the frontend's build. On iOS, the screens are the app's window.

An app made by `laranative new` without `--vue` or `--react` builds this way: its phone app says `start: "/"` and `native_only: true` ([Directory structure](structure.md#the-phone-app)). An app with web pages builds with its WebView.

## Release builds for Android

Google Play keeps the key that signs what people install. You sign what you upload with an upload key. Make it once:

```sh
laranative signing android
```

The key is kept outside the project, in `~/.laranative/keys/<app id>/`, and the Android project points at it from `native/gen/android/keystore.properties`, which stays out of Git. Back the key up: it's the only copy of it and its password, and losing it means asking Google to reset it.

Then build a release:

```sh
laranative build android
```

It builds a release APK and an app bundle (AAB) for the Play Store, signed with the upload key, and says where they are. Upload the app bundle to Play Console.

| Option | What it does |
| --- | --- |
| `--target aarch64 --target armv7` | The phones to build for: `aarch64` (today's phones, and the default), `armv7` (older phones), `x86_64` and `i686` (emulators) |
| `--native-only` | Builds the app with no WebView |
| `--require-signing` | Fails before building if there's no upload key, rather than building unsigned |

Each upload needs a higher build number: [`laranative version`](#versions) moves it on, or set `NATIVE_APP_VERSION_CODE` for one build, as `NATIVE_APP_VERSION_CODE=42 laranative build android`.

## Release builds for iOS

On a Mac with Xcode:

```sh
laranative build ios
```

It builds an IPA for the App Store and TestFlight, signed by your team with Xcode's automatic signing, and says where it is. Your team is `bundle.iOS.developmentTeam` in `native/tauri.conf.json` (its ID is in Xcode, under Settings, Accounts), or `APPLE_DEVELOPMENT_TEAM`. Upload the IPA to App Store Connect with Apple's Transporter app, or `xcrun altool --upload-app`. `--native-only` builds it with no WebView.

### What Apple checks

App Store Connect looks an app over as it's uploaded, and refuses one with something missing. LaraNative writes what its own code needs:

- **The privacy manifest**, `native/PrivacyInfo.xcprivacy`, says why the app uses some of iOS's features, such as reading a file's date, and what it collects. The first iOS build writes it, with LaraNative's reasons and nothing collected. It's yours from then on: commit it, and add [what your app collects](https://developer.apple.com/documentation/bundleresources/describing-data-use-in-privacy-manifests), and any reasons your own native code has. A build warns you if one of LaraNative's is missing.
- **What iOS says when it asks the owner**, in `native/Info.ios.plist`. Every app has a description for the camera, the microphone and the calendar, as Apple wants one from any app with code that can ask, even if it never does. [Write your own](settings.md#what-ios-asks) where your app does ask.
- **The icon**, with no see-through parts and no alpha channel.

App Store Connect also asks about **encryption**, for each build. The Laravel in an app brings its own TLS, Rust's or Go's, so an app that connects to a server uses standard encryption that isn't Apple's. [Apple's table](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption) says what each answer needs, such as a declaration to sell the app in France. The answer is yours to give. Once you have it, `ITSAppUsesNonExemptEncryption` in `native/Info.ios.plist` [saves being asked again](https://developer.apple.com/documentation/security/complying-with-encryption-export-regulations).

## Versions

```sh
laranative version            # 1.2.0 (build 1002000)
laranative version patch      # 1.2.1
laranative version minor      # 1.3.0
laranative version 2.0.0
laranative version build      # the same version, with the next build number
```

Each writes the new version to `.env`. The build number goes up with it: by one, where `.env` sets `NATIVE_APP_VERSION_CODE`, or else with the version (1.2.3 is 1002003). Use `build` to upload the same version again, such as after a store turned a build down.

A change to the frontend, views or translations alone doesn't need a new version: an app can take those as [updates over the air](updates.md).

## The icon and the splash screen

```sh
laranative icon icon.png --background "#1b1b18"
```

One square image, a PNG at 1024 pixels or an SVG, makes every icon Android and iOS want. It's kept as `native/app-icon.png` (or `.svg`), and each build makes the icons again when it changes, or when the Android or Xcode project is new. Without one, the app has the icons in `native/icons`, which are LaraNative's until you change them. iOS icons can't be see-through, so `--background` is the colour behind it there: white, if you don't give one.

The splash screen is a colour in `.env`: `NATIVE_SPLASH_BACKGROUND`, and `NATIVE_SPLASH_BACKGROUND_DARK` for dark mode. Android 12 and later show the icon in the middle of it; iOS shows the colour. [App settings](settings.md#the-icon-and-the-splash-screen)

## Your server

The same app deploys to a server as any Laravel Rust app does: one binary, behind a web server. LaraNative's repository has a guide to running one on Laravel Forge, in `docs/forge.md`, as Quest's server runs.

## In Laravel Go

The same commands build a Laravel Go app: its Go is built as a library, with the NDK's compiler for Android, and as a static library for iOS, linked into the app. [LaraNative for Go](go.md#the-phone-build)
