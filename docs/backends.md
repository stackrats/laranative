# Backends: Laravel Rust and Laravel Go

LaraNative runs a Laravel application inside a phone app. Most of LaraNative never touches the
framework. Only one boundary depends on the application's language, so another one plugs in
without a rewrite.

## The boundary

```
                      ┌──────────── the shell, the same for every framework ───────────┐
webview / native  ──► │ Browser: cookies, Sec-Fetch-Site, redirects, Inertia, the page │
screen tap            │ a native form led to, native screens' JSON and host pages      │
                      │ crash log · Tauri adapter · dev server, console, LaraNative Dev│
                      └───────────────┬───────────────────────────────▲────────────────┘
                                      │ Backend::handle(request)      │ phone bridge:
                                      │ Backend::dispatch_event(..)   │ Dialog.Toast, View.Show …
                                      ▼                               │
                      ┌──────────── the backend: one per framework ────┴───────────────┐
                      │ Laravel Rust: an ApplicationBuilder, in this process            │
                      │ Laravel Go: a Go library, in this process                       │
                      └────────────────────────────────────────────────────────────────┘
```

`laranative_runtime::backend` has three parts:

- **`Framework::start(Setup)`** starts the application. It's migrated and booted, and its queued
  jobs run beside its requests. `Setup` gives:
  - the application's directory;
  - the origin pages load from;
  - the mode: `Phone`, on its own with SQLite and a key of its own, or `Dev`, on the computer with
    the project's `.env` and logs going to the dev console;
  - the app's environment overrides.
- **`Backend::handle(request)`** answers a request, as the application's HTTP handler would. The
  shell has already added the cookies, `Host` and `Sec-Fetch-Site`, and it deals with the
  response's redirects, cookies and native screens.
- **`Backend::dispatch_event(name, payload)`** runs the application's listeners for something that
  happened on the phone. **`Backend::connect(phone)`** gives it the bridge for its native calls.

Everything else is shared, whatever the language:
- the webview and its browser;
- native screens, which are JSON that Compose and SwiftUI draw;
- the Kotlin and Swift bridge, whose functions are called by name;
- crash logs and the network watcher;
- the dev server, the console and LaraNative Dev;
- the Maestro walk-throughs;
- BuildBridge, signing and the build steps.

`scripts/check` builds the runtime with Laravel Rust switched off, so the shell can't come to
depend on it again.

## Laravel Rust

Laravel Rust's `ApplicationBuilder` is a `Framework` (`crates/laranative-runtime/src/laravel_rust.rs`,
the `laravel-rust` feature, on by default). Requests go straight into its router. Its environment
on a phone, its key, migrations and the queue worker are all there. Apps use the `laranative`
crate for their side: `laranative::dialog::toast(..)`, `NativeEvent` in listeners, and
`laranative::view` for native screens. Its Laravel Rust parts (the event and the `Screen` response)
are behind the same feature. What's left, the bridge and the screen protocol, serves any backend.

## Laravel Go: architecture and design

