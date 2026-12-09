//! LaraNative's push plugin: notifications from your server. This crate carries its native code,
//! which the app's build links: its Android library (`android/`) and Swift package (`ios/`), with
//! its manifest, `laranative-plugin.toml`. Apps call it through `laranative::push` in Rust, and
//! `laranative.com/go/push` in Go.
