//! LaraNative's geolocation plugin: where the phone is. This crate carries its native code, which
//! the app's build links: its Android library (`android/`) and Swift package (`ios/`), with its
//! manifest, `laranative-plugin.toml`. Apps call it through `laranative::geolocation` in Rust,
//! and `laranative.com/go/geolocation` in Go.
