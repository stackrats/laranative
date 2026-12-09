//! LaraNative's video plugin: videos in native screens. This crate carries its native code, which
//! the app's build links: its Android library (`android/`) and Swift package (`ios/`), with its
//! manifest, `laranative-plugin.toml`. Apps call it through `laranative::view::video` in Rust,
//! and `laranative.com/go/view` in Go.
