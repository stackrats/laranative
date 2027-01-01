# Dev mode and LaraNative Dev

While you work on an app, `laranative dev` runs it on your computer, and LaraNative Dev shows it on your phone, reloading as you save. This page covers connecting a phone, over Wi-Fi or USB, what reloads when, and the iPhone simulator.

## How it works

`laranative dev` runs your app on your computer, and serves it to the phone on your network. LaraNative Dev, on the phone, shows the app's screens and pages, and runs the phone's features for it: a toast your handler asks for shows on the phone, and the alert's answer comes back to your listener on the computer.

So a change needs no phone build: save, and the app restarts on your computer, and the phone shows it.

## Starting

```sh
laranative dev
```

It prints a QR code, saves it as `dev-qr.svg` in `~/.laranative/dev/<app>-<hash>/`, and opens [the dev console](dev-console.md) in your browser.

| Option | What it does |
| --- | --- |
| `--port 8001` | Serves on another port than 8000 |
| `--no-open` | Doesn't open the dev console |
| `--no-hot` | Builds the frontend, rather than serving it with Vite's hot reload |
| `--build-client` | Builds the companion APK before serving it. Requires a CLI built from a LaraNative checkout. |

`laranative dev` owns the port and runs the app behind it, so the dev console stays up while the app restarts. Pages asked for meanwhile wait for it, and if the app doesn't build, they show the compiler's errors and reload once it's fixed.

Ctrl+C stops the app, and leaves emulators running.

## Connecting a phone

To see it work before you have an app, tap **Try the demo** in LaraNative Dev. It opens a small app on LaraNative's own server, and takes LaraNative Dev 0.1.6 or later.

