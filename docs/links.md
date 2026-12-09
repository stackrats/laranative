# Links that open the app

A link to your app's website can open the app instead of the browser, at the same path: a
shared `https://quest.example.com/join/PARK42` opens the app on that quest. Android calls these App
Links and iOS calls them Universal Links. The phone only does it once the website says your app
may, so nobody else's app can take your links.

Apps can also have a URL scheme of their own, such as `quest://join/PARK42`. It needs no
website, but any app can claim the same scheme, so use it for links inside your own flows, such as
a sign-in redirect, and not for links you share.

## Set it up

```sh
laranative links add https://example.com   # the whole website; or example.com/open for a path
laranative links add quest://                # the app's own scheme
laranative links                             # what opens the app
laranative links remove https://example.com
```

`links add` writes the links into `native/tauri.conf.json` (`plugins.deep-link.mobile`). It also
turns on what reads them: `tauri-plugin-deep-link`, which writes the Android intent filters and
the iOS associated domains at build time, and the runtime's `links` feature. Rebuild the app
afterwards.

When a link opens the app, the runtime opens the link's path in it, whether or not the app was
already running:
- a website link at its path and query: `https://example.com/join/PARK42?team=Sprouts` opens
  `/join/PARK42?team=Sprouts`;
- a scheme link with its host as the start of the path: `quest://join/PARK42` opens
  `/join/PARK42`.

Apps with native screens visit it as a tap on a link would; webview apps load it. A link is only
ever a visit, as a link on the web is: it can't send a form. Keep `GET` routes free of changes, as
you would on the web.

## The website's part

The phone reads two files from the website when the app is installed:

| File | For | What it names |
| --- | --- | --- |
| `/.well-known/assetlinks.json` | Android | The app's package, and the SHA-256 fingerprints of the certificates it's signed with |
| `/.well-known/apple-app-site-association` | iOS | The app's team ID and bundle ID |

Both must be served over HTTPS, as JSON, straight from that address with no redirect.

When the website is the same Laravel Rust app, deployed, LaraNative serves both. Add its service
provider and routes:

```rust
// src/app.rs
Application::configure()
    .with_providers(|providers| {
        providers.add(laranative::ServiceProvider);
    })

// src/routes/web.rs
pub fn routes(route: &mut Router) {
    laranative::links::routes(route);
    // …
}
```

Then name the apps in the server's `.env`:

```sh
LARANATIVE_ANDROID_PACKAGE=com.example.app
# Comma-separated: Play's app signing key, and the keys of builds you install yourself
LARANATIVE_ANDROID_CERT_SHA256=AB:CD:…
# Team ID and bundle ID; comma-separated for several apps
LARANATIVE_IOS_APP_ID=ABCDE12345.com.example.app
```

A file whose settings are missing is a 404, so a server without them claims no app. Quest does
this (`examples/quest/tests/links.rs`).

### Which fingerprints

- **Play.** Google re-signs apps it distributes. Use the SHA-256 of the **app signing key** in Play
  Console → Test and release → App integrity, not your upload key.
- **Builds you install yourself.** Add the fingerprint of the key that signed them:
  `keytool -list -v -keystore <keystore>` prints it. For debug builds, that's
  `~/.android/debug.keystore`, with the password `android`.

### iOS

The app's App ID needs the Associated Domains capability, and its provisioning profile has to
include it. Xcode's automatic signing adds both. With BuildBridge, use a profile made after the
capability was turned on. The team ID is in the Apple Developer account, under Membership.

## Trying it

On Android, an intent with the app's package opens it even before the website is verified:

```sh
adb shell am start -a android.intent.action.VIEW -d "https://example.com/join/PARK42" com.example.app
adb shell am start -a android.intent.action.VIEW -d "quest://join/PARK42" com.example.app
adb shell pm get-app-links com.example.app        # whether Android verified the website
adb shell pm verify-app-links --re-verify com.example.app
```

On the iPhone simulator, `xcrun simctl openurl booted "quest://join/PARK42"` opens a scheme
link. Universal Links need the website and a signed build on a phone.
