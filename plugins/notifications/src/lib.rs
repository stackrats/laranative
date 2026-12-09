//! LaraNative's notifications plugin: notifications now or scheduled, even with the app closed.
//! This crate carries its native code, which the app's build links: its Android library
//! (`android/`) and Swift package (`ios/`), with its manifest, `laranative-plugin.toml`. Apps
//! call it through `laranative::notifications` in Rust, and `laranative.com/go/notifications` in
//! Go.
