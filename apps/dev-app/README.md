# LaraNative Dev

The phone app that runs your app from `laranative dev` on your laptop. It's built with LaraNative,
as any app is: a Laravel Rust app for its own screens, and a phone shell in `native/`.

- **Its screens** are `resources/views/home.html`, a screen template: scan a dev server's code,
  paste its link, or open one the phone opened before (`src/models/server.rs`, kept in the
  phone's SQLite when an app opens). The routes are `src/http/handlers/home.rs`.
- **Its shell**, `native/`, runs that app as any LaraNative app's shell does, and does what's
  particular to LaraNative Dev: it connects to the dev server (over the Wi-Fi, or through USB),
  shows the laptop's app in place of its own, sends the app's taps and the device's events there,
  and runs the native functions the app calls. Back from the laptop's first screen, the connection
  ends and the home screen comes back.
- **Between them** is `src/connection.rs`: the screens ask the shell to connect, and show how it's
  going (`Shell::status`), loading again each time it moves on (`ConnectionChanged`). The shell
  reports an app opened (`AppOpened`), which the app keeps as a recent dev server.

## Pairing

Use [LaraNative Dev on Google Play](https://play.google.com/store/apps/details?id=com.laranative.dev)
or a matching local build. CLI 0.4.2 and LaraNative Dev 0.1.5 or later pair over TLS 1.3 on Wi-Fi and USB.
After upgrading, restart `laranative dev` and scan **Connect** again. Only approve your own server.

`native/src/transport.rs` checks the public key from the pairing code before passing traffic
from the phone's loopback address to the computer. The WebView, WebSocket and file transfers
share that relay. The Android network security configuration allows cleartext only for the
local relay and embedded pages. See [troubleshooting](../../docs/guide/dev-mode.md#troubleshooting).

## Building it

Run the CLI from the repository root.

```sh
cargo run --locked -p laranative-cli -- dev-app build          # for phones, into ~/.laranative/dev-client/, which `laranative dev` offers
cargo run --locked -p laranative-cli -- dev-app build --store  # for Google Play: docs/publishing.md
```

`cargo test -p laranative-dev` tests the screens with a stand-in for the shell. On a computer,
you can run the home screen in a browser from the app directory.

```sh
cd apps/dev-app
cp -n .env.example .env
cargo run -p laranative-dev -- key:generate
cargo run -p laranative-dev -- migrate
cargo run -p laranative-dev                # http://localhost:8000
```
