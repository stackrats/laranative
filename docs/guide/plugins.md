# Writing a plugin

A plugin brings native code into an app that uses it, and nothing into an app that doesn't. This page covers how one is made: its manifest, its Kotlin and Swift, its Rust and Go APIs, and adding it to an app.

LaraNative's own plugins (the scanner, maps, push and the rest) and anyone else's are built the same way, and an app adds one with `laranative plugin add`. [`examples/plugins/battery-saver`](https://github.com/stackrats/laranative/tree/main/examples/plugins/battery-saver) is a complete
one, small enough to copy: one function, `BatterySaver.Status`, and one event,
`BatterySaver\Changed`, with Kotlin, Swift, a Rust API and a Go API. Gallery includes it, and shows
it on its phone screen.

```text
battery-saver/
  laranative-plugin.toml   its manifest: name, functions, events, what it needs on each phone
  Cargo.toml               the crate, laranative-plugin-battery-saver, with links set to its name
  build.rs                 laranative_build::plugin()
  src/lib.rs               its Rust API, which calls laranative::call
  android/                 its Android library: a Gradle project, with a NativePlugin
  ios/                     its Swift package, with a NativePlugin
  go/                      its Go API, which calls laranative.Call
```

## The crate

The crate carries all of it, so a plugin goes wherever Cargo goes: a folder, Git, crates.io.
It's named `laranative-plugin-<name>`, after the plugin, with `links` the same, and its build
script is `laranative_build::plugin()` (with `laranative-build`'s default features off, so an
app's server never builds Tauri). That checks the manifest, and tells the app's build where the
native code is: Tauri's build includes the Android library in the app's Gradle build, as
`:laranative-plugin-<name>`, and the app's build script links the Swift package on iOS. Its
`src/lib.rs` is its Rust API, if it has one.

## The manifest

The manifest, `laranative-plugin.toml`, uses the same format for every plugin. Installing a
plugin means trusting its build scripts and the native code it runs inside your app.

```toml
name = "battery-saver"                  # lowercase letters, digits, hyphens: the crate's name follows
summary = "Whether the phone is saving its battery, and an event when that changes"
functions = ["BatterySaver.Status"]     # the bridge functions it registers
events = ["BatterySaver\\Changed"]      # the native events it sends
components = []                         # the native screen components it registers
requires = []                           # LaraNative's own plugins it builds on, added with it

[android]
project = "android"                     # its Android library, a Gradle project in the plugin...
# library = "com.example:battery-saver:1.0.0"   ...or one from Maven instead
permissions = []                        # what the app's manifest declares for it
application = ""                        # XML for the app manifest's <application>, such as a key's <meta-data>

[ios]
package = "ios"                         # its Swift package, a folder in the plugin
product = "BatterySaver"                # the library product the app's build links
plist = ""                              # other Info.plist entries, as plist XML
entitlements = ""                       # entitlements, as plist XML, such as push's aps-environment

[ios.usage]                             # the usage descriptions iOS asks with, by key
# NSMotionUsageDescription = "It counts your steps."
```

A plugin's own libraries, such as a vendor's SDK, are its Gradle project's dependencies and its
Swift package's (which may come from a URL); the manifest names only what the app itself must say.
Use unique names for functions, events and components. The installer rejects names that
LaraNative or another installed plugin already owns.

## On Android

On Android, the library implements `com.laranative.bridge.NativePlugin`, and names the class in
`src/main/resources/META-INF/services/com.laranative.bridge.NativePlugin`, where the bridge finds
it with `ServiceLoader` as the app starts (R8 keeps it: the bridge's rules keep every
`NativePlugin`). Its `build.gradle.kts` depends on `project(":tauri-plugin-laranative")`.

```kotlin
class BatterySaverPlugin : NativePlugin {
    override fun register(plugin: PluginContext) {
        val power = plugin.context.getSystemService(PowerManager::class.java)
        plugin.function("BatterySaver.Status") { JSONObject().put("on", power.isPowerSaveMode) }
        // ...and plugin.send("BatterySaver\\Changed", JSONObject().put("on", ...)) when it changes.
    }
}
```

- A function (`NativeFunction`) gets its call's parameters and answers with a `JSONObject` or a
  `JSONArray`, or throws `NativeError(code, message)`. Each call runs on a thread of its own, so it
  may wait: `answerLater { reply -> ... }` answers from a library's callback, and
  `plugin.onMain { }` runs on the main thread and waits for it.
- `PluginContext` has the app's `activity` now (it can change: don't keep it) and `context`, the
  registry (`function`), events (`send`, or `EventSink.send` from a service), permission prompts
  (`allows`, `ask`), and other apps' screens (`launch`).
- The hooks are optional: `onListening` (Rust listens now: send what came before, such as the tap
  that opened the app), `onNewIntent`, `onResume`, `onPause`, and `onActivityEnded` (end what's
  under way on the activity, such as a scan).
- A plugin may draw a part of native screens: `plugin.component("map", component)`, a
  `NativeComponent` that makes a view for the screen JSON's nodes of that type, as the maps and
  video plugins do.

## On iOS

On iOS, the Swift package depends on LaraNative's plugin interface at `.laranative`. The app
build copies the Swift package and the interface into its build output. Export a C function
named `laranative_plugin_<name>`, using underscores for hyphens.

```swift
// Package.swift: dependencies: [.package(name: "LaraNative", path: ".laranative")]
import LaraNative

final class BatterySaverPlugin: NativePlugin {
    func register(_ plugin: PluginContext) {
        plugin.function("BatterySaver.Status") { call in
            call.answer(["on": ProcessInfo.processInfo.isLowPowerModeEnabled])
        }
    }
}

@_cdecl("laranative_plugin_battery_saver")
public func laranativeBatterySaverPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(BatterySaverPlugin())
}
```

- A function gets a `FunctionCall`, with its `parameters`, and answers it once, now or later, from
  any thread: `call.answer([...])`, `call.answer(list:)`, or `call.fail(FunctionError(code, message))`.
- Events go with `plugin.send(event, payload)`, or `EventSink.send`. `listening()` is the one hook:
  Rust listens now. A plugin that needs the app delegate's callbacks adds them itself, as push does
  for APNs's token, so apps without it don't carry them.
- The app's build script (`laranative_build::rust_app()`, or `go_app()`) builds each plugin's
  package, links it, and links a list of their `laranative_plugin_<name>` functions, which the
  bridge registers as the app starts.

## The Rust API

The Rust API is the crate's: functions that call `laranative::call`, and the names of its
events, for listeners to compare with `NativeEvent::is`. Outside a native app, calls fail with
`Error::Unavailable`, as LaraNative's own do. A test can install a fake phone with
`laranative::install` (the example's does).

```rust
pub async fn is_on() -> Result<bool, laranative::Error> {
    let answer = laranative::call("BatterySaver.Status", json!({})).await?;
    // ...
}
```

## The Go API

The Go API is a Go module that calls `laranative.Call`, as `laranative.com/go`'s packages do;
a Laravel Go app requires it in its `go.mod` (with a `replace` for a folder on this computer).

## Adding it to an app

```sh
laranative plugin add ./plugins/battery-saver                 # a folder, from where laranative runs
laranative plugin remove battery-saver                        # takes away all add brought
```

The battery-saver example is local. For a plugin published on crates.io, pass `<crate-name>@<version>` in place of the folder path.

Adding one lists it in `native/Cargo.toml` (`[package.metadata.laranative] plugins`), adds its crate
to `native/Cargo.toml`'s mobile builds' dependencies (and, for a Laravel Rust app, to the app's own
`Cargo.toml`, for its Rust API), adds what it `requires`, and writes what its manifest asks for into
the app, as it does for LaraNative's own. `remove` takes all of it out again, and the plugins that
require it. The next build includes the native code; without the crate, the app has none of it,
and nothing names it. A plugin's name can't be one of LaraNative's own.

## Checking it

Add it to an app, run the app on a phone or emulator, and call it. Kotlin compiles as the app's Android build does; Swift needs a Mac with Xcode, where `laranative run ios` builds the app with the plugin. A test of the Rust API can install a fake phone with `laranative::install`, and answer the plugin's functions as the phone would.
