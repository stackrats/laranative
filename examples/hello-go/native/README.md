# Hello Go, as a phone app

`examples/hello-go` is a Laravel Go app from `laravel new --go`, with one route added:
`/native/toast` calls `laranative.Toast(...)`. This directory is its phone app, a Tauri shell like
the Laravel Rust examples' with the framework swapped. See [`docs/backends.md`](../../../docs/backends.md).

- `../phone/main.go` builds the app as a library: `phone.Use(bootstrap.Options)`, from
  `laranative.com/go/phone` (`go/` in this repository).
- `build.rs` is `laranative_build::go_app()`: it cross-compiles the app for Android with the NDK's
  clang (`libgoapp.so`), beside this crate's own library, or for this computer.
- `src/lib.rs` is `laranative_runtime::app!`, with `built_library!()` as its framework: the library
  `build.rs` built, through LaraNative's application interface ([`docs/abi.md`](../../../docs/abi.md)).
  It uses `laranative-runtime` with the `library` feature and without `laravel-rust`, so there's
  no Laravel Rust in this app.

```sh
cd examples/hello-go && npm ci && npm run build     # the frontend, which the app carries
cd native
GO=~/sdk/go1.27.4/bin/go NDK_HOME=~/Android/Sdk/ndk/<version> \
    cargo tauri android build --debug --apk --target x86_64
adb install -r gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

The same app runs on this computer as Laravel Go has it: `cd examples/hello-go && laravel dev`.
