# Battery saver, an example plugin

A complete LaraNative plugin of someone else's, small enough to copy: whether the phone is saving
its battery (Battery Saver on Android, Low Power Mode on iOS), with one function,
`BatterySaver.Status`, and one event, `BatterySaver\Changed`. "Writing a plugin" in
`docs/development.md` explains each part.

| Path | What |
| --- | --- |
| `laranative-plugin.toml` | Its manifest |
| `Cargo.toml`, `build.rs` | Its crate, `laranative-plugin-battery-saver`, whose build script tells the app's build where its native code is |
| `src/lib.rs` | Its Rust API: `is_on()`, `CHANGED`, `changed(&event)` |
| `android/` | Its Android library: `BatterySaverPlugin`, a `NativePlugin` |
| `ios/` | Its Swift package: `BatterySaverPlugin`, and `laranative_plugin_battery_saver` |
| `go/` | Its Go API: `batterysaver.IsOn(ctx)`, `batterysaver.Changed` |

Gallery includes it (`laranative plugin add ../plugins/battery-saver`, from `examples/gallery`),
and its phone screen shows whether the phone is saving its battery, and reloads as that changes.