[Laravel Go](https://laravel.com/go) is in beta:
- It's built on `net/http`, and an application is an `http.Handler`.
- The framework's packages live under `go.laravel.com/…`.
- Apps are made with `laravel new --go` and need Go 1.27 or later.
- It's Laravel's own, alongside Laravel Rust.

That fits the boundary closely, and it takes four pieces.

1. **On the phone, in process, with no port.** Build the app as a C library: `go build
   -buildmode=c-shared` for Android, a `.so` per ABI with the NDK's clang as `CC`, and
   `-buildmode=c-archive` for iOS, linked into the app on the Mac builder. A small Go package,
   LaraNative for Go, exports a C interface around the app's handler:
   - `laranative_start(setup)` sets the phone's environment (SQLite in `storage/app`), runs the
     migrations, and starts the queue worker in a goroutine;
   - `laranative_handle(request) → response` serves the request through the app's `http.Handler`
     in memory;
   - `laranative_event(name, payload)` runs its listeners;
   - native calls go back to the shell through a function the shell passes in, with results
     delivered back by call ID.

   In Rust, a `LibraryApp` implements `Framework` and `Backend` over that interface, which is
   language-neutral and versioned: [`abi.md`](abi.md). The shell doesn't change.
2. **Dev mode for any language.** An HTTP backend for the dev server:
   - it forwards requests to the app as `laravel dev` runs it on the computer;
   - it posts events to it;
   - it gives it an address for native calls, which LaraNative for Go uses when it's set.

   LaraNative Dev then runs a Laravel Go app from the laptop before there's any phone build.
   That backend works for anything with an HTTP server.
3. **The app's API in Go.** This covers toasts, alerts, the device, events, and native screens
   that produce the same JSON as `laranative::view`, so Compose and SwiftUI draw a Go app's
   screens unchanged. The function and event names come from `laranative-catalog`, so the Rust and
   Go APIs come from one list instead of being written twice.
4. **Tooling.** The engine has to:
   - recognise a Laravel Go app (`go.mod` requiring `go.laravel.com`);
   - `install` the shell into it;
   - offer `laranative new --go`;
   - add the Go library build to the Android and iOS builds.

### What Laravel Go offers for it

Checked in `go.laravel.com` v0.2.0, with an app made by `laravel new --go` (Laravel's CLI 0.5.1,
Go 1.27.4):

- **The handler.** An app's `main.go` is `laravel.Run(bootstrap.Options())`. `laravel.New(options)`
  builds the same `*App` without running a command, and `*App` implements `http.Handler`. So
  `laranative_handle` serves each request through `app.ServeHTTP` in memory, with no port.
- **The environment.** `Options.Env` takes the variables directly. Without it, Laravel Go reads
  `.env` from the directory holding `go.mod` (or the working directory), which a phone doesn't
  have. LaraNative for Go fills it from `Setup`: `APP_BASE_PATH`, SQLite in `storage/app`, and a
  key of its own.
- **Migrations and the queue.** `app.Call(ctx, console, "migrate", "--force")` runs any command,
  so migrations and a queue worker run as `laravel migrate` and `laravel queue:work` would.
- **Events.** `event.Dispatch(app.Context(ctx), event)` reaches the app's `Listeners`. LaraNative
  for Go defines a `NativeEvent{Name, Payload}`, as Laravel Rust's `laranative::NativeEvent` is.
- **SQLite** is `modernc.org/sqlite`, pure Go, so the database needs no C toolchain. Only the
  exported interface needs cgo, which the NDK's clang (Android) and Xcode (iOS) provide.
- **Shutdown.** `app.Close()` flushes logs and closes the database when the app is ended.

### The spike (5 December 2026): it works

`examples/hello-go` is a Laravel Go app from `laravel new --go`, with one route that makes a native
call. Its `native/` is the phone app.

- **LaraNative for Go** (`go/`, module `laranative.com/go`):
  - `laranative` is the app's API: `Call`, `Toast`, `NativeEvent`, `NetworkChanged`. It's plain
    Go, so the same app still deploys to a server.
  - `laranative/phone` builds the app as a C library: `laranative_start`, `_handle`, `_event`,
    `_connect`, `_answer` and `_free`.
- **In the runtime**, `library::LibraryApp` (the `library` feature; `go::GoApp` in the spike)
  loads that library and implements `Framework` and `Backend`. Requests cross as HTTP/1.1; native calls come back through a C function pointer
  and are answered by ID.
- **On this computer** (then `tests/go_backend.rs`, now `tests/runtime_suite_go.rs`), it starts and
  migrates in about 25 ms. A request takes about 0.1 to 0.3 ms. A Go handler's
  `laranative.Toast(...)` reaches the phone bridge and gets its answer.
- **On the Android emulator** (x86_64, a debug Rust build, a stripped Go build), a fresh install
  starts in about 100 ms: it creates the database and runs the skeleton's migrations.
  - The Inertia welcome page answers in 12 ms, with its assets.
  - The phone's network event arrives.
  - The toast route answers.
  - The database (10 tables, the session the page stored) is in `storage/app/database.sqlite`.
- **Sizes.** The Go library is 42 MB, uncompressed and stripped. Laravel Go brings
  OpenTelemetry, gRPC, Redis and Postgres clients, which a phone app doesn't use. The Rust
  shell's debug library is 38 MB, much smaller in release. The debug APK is 105 MB. (Measured
  again on 7 December 2026, below.)

### iOS (7 December 2026)

On iOS the Go app is a static archive (`-buildmode=c-archive`), which `laranative_build::go_app`
builds with Xcode's clang and links into the app's Rust library. `built_library!()` finds its
functions there (`linked_exports!`), as there's nothing to load.

- **It works.** `hello-go` built for the iPhone simulator (x86_64, on the Mac VM with Xcode 26.5)
  serves its welcome page and assets from Laravel Go inside the app, each request in 4 to 30 ms.
  On iOS, as on Android, the phone package uses SQLite's C.
- **Two things it needed.** Go's runtime calls the system's DNS resolver, and a static library
  can't carry that to the app's link, so `laranative run ios` adds `-lresolv` to a Go app's Xcode
  project. It also sets simulator builds unsigned, so the simulator needs no development team.
- **Not verified end to end.** On Xcode 26, the archive step of Tauri's `ios build` fails for
  simulator targets: it picks a device to archive for. So `laranative run ios` uses Tauri's
  `ios run`, which builds, installs and opens the app. That needs Simulator.app, which the VM
  can't open over SSH, so it was checked in parts: the build, then `simctl install` and `launch`.
  It also hasn't run on an iPhone yet.

