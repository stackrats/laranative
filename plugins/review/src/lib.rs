//! LaraNative's review plugin: the phone's own request for a rating. This crate carries its
//! native code, which the app's build links: its Android library (`android/`) and Swift package
//! (`ios/`), with its manifest, `laranative-plugin.toml`. Apps call it through
//! `laranative::review` in Rust, and `laranative.com/go/review` in Go.
