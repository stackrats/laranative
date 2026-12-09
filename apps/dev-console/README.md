# The LaraNative dev console

The console `laranative dev` serves at `http://localhost:8000/_laranative`: what the app does
(requests, native calls, the phone's console, logs, builds), the QR codes that connect a phone and
install LaraNative Dev, and the phones and emulators `adb` sees, with a live preview of their
screens and Chrome's DevTools for their webviews; on a Mac, the iOS simulators booted there too,
with a preview of their screens, view only.

It's a Laravel Rust app with Vue pages, through Inertia, as `laranative new --vue` makes an app's
pages. The dev server (`crates/laranative-engine`) keeps the plumbing and mounts the console's
routes under `/_laranative`, answering this computer only; the console asks it for the rest
through `dev_console::DevServer`.

- `src/`: the routes, the handlers, and `DevServer`, with `sample::Sample` standing in for the
  dev server in the tests.
- `resources/js/`: the page (`pages/Console.vue`), its parts, and the preview's DevTools protocol.
- `public/_laranative/build/`: the built pages, committed, as `laranative` embeds them and needs
  no Node.

## Working on it

```sh
npm ci
cargo run -p laranative-dev-console   # the console, with a stand-in dev server, at http://localhost:8000/_laranative
npm run dev                           # Vite, reloading the page as you edit
npm run build                         # before committing: scripts/check says when the build is stale
```
