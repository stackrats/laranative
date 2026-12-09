//! LaraNative's haptics plugin: taps and buzzes. This crate carries its native code, which the
//! app's build links: its Android library (`android/`) and Swift package (`ios/`), with its
//! manifest, `laranative-plugin.toml`. Apps call it through `laranative::haptics` in Rust, and
//! `laranative.com/go/haptics` in Go.
