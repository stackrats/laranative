//! LaraNative's purchases plugin: in-app purchases and subscriptions. This crate carries its
//! native code, which the app's build links: its Android library (`android/`) and Swift package
//! (`ios/`), with its manifest, `laranative-plugin.toml`. Apps call it through
//! `laranative::purchases` in Rust, and `laranative.com/go/purchases` in Go.
