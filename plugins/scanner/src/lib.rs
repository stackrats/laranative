//! LaraNative's scanner plugin: QR codes and barcodes, read with the camera. This crate carries
//! its native code, which the app's build links: its Android library (`android/`) and Swift
//! package (`ios/`), with its manifest, `laranative-plugin.toml`. Apps call it through
//! `laranative::scanner` in Rust, and `laranative.com/go/scanner` in Go.