### Size (7 December 2026)

`hello-go`'s library for arm64, as `laranative-build` builds it (`-trimpath -ldflags=-s -w`), is
38.9 MB, and 12.6 MB compressed, as an APK holds it and the Play Store sends it. Of its 19.2 MB
of code and data:

| | MB | |
| --- | --- | --- |
| Go's runtime and standard library, SQLite's C, and the rest | 9.9 | 52% |
| Redis's client | 3.8 | 20% |
| Laravel Go | 2.3 | 12% |
| Postgres's client (pgx) | 1.4 | 7% |
| protobuf, gRPC and OpenTelemetry | 1.8 | 9% |
| LaraNative for Go | 0.02 | |

- **What LaraNative does.** The library is stripped and built without paths. On Android it
  links SQLite's C rather than `modernc.org/sqlite`, which isn't in it at all. A release build
  carries the app's views once, in Go (the Rust shell carries a copy only in debug builds, where
  Laravel Go reads views from disk so edits show).
- **What it can't.** Redis, Postgres, gRPC and OpenTelemetry, 7 MB of code a phone app never
  runs, are imported by Laravel Go's own `laravel` package (`laravel.go`, `caches.go`,
  `queues.go`), whatever the app uses. Laravel Go putting them behind build tags, or in packages
  an app registers as it does its database drivers, would take about a third off. That's for
  Laravel to change: LaraNative won't fork it.
- **One problem, solved.** Laravel Go's SQLite driver is built on `modernc.org/libc`. Its x86_64
  port makes system calls (`lstat`, `open`, `unlink`…) that Android's seccomp filter forbids
  apps. The app is killed with `SIGSYS` on emulators and x86_64 devices, but not on arm64 phones,
  where the same library uses the `*at` calls. On Android, `laranative/phone` gives the app a
  SQLite driver built on SQLite's C instead (`mattn/go-sqlite3`, through the NDK). It has Laravel's
  settings: foreign keys, busy timeout, immediate transactions, UTC, WAL and `SQLITE_DQS=0`. It's
  worth reporting upstream to modernc.org/libc.

### Parity with Laravel Rust (7 December 2026)

| | Laravel Go |
| --- | --- |
| **The app's API** | All of Laravel Rust's: `laranative.com/go` and its packages (`dialog`, `device`, `camera`, `geolocation`, `biometrics`, `notifications`, `scanner`, `securestorage`, `share`, `file`, `browser`, `clipboard`, `network`, `system`, `haptics`, `microphone`, `audio`, `background`, `links`, and `view` for native screens, as builders or as templates in `resources/views`). Held to `conformance/`, which Laravel Rust's API writes: every call, result, event helper and screen's JSON is the same, and `conformance/markup`'s templates make the same screens. |
| **On the phone** | Requests in process; native calls; streamed responses (server-sent events) through the IPC channel, with the handler cancelled when the page stops reading; the queue beside the app, and worked until empty in its time in the background; the schedule each minute; ticks, as a server's. |
| **On this computer** | `laranative dev`: the dev server loads the app built for this computer, with the project's `.env` (and SQLite and a key of its own when it has no database or key), and LaraNative Dev opens it. |
| **Tooling** | `laranative install` recognises a Laravel Go app (`go.mod` requiring `go.laravel.com`) and writes the same `native/` a Laravel Rust app gets, with the Go app's `phone/main.go`, and requires `laranative.com/go`. `laranative-build`, from `native/build.rs`, builds the Go app for the platform Cargo builds for: Android (each ABI, with the NDK's clang), iOS (`-buildmode=c-archive`, with Xcode's clang), and this computer. `run android`, `run ios`, `--watch` and `plugin add` work as they do for Rust. |
| **Checked** | `scripts/check` runs the conformance suite and `examples/hello-go` in process. On the emulator, `hello-go`, written by `laranative install`, serves its page, makes a native call (a toast), and streams: a `fetch` of server-sent events gets each as it's sent and ends, and so does `EventSource`. |

`laranative new my-app --go` makes one: it runs Laravel's CLI (`laravel new --go`), leaves the
database out of `.env` so the dev server keeps the app's data in SQLite, and installs LaraNative.

Still open:
- **iOS on a real iPhone**: `laranative-build` already builds iOS static archives (`-buildmode=c-archive`)
  and `hello-go` runs on the iPhone simulator (see **iOS** above), but it hasn't been verified end
  to end on a physical iPhone yet.
- **A Go app's native calls in dev mode on a phone**: the dev server serves the Go app, but a
  phone hasn't yet run one of its native calls through it.
- **Quest in Go**, for the same walk-throughs on Laravel Go.
- **Size**: build tags or a slimmer set of Laravel Go packages for phones, and a release build to
  measure.
