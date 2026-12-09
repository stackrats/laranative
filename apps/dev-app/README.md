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

## Building it

From the repository's root:

```sh
laranative dev-app build               # for phones, into ~/.laranative/dev-client/, which `laranative dev` offers
laranative dev-app build --store       # for Google Play: docs/publishing.md
```

`cargo test -p laranative-dev` tests the screens with a stand-in for the shell. On a computer,
they show in a browser, as any app's screens do:

```sh
cp .env.example .env
cargo run -p laranative-dev -- key:generate
cargo run -p laranative-dev -- migrate
cargo run -p laranative-dev                # http://localhost:8000
```
