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
| `--build-client` | Builds LaraNative Dev to offer phones, before showing the codes |

`laranative dev` owns the port and runs the app behind it, so the dev console stays up while the app restarts. Pages asked for meanwhile wait for it, and if the app doesn't build, they show the compiler's errors and reload once it's fixed.

Ctrl+C stops the app, and leaves emulators running.

## Connecting a phone

The first time, LaraNative Dev needs to be on the phone. In the dev console, **Get the app** shows a code: scan it with the phone's camera, and the computer sends LaraNative Dev to the phone over the Wi-Fi. Allow the browser to install unknown apps when Android asks.

Then open LaraNative Dev, and scan **Connect**. Scanning it with the phone's own camera works too: the code is a `https://laranative.com/connect#…` link, which opens LaraNative Dev. The link carries the address, a private token and the server’s public key in the fragment. Browsers keep the fragment on the phone.

Use LaraNative Dev 0.1.3 or later with CLI 0.2.0 or later. If you installed the CLI with Cargo, run `cargo install laranative-cli --locked` to update. Restart `laranative dev` and scan a fresh code. Codes from CLI 0.1.x no longer work.

The phone verifies the server key from the code before sending the token or any preview data. TLS 1.3 protects the connection to your computer over Wi-Fi and USB, including native calls, file transfers and live reloads. You don't have to install a certificate. If the server key changes, scan the new code and approve the connection again.

The first time a phone opens a dev server's code, LaraNative Dev asks first, naming the computer it's connecting to: "Connect to 192.168.1.20:8000?". One that isn't on your local network gets a stronger warning, so a code someone sends you can't quietly take over the phone. It remembers the dev servers you said yes to, so reconnecting asks nothing.

The phone shows that it's connecting, then whether it's waiting for the first build or opening the app. LaraNative Dev's home screen lists the dev servers it has opened, to open again with a tap, or swipe away. Back from the app's first screen, it's there again.

The dev server only lets in phones that have its token, which the Connect code carries; anyone else on the network gets a refusal. The token and private key are kept outside your project, in `~/.laranative/dev/<app>-<hash>/`, readable by you only, so a phone reconnects across restarts and the token stays out of Git. To revoke existing codes, stop the server and delete `preview-tls.key` from that folder before restarting. Keep the Connect code to yourself: the dev server is for a network you trust.

On your computer, open the app at `http://localhost:<port>`. The network address is for paired phones. Each dev server's secure storage on the phone is its own, so one app's signed-in account can't be read by another app's dev server.

## Over USB

With the phone plugged in and USB debugging on, no Wi-Fi is needed. `laranative dev` gives every device `adb` sees the dev server's port on its own loopback, so the phone reaches the computer through the cable.

- **Open in LaraNative Dev**, under Devices in the dev console, connects the phone with no code to scan.
- A scanned code tries the Wi-Fi first. When the computer doesn't answer there, as on a guest Wi-Fi that keeps devices apart, LaraNative Dev tries USB by itself.

A phone paired for wireless debugging works the same way: [Pair a phone over Wi-Fi](dev-console.md#devices).

## What reloads when

- **Rust code**: the app rebuilds and restarts. A native screen stays open with what's typed and where it was scrolled while the phone reconnects, then loads again in place. While it rebuilds, LaraNative Dev's banner says what changed; if it doesn't build, the banner shows the compiler's first error, with the rest a tap away.
- **Templates in `resources/views`**: the computer renders them, so an edit shows the next time the screen loads.
- **Web pages in `resources/`**: Vite's hot reload updates the page as you save, without reloading it or restarting the app.
- **Laravel Go code**: Go rebuilds it by itself, in a few seconds, while the app keeps serving.

Any native screen loads again when it's pulled down, in LaraNative Dev, whether it's `refreshable` or not. Photos and recordings that finish during a rebuild are sent once the phone reconnects.

## On the phone

LaraNative Dev puts an **LN** button over your app. It shows a red count when something failed: tap it for the requests, native calls and logs. Drag it to either side, out of the way of the app's own buttons. Pull its sheet down by its top to close it, or up to fill the screen.

When LaraNative Dev is older or newer than the dev server, the dev console says to update it.

## What LaraNative Dev has

- **Every module**, so plugins you add work straight away.
- **Files cross over by themselves.** A photo just taken, or a file picked, is uploaded to your computer, where the listener reads it; a file the app shares is downloaded to the phone.
- **`laranative::is_available()`** is true for every request while a phone's connected, even one from a browser on your computer.

It can't do everything your own build can: it can't receive your app's pushes, as they're addressed to your app, and its store has none of your app's products. Try those in a build of your own: [Building for Android and iOS](building.md).

## The iPhone simulator

LaraNative Dev isn't in the App Store or on TestFlight yet, so iPhones can't install it. On a Mac with Xcode, the iPhone simulator can run it from LaraNative's checkout:

```sh
cd apps/dev-app/native
cargo tauri ios init     # once
cargo tauri ios dev      # with the simulator selected
```

Then pass the dev console's whole Connect link to the simulator, and tap **Open** if iOS asks:

```sh
xcrun simctl openurl booted "https://laranative.com/connect#url=…&token=…"
```

To run your own app on the simulator instead, with Laravel inside it: `laranative run ios`. [Building for Android and iOS](building.md#ios)

## Running your app's dev server alone

`laranative dev` runs your phone app's dev server, `native/src/bin/dev.rs`, behind its own. Use the CLI to connect a phone. Running the inner server alone skips the encrypted connection and its code will not work in LaraNative Dev 0.1.3 or later.

## Mast

[Mast](https://mast.sh), the local builder for Laravel projects, picks up the commands in an app's `mast.yml`. Quest's has **Preview on phone**, which runs `laranative dev --no-open`: copy it into your app to preview from Mast.
