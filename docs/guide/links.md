# Links that open the app

A link to your app's website can open the app instead of the browser, at the same path: a shared `https://quest.example.com/join/PARK42` opens the app on that quest. This page covers setting it up, the website's part, and trying it.

Android calls these App Links, and iOS calls them Universal Links. The phone only opens the app once the website says your app may, so nobody else's app can take your links.

Apps can also have a URL scheme of their own, such as `quest://join/PARK42`. It needs no website, but any app can claim the same scheme, so use it for links inside your own flows, such as a sign-in's redirect, and not for links you share.

## Set it up

```sh
laranative links add https://example.com   # the whole website; or example.com/open for a path
laranative links add quest://              # the app's own scheme
laranative links                           # what opens the app
laranative links remove https://example.com
```

`links add` writes the links into `native/tauri.conf.json`, and turns on what reads them. Rebuild the app afterwards.

## Where a link goes

When a link opens the app, the app opens its path, whether or not it was already running:

- a website's link at its path and query: `https://example.com/join/PARK42?team=Sprouts` opens `/join/PARK42?team=Sprouts`;
- a scheme's link with its host as the start of the path: `quest://join/PARK42` opens `/join/PARK42`.

An app on native screens visits it, as a tap on a link would; an app on web pages loads it. A link is only ever a visit, as a link on the web is, and can't send a form. Keep `GET` routes free of changes, as you would on the web.

## The website's part

The phone reads two files from the website when the app is installed:

| File | For | What it names |
| --- | --- | --- |
| `/.well-known/assetlinks.json` | Android | The app's package, and the SHA-256 fingerprints of the certificates it's signed with |
| `/.well-known/apple-app-site-association` | iOS | The app's team ID and bundle ID, and the paths that open it |

Both must be served over HTTPS, as JSON, straight from that address with no redirect.

When the website is the same Laravel Rust app, deployed, LaraNative serves both. Add its service provider and its routes:

```rust title="src/app.rs"
Application::configure()
    .with_providers(|providers| {
        providers.add(laranative::ServiceProvider);
    })
```

```rust title="src/routes/web.rs"
pub fn routes(route: &mut Router) {
    laranative::links::routes(route);
    // ...
}
```

Then name the apps in the server's `.env`:

```ini
LARANATIVE_ANDROID_PACKAGE=com.example.app
# Comma-separated: Play's app signing key, and the keys of builds you install yourself
LARANATIVE_ANDROID_CERT_SHA256=AB:CD:…
# Team ID and bundle ID; comma-separated for several apps
LARANATIVE_IOS_APP_ID=ABCDE12345.com.example.app
# The paths that open the iOS app, comma-separated: every one, unless it says
LARANATIVE_IOS_PATHS=/join/*
```

A file whose settings are missing is a 404, so a server without them claims no app. Quest serves both this way.

A Laravel Go website adds `links.Package()` from `laranative.com/go/links` to its packages, which reads the same settings.

### Which fingerprints

- **Play.** Google signs the apps it distributes again. Use the SHA-256 of the app signing key in Play Console → Test and release → App integrity, not your upload key.
- **Builds you install yourself.** Add the fingerprint of the key that signed them: `keytool -list -v -keystore <keystore>` prints it. For debug builds, that's `~/.android/debug.keystore`, with the password `android`.

### iOS

The app's App ID needs the Associated Domains capability, and its provisioning profile has to include it. Xcode's automatic signing adds both. The team ID is in your Apple Developer account, under Membership.

## Trying it

On Android, an intent with the app's package opens it, even before the website is verified:

```sh
adb shell am start -a android.intent.action.VIEW -d "https://example.com/join/PARK42" com.example.app
adb shell am start -a android.intent.action.VIEW -d "quest://join/PARK42" com.example.app
adb shell pm get-app-links com.example.app              # whether Android verified the website
adb shell pm verify-app-links --re-verify com.example.app
```

On the iPhone simulator, `xcrun simctl openurl booted "quest://join/PARK42"` opens a scheme's link. Universal Links need the website, and a signed build on an iPhone.

Test the website's part as any route:

```rust
app.get("/.well-known/assetlinks.json").await.assert_ok();
```
