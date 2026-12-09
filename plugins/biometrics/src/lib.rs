//! LaraNative's biometrics plugin: Face ID, fingerprints, or the device's PIN, to confirm it's
//! the owner. This crate carries its native code, which the app's build links: its Android
//! library (`android/`) and Swift package (`ios/`), with its manifest, `laranative-plugin.toml`.
//! Apps call it through `laranative::biometrics` in Rust, and `laranative.com/go/biometrics` in
//! Go.