On Android, install [LaraNative Dev from Google Play](https://play.google.com/store/apps/details?id=com.laranative.dev). Use CLI 0.4.2 with LaraNative Dev 0.1.5 or later. If you're moving from an earlier version, [update both tools](installation.md#laranative-dev-for-your-phone), restart `laranative dev` and scan a new code.

1. Open LaraNative Dev on the phone and tap **Scan QR code**.
2. Scan **Connect** in the dev console. The terminal code works inside the app too.
3. Check the address on the phone. Only approve a server you started. The preview can send taps, logs, files and permission results such as location to that computer. See the [privacy policy](https://laranative.com/privacy).
4. Tap **Connect**. The phone shows the build status, then opens the app. Go back from the first screen to return to your recent servers.

Your phone's camera can also open the console's `https://laranative.com/connect#…` link. The address, private token and public key are in the fragment after `#`, which the browser leaves out of the request to the website. If the page opens, tap **Open LaraNative Dev**. Keep the entire link and QR code private.

**Get the app** is a separate install code for a [locally built Android APK](installation.md#building-the-android-companion). The download uses HTTP on your local network. Use it only with your own build on a trusted network. Return to **Connect** to pair.

## What pairing protects

The phone checks the server key from the code before sending the token or preview data. TLS 1.3 protects the connection over Wi-Fi and USB, including native calls, file transfers and live reloads. No certificate installation is needed. Your own API calls and third-party services use their own connections.

LaraNative Dev remembers the server address, token and key together. You can reopen a saved server after a restart. A new address or key needs approval. To revoke old codes, stop the server, remove that project's `preview-tls.key` from `~/.laranative/dev/<app>-<hash>/`, then restart and pair again. This invalidates all existing pairings for that project.

On your computer, open the app at `http://localhost:<port>`. The network address is for paired phones.

## Over USB

With the phone plugged in, no Wi-Fi is needed. Scan **Connect** as usual: LaraNative Dev tries the Wi-Fi first, and when the computer doesn't answer there, as on a guest Wi-Fi that keeps devices apart, it uses the cable by itself. It chooses when it connects, so after turning the Wi-Fi off, go back to your recent servers and connect again. The phone checks the same key either way.

**Android**: turn on USB debugging. **Open in LaraNative Dev**, under Devices in the dev console, connects the phone with no code to scan. A phone paired for wireless debugging works the same way: [Pair a phone over Wi-Fi](dev-console.md#devices).

**iPhone**: the first time, unlock it and tap **Trust** when it asks about the computer. It needs LaraNative Dev 0.1.5 or later, and Apple's USB service on the computer:

- A Mac has it.
- On Linux, install `usbmuxd` (`sudo apt install usbmuxd` on Ubuntu and Debian).
- On Windows, install Apple Devices from the Microsoft Store.

The iPhone is listed under Devices in the dev console once the computer sees it.

## Troubleshooting

| What you see | What to do |
| --- | --- |
| The phone asks you to update the CLI | Run `laranative --version`. For a Cargo install, run `cargo install --locked laranative-cli`, restart `laranative dev` and scan **Connect** again. A 0.1.x code cannot start an encrypted preview. |
| The phone can't verify the connection | Check that the address belongs to your computer. Scan the current code from that project's console. If the key changed unexpectedly, stop and confirm which server you're running before approving it. |
| The computer is unreachable | Check local network permission, Wi-Fi isolation and the firewall. Or [plug the phone in](#over-usb) and connect again. A phone browser cannot verify the paired server directly. |
| The console has no APK to offer | Install the companion from Google Play or [build the matching APK](installation.md#building-the-android-companion). |

## What reloads when

- **Rust code**: the app rebuilds and restarts. A native screen stays open with what's typed and where it was scrolled while the phone reconnects, then loads again in place. While it rebuilds, LaraNative Dev's banner says what changed; if it doesn't build, the banner shows the compiler's first error, with the rest a tap away.
- **Templates in `resources/views`**: the computer renders them, so an edit shows the next time the screen loads.
- **Translations in `lang/`**: the app restarts, as Laravel reads them once, as it starts.
- **Web pages in `resources/`**: Vite's hot reload updates the page as you save, without reloading it or restarting the app.
- **Laravel Go code**: Go rebuilds it by itself, in a few seconds, while the app keeps serving.

Any native screen loads again when it's pulled down, in LaraNative Dev, whether it's `refreshable` or not. Photos and recordings that finish during a rebuild are sent once the phone reconnects.

## On the phone

LaraNative Dev puts an **LN** button over your app. It shows a red count when something failed: tap it for the requests, native calls and logs. Drag it to either side, out of the way of the app's own buttons. Pull its sheet down by its top to close it, or up to fill the screen.

If the console reports a protocol mismatch, [check the CLI and companion versions](installation.md#laranative-dev-for-your-phone).

## What LaraNative Dev has

- **Built-in features and LaraNative's bundled plugins.** To test your own native plugin, build your app with it installed.
- **Files cross over by themselves.** A photo just taken, or a file picked, is uploaded to your computer, where the listener reads it; a file the app shares is downloaded to the phone.
- **`laranative::is_available()`** is true for every request while a phone's connected, even one from a browser on your computer.

It can't do everything your own build can: it can't receive your app's pushes, as they're addressed to your app, and its store has none of your app's products. Try those in a build of your own: [Building for Android and iOS](building.md).

## The iPhone simulator

On a Mac with Xcode, run LaraNative Dev on the iPhone simulator from a checkout of LaraNative.

```sh
cd apps/dev-app/native
cargo tauri ios dev     # with the simulator selected
```

In the dev console, choose **Connect → Copy link**. Run this on the Mac to pass the complete link, including its server key, to the simulator. Tap **Open** if iOS asks.

```sh
xcrun simctl openurl booted "$(pbpaste)"
```

To run your own app on the simulator instead, with Laravel inside it: `laranative run ios`. [Building for Android and iOS](building.md#ios)

## Running your app's dev server alone

`laranative dev` runs your phone app's dev server, `native/src/bin/dev.rs`, behind its own. Use the CLI to connect a phone. Running the inner server alone skips the encrypted connection and its code will not work in LaraNative Dev 0.1.3 or later.

## Mast

[Mast](https://mast.sh), the local builder for Laravel projects, picks up the commands in an app's `mast.yml`. Quest's has **Preview on phone**, which runs `laranative dev --no-open`: copy it into your app to preview from Mast.
