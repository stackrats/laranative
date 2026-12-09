# LaraNative's own plugins

Each folder contains a plugin that an app can add, for example with `laranative plugin add scanner`.
Adding it links its native code and applies the settings it needs on Android and iOS.

Each plugin is a crate named `laranative-plugin-<name>`. Third-party plugins follow the same
structure. [Writing a plugin](../docs/guide/plugins.md) · [Battery saver example](../examples/plugins/battery-saver)

- `laranative-plugin.toml`, its manifest: its functions, events and the parts of native screens it
  draws (`components`), which are its own alone, and what the app needs for it on each phone,
  which `laranative plugin add` writes into the app;
- `android/`, its Android library, whose `NativePlugin` registers its functions with the bridge,
  found by `ServiceLoader`, as `com.laranative.plugin.<name>.<Name>Plugin`;
- `ios/`, its Swift package, whose `NativePlugin` the app's build links, from a copy in its own
  output, and the bridge registers. (Maps and video have none: iOS draws them with MapKit and
  AVKit, in every app.)

Their Rust API is `laranative::<name>`, and their Go API `laranative.com/go/<name>`, as the
features every app has are. `laranative-catalog` lists them too, and its tests hold it to these
manifests.
