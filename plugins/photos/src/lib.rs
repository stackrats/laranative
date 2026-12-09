//! LaraNative's photos plugin: saving photos and videos to the phone's library. This crate
//! carries its native code, which the app's build links: its Android library (`android/`) and
//! Swift package (`ios/`), with its manifest, `laranative-plugin.toml`. Apps call it through
//! `laranative::photos` in Rust, and `laranative.com/go/photos` in Go.
