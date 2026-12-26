//! The native features a LaraNative app can include, and what each needs on Android and iOS.
//!
//! Some are in every app, in LaraNative's bridge plugin, which only declares the permissions they
//! use. Others are plugins: native code an app includes only when it uses it, each a crate of its
//! own (`laranative-plugin-<name>`) with an Android library, a Swift package and a manifest,
//! `laranative-plugin.toml` (see [`manifest`]). LaraNative's own plugins, the modules, are in the
//! repository's `plugins/` folder, and this lists them too, checked against their manifests; an
//! app may add other people's the same way. One, `sync`, is Rust in the app itself.
//!
//! `laranative plugin add <name>` reads this to change an app; the bridge plugin reads it to say
//! which plugin a function the app doesn't have needs.

/// Native capture events that carry a completed file.
pub mod media_event {
    pub const PHOTO_TAKEN: &str = "LaraNative\\Camera\\PhotoTaken";
    pub const VIDEO_RECORDED: &str = "LaraNative\\Camera\\VideoRecorded";
    pub const MEDIA_SELECTED: &str = "LaraNative\\Camera\\MediaSelected";
    pub const RECORDED: &str = "LaraNative\\Microphone\\Recorded";
}

/// A native feature.
#[derive(Debug, Clone, Copy)]
pub struct Feature {
    /// Its name in `laranative plugin add`, such as `camera`.
    pub name: &'static str,
    /// What it does, for people.
    pub summary: &'static str,
    /// The bridge functions it adds, such as `Camera.GetPhoto`.
    pub functions: &'static [&'static str],
    pub native: Native,
    /// The Android permissions the app declares: libraries leave dangerous ones to the apps that
    /// use them, so an app never asks for what it doesn't use.
    pub android_permissions: &'static [&'static str],
    /// The iOS `Info.plist` usage descriptions it needs: the key, and what the app says by
    /// default when iOS asks the owner.
    pub ios_usage: &'static [(&'static str, &'static str)],
    /// Other `Info.plist` entries it needs, as plist XML: keys and their values.
    pub ios_plist: &'static str,
    /// The iOS entitlements it needs, as plist XML: keys and their values.
    pub ios_entitlements: &'static str,
}

/// Where a feature's native code comes from.
#[derive(Debug, Clone, Copy)]
pub enum Native {
    /// LaraNative's bridge plugin has it, on Android and iOS, in every app.
    Builtin,
    /// A plugin of LaraNative's own, built into an app only when it includes it: the crate
    /// [`plugin_crate`] names, in the repository's `plugins/<name>`.
    Module(Module),
    /// None: it's Rust, in the app itself, on the phone and on its server alike. A cargo feature of
    /// the app's `laranative` crate, named after the feature.
    App,
}

/// A plugin of LaraNative's own: what its manifest says, besides what [`Feature`] has.
#[derive(Debug, Clone, Copy)]
pub struct Module {
    /// The plugin it builds on, which the app includes with it: push shows notifications.
    pub requires: Option<&'static str>,
    /// The native events it sends, such as a notification tapped.
    pub events: &'static [&'static str],
    /// The parts of native screens it draws, by node type, such as the maps plugin's `map`.
    pub components: &'static [&'static str],
    /// Whether it has a Swift package. Maps and video don't: iOS draws them with MapKit and AVKit,
    /// in every app, and only Android needs a library for them.
    pub ios: bool,
    /// Whether LaraNative Dev has it, for trying an app without building it.
    pub dev: bool,
}

/// The node types of native screens that LaraNative draws itself, on Android and iOS: a plugin's
/// parts of screens (`components`) can't be one of these. `conformance/screens.json` uses each.
pub const SCREEN_NODES: &[&str] = &[
    "badge",
    "button",
    "card",
    "checkbox",
    "chips",
    "clock",
    "column",
    "date",
    "disclosure",
    "divider",
    "empty",
    "field",
    "grid",
    "icon",
    "image",
    "item",
    "menu",
    "pager",
    "progress",
    "radio",
    "richtext",
    "row",
    "section",
    "segmented",
    "select",
    "slider",
    "spacer",
    "stepper",
    "tabs",
    "text",
    "toggle",
];

/// Bridge functions LaraNative registers for its own use, which no feature lists: the runtime
/// calls them, not apps.
pub const INTERNAL_FUNCTIONS: &[&str] = &["Background.Finished"];

/// The prefix of the bridge's own commands for native screens, such as `View.Show`: no function in
/// the registry can have it.
pub const SCREEN_COMMANDS: &str = "View.";

/// The prefix of LaraNative's own events, such as `LaraNative\Notifications\NotificationTapped`:
/// another's plugin names its events otherwise.
pub const OWN_EVENTS: &str = "LaraNative\\";

/// Whether the bridge function `function` is LaraNative's own: a feature's, its own plugins', or
/// one it uses itself.
pub fn is_own_function(function: &str) -> bool {
    INTERNAL_FUNCTIONS.contains(&function) || function.starts_with(SCREEN_COMMANDS) || feature_of(function).is_some()
}

/// Whether the native event `event` is LaraNative's own.
pub fn is_own_event(event: &str) -> bool {
    event.starts_with(OWN_EVENTS)
        || FEATURES.iter().filter_map(Feature::module).any(|module| module.events.contains(&event))
}

/// Whether the part of native screens `component` is LaraNative's own: a node it draws, or one of
/// its plugins' components.
pub fn is_own_component(component: &str) -> bool {
    SCREEN_NODES.contains(&component)
        || FEATURES.iter().filter_map(Feature::module).any(|module| module.components.contains(&component))
}

/// The crate of the plugin `name`, LaraNative's or anyone's: `laranative-plugin-<name>`.
pub fn plugin_crate(name: &str) -> String {
    format!("laranative-plugin-{name}")
}

impl Feature {
    /// Whether every app has it with nothing to add: built in, and needing no permission.
    pub const fn is_always_on(&self) -> bool {
        matches!(self.native, Native::Builtin)
            && self.android_permissions.is_empty()
            && self.ios_usage.is_empty()
            && self.ios_plist.is_empty()
            && self.ios_entitlements.is_empty()
    }

    /// Whether it's the app's own Rust, a cargo feature of its `laranative` crate.
    pub const fn is_app_feature(&self) -> bool {
        matches!(self.native, Native::App)
    }

    pub const fn module(&self) -> Option<&Module> {
        match &self.native {
            Native::Module(module) => Some(module),
            Native::Builtin | Native::App => None,
        }
    }

    /// For one of LaraNative's own plugins, its `NativePlugin` class on Android, which its library's
    /// `META-INF/services` names: `com.laranative.plugin.<name>.<Name>Plugin`.
    pub fn android_class(&self) -> Option<String> {
        self.module()?;
        let mut capital = self.name.chars();
        let first = capital.next()?.to_ascii_uppercase();
        Some(format!("com.laranative.plugin.{}.{first}{}Plugin", self.name, capital.as_str()))
    }
}

/// A notification was tapped, opening the app or bringing it back: its `id`, and its `data` (the
/// `extra` it was shown with, or a push's data).
pub const NOTIFICATION_TAPPED: &str = "LaraNative\\Notifications\\NotificationTapped";

/// The phone has a push token for the app, new or changed: its `token`, for the app's server.
pub const PUSH_TOKEN: &str = "LaraNative\\Push\\TokenGenerated";

/// A push arrived while the app was open: its `title`, `body` and `data`.
pub const PUSH_RECEIVED: &str = "LaraNative\\Notifications\\PushReceived";

/// The phone moved, while the app follows it: its `timestamp`, and its `coords`.
pub const GEOLOCATION_MOVED: &str = "LaraNative\\Geolocation\\Moved";

/// The phone gave the app time in the background, as [`Background.WhenOnline`](FEATURES) asked:
/// its listeners send what's waiting, while the app may be closed. On Android the app's own
/// screens may not be up, so native calls that need them are unavailable.
pub const BACKGROUND_RUN: &str = "LaraNative\\Background\\Run";

/// iOS's name for the app's background task: the app's bundle ID, then this.
pub const BACKGROUND_TASK: &str = "laranative.background";

/// The features LaraNative knows.
pub const FEATURES: &[Feature] = &[
    // In every app...
    Feature {
        name: "dialog",
        summary: "Alerts with buttons, and toasts",
        functions: &["Dialog.Alert", "Dialog.Toast"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "device",
        summary: "The device's name, model, battery, vibration and flashlight",
        functions: &[
            "Device.GetId",
            "Device.GetInfo",
            "Device.GetBatteryInfo",
            "Device.Vibrate",
            "Device.Flashlight",
            "Device.ToggleFlashlight",
        ],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "audio",
        summary: "Play and stop local audio recordings",
        functions: &["Audio.Play", "Audio.Stop"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "microphone",
        summary: "Recording audio, with its level as it records",
        functions: &[
            "Microphone.Start",
            "Microphone.Stop",
            "Microphone.Pause",
            "Microphone.Resume",
            "Microphone.GetStatus",
            "Microphone.GetLevel",
            "Microphone.GetRecording",
        ],
        native: Native::Builtin,
        // The microphone, and (Android 14 and later) its foreground service, to record with the screen locked
        android_permissions: &["android.permission.RECORD_AUDIO", "android.permission.FOREGROUND_SERVICE_MICROPHONE"],
        ios_usage: &[("NSMicrophoneUsageDescription", "The microphone records the sound you add.")],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "camera",
        summary: "Photos and videos from the camera, and photos and videos picked from the library",
        functions: &["Camera.GetPhoto", "Camera.RecordVideo", "Camera.PickMedia"],
        native: Native::Builtin,
        android_permissions: &["android.permission.CAMERA"],
        ios_usage: &[
            ("NSCameraUsageDescription", "The camera takes the photos and videos you add."),
            ("NSMicrophoneUsageDescription", "The microphone records sound with your videos."),
            ("NSPhotoLibraryUsageDescription", "You can add photos and videos from your library."),
        ],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "share",
        summary: "The system's share sheet, for links, text and files",
        functions: &["Share.Url", "Share.File"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "contacts",
        summary: "A contact's phone number or email address, picked with the phone's own picker",
        functions: &["Contacts.Pick"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "calendar",
        summary: "Adding an event to the phone's calendar, with its own screen",
        functions: &["Calendar.Add"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "file",
        summary: "Picking files with the phone's own picker, showing them in its viewer, and moving and copying them",
        functions: &["File.Pick", "File.Open", "File.Move", "File.Copy"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "browser",
        summary: "Opening links in the browser, in the app, or to sign in",
        functions: &["Browser.Open", "Browser.OpenInApp", "Browser.OpenAuth"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "clipboard",
        summary: "Copying and pasting text",
        functions: &["Clipboard.WriteText", "Clipboard.ReadText"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "network",
        summary: "Whether the phone is online, and how",
        functions: &["Network.Status"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "system",
        summary: "The app's settings, the screen kept awake, upright or private, and when the app is left and opened",
        functions: &["System.OpenAppSettings", "System.KeepAwake", "System.Orientation", "System.PrivacyScreen"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "secure-storage",
        summary: "Secrets kept encrypted by the device: the Android Keystore and the iOS Keychain",
        functions: &["SecureStorage.Set", "SecureStorage.Get", "SecureStorage.Delete"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "background",
        summary: "Work that runs once the phone is online, even with the app closed, such as an outbox",
        functions: &["Background.WhenOnline"],
        native: Native::Builtin,
        android_permissions: &[],
        ios_usage: &[],
        // A processing task, which can wait for the network, by the name the bridge registers...
        ios_plist: "    <key>UIBackgroundModes</key>\n    <array>\n        <string>processing</string>\n    </array>\n    <key>BGTaskSchedulerPermittedIdentifiers</key>\n    <array>\n        <string>$(PRODUCT_BUNDLE_IDENTIFIER).laranative.background</string>\n    </array>\n",
        ios_entitlements: "",
    },
    Feature {
        name: "sync",
        summary: "Documents several phones edit, offline or not, that merge by themselves (Yjs), with your server in between",
        functions: &[],
        native: Native::App,
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    // In the apps that include them...
    Feature {
        name: "scanner",
        summary: "QR codes and barcodes, read with the camera",
        functions: &["Scanner.Scan", "Scanner.Cancel", "Scanner.CheckPermissions", "Scanner.RequestPermissions"],
        native: Native::Module(Module { requires: None, events: &[], components: &[], ios: true, dev: true }),
        android_permissions: &["android.permission.CAMERA"],
        ios_usage: &[("NSCameraUsageDescription", "The camera reads QR codes and barcodes.")],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "biometrics",
        summary: "Face ID, fingerprints, or the device's PIN, to confirm it's the owner",
        functions: &["Biometrics.Status", "Biometrics.Prompt"],
        native: Native::Module(Module { requires: None, events: &[], components: &[], ios: true, dev: true }),
        android_permissions: &["android.permission.USE_BIOMETRIC"],
        ios_usage: &[("NSFaceIDUsageDescription", "Face ID confirms it's you.")],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "geolocation",
        summary: "Where the phone is, and where it goes while the app's open",
        functions: &[
            "Geolocation.GetCurrentPosition",
            "Geolocation.Watch",
            "Geolocation.StopWatching",
            "Geolocation.CheckPermissions",
            "Geolocation.RequestPermissions",
        ],
        native: Native::Module(Module {
            requires: None,
            events: &[GEOLOCATION_MOVED],
            components: &[],
            ios: true,
            dev: true,
        }),
        android_permissions: &["android.permission.ACCESS_COARSE_LOCATION", "android.permission.ACCESS_FINE_LOCATION"],
        ios_usage: &[("NSLocationWhenInUseUsageDescription", "Your location is saved with what you add.")],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "maps",
        summary: "Maps with pins, in native screens: MapKit on iOS, MapLibre on Android",
        functions: &[],
        native: Native::Module(Module { requires: None, events: &[], components: &["map"], ios: false, dev: true }),
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "video",
        summary: "Videos in native screens: AVKit on iOS, Media3's ExoPlayer on Android",
        functions: &[],
        native: Native::Module(Module { requires: None, events: &[], components: &["video"], ios: false, dev: true }),
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "review",
        summary: "The phone's own request for a rating: Google Play's in-app review, the App Store's",
        functions: &["Review.Request"],
        native: Native::Module(Module { requires: None, events: &[], components: &[], ios: true, dev: true }),
        android_permissions: &[],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "purchases",
        summary: "In-app purchases and subscriptions: Google Play Billing, StoreKit",
        functions: &["Purchases.Products", "Purchases.Buy", "Purchases.Owned", "Purchases.Finish"],
        native: Native::Module(Module { requires: None, events: &[], components: &[], ios: true, dev: true }),
        android_permissions: &["com.android.vending.BILLING"],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "photos",
        summary: "Saving photos and videos to the phone's library",
        functions: &["Photos.Save"],
        native: Native::Module(Module { requires: None, events: &[], components: &[], ios: true, dev: true }),
        android_permissions: &[],
        ios_usage: &[("NSPhotoLibraryAddUsageDescription", "Photos and videos you save go to your library.")],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "haptics",
        summary: "Taps and buzzes, to confirm an action or flag a problem",
        functions: &["Haptics.Impact", "Haptics.Notification", "Haptics.Selection", "Haptics.Vibrate"],
        native: Native::Module(Module { requires: None, events: &[], components: &[], ios: true, dev: true }),
        android_permissions: &["android.permission.VIBRATE"],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "notifications",
        summary: "Notifications now, later, or every day or week, even with the app closed",
        functions: &[
            "Notifications.Show",
            "Notifications.Cancel",
            "Notifications.Pending",
            "Notifications.CheckPermissions",
            "Notifications.RequestPermissions",
            "Notifications.SetBadge",
        ],
        native: Native::Module(Module {
            requires: None,
            events: &[NOTIFICATION_TAPPED],
            components: &[],
            ios: true,
            dev: true,
        }),
        android_permissions: &["android.permission.POST_NOTIFICATIONS"],
        ios_usage: &[],
        ios_plist: "",
        ios_entitlements: "",
    },
    Feature {
        name: "push",
        summary: "Notifications from your server: Firebase Cloud Messaging on Android, APNs on iOS",
        functions: &[
            "Notifications.RegisterForPush",
            "Notifications.UnregisterForPush",
            "Notifications.PushConfigured",
        ],
        native: Native::Module(Module {
            requires: Some("notifications"),
            events: &[PUSH_TOKEN, PUSH_RECEIVED],
            components: &[],
            ios: true,
            // ...whose pushes are addressed to the app, so LaraNative Dev can't receive them.
            dev: false,
        }),
        android_permissions: &["android.permission.POST_NOTIFICATIONS"],
        ios_usage: &[],
        ios_plist: "",
        // APNs's: a development build gets development pushes; Xcode signs an App Store build
        // for production...
        ios_entitlements: "    <key>aps-environment</key>\n    <string>development</string>\n",
    },
];

/// A feature by its name in `laranative plugin add`.
pub fn feature(name: &str) -> Option<&'static Feature> {
    FEATURES.iter().find(|feature| feature.name == name)
}

/// The feature a bridge function belongs to.
pub fn feature_of(function: &str) -> Option<&'static Feature> {
    FEATURES.iter().find(|feature| feature.functions.contains(&function))
}

#[cfg(any(test, feature = "manifest"))]
pub mod manifest;
#[cfg(any(test, feature = "updates"))]
pub mod updates;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_functions_are_unique() {
        let mut names: Vec<_> = FEATURES.iter().map(|feature| feature.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), FEATURES.len());

        let mut functions: Vec<_> = FEATURES.iter().flat_map(|feature| feature.functions.iter().copied()).collect();
        let count = functions.len();
        functions.sort_unstable();
        functions.dedup();
        assert_eq!(functions.len(), count);
    }

    #[test]
    fn push_is_a_plugin_of_its_own_that_brings_notifications() {
        let push = feature("push").and_then(Feature::module).unwrap();
        assert_eq!(push.requires, Some("notifications"));
        assert_eq!(feature_of("Notifications.RegisterForPush").map(|feature| feature.name), Some("push"));
        assert_eq!(feature_of("Notifications.Show").map(|feature| feature.name), Some("notifications"));
        for feature in FEATURES.iter().filter(|feature| feature.module().is_some()) {
            if let Some(required) = feature.module().and_then(|module| module.requires) {
                assert!(
                    self::feature(required).and_then(Feature::module).is_some(),
                    "{} requires {required}",
                    feature.name
                );
            }
        }
    }

    #[test]
    fn components_are_one_plugins_each() {
        let mut components: Vec<_> =
            FEATURES.iter().filter_map(Feature::module).flat_map(|module| module.components.iter().copied()).collect();
        let count = components.len();
        components.sort_unstable();
        components.dedup();
        assert_eq!(components.len(), count);
        assert!(components.iter().all(|component| !SCREEN_NODES.contains(component)), "{components:?}");
        assert!(is_own_component("map") && is_own_component("text") && !is_own_component("chart"));
        assert!(is_own_function("Background.Finished") && is_own_function("View.Show"));
        assert!(is_own_event("LaraNative\\Push\\TokenGenerated") && !is_own_event("BatterySaver\\Changed"));
    }

    /// The repository's file `path`, when it's there: none in a published crate.
    fn repository_file(path: &str) -> Option<String> {
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)).ok()
    }

    #[test]
    fn the_screens_conformance_draws_are_laranatives_nodes() {
        let Some(screens) = repository_file("conformance/screens.json") else { return };
        // Each `"type": "..."` of a node (an action's, under `"on"`, is a tap's: `visit`, `submit`...).
        let actions = ["back", "open", "reload", "replace", "submit", "visit"];
        for part in screens.split("\"type\": \"").skip(1) {
            let kind = part.split('"').next().unwrap_or_default();
            assert!(
                actions.contains(&kind) || is_own_component(kind),
                "conformance/screens.json draws `{kind}`, which isn't in SCREEN_NODES or a plugin's components"
            );
        }
    }

    #[test]
    fn the_bridges_functions_are_the_catalogs() {
        // The functions the bridge registers on each platform, by name...
        let kotlin =
            repository_file("crates/tauri-plugin-laranative/android/src/main/java/com/laranative/bridge/Plugins.kt");
        let swift = repository_file("crates/tauri-plugin-laranative/ios/Sources/Functions/Functions.swift");
        let (Some(kotlin), Some(swift)) = (kotlin, swift) else { return };
        let registered = |text: &str, before: &str| -> Vec<String> {
            text.split(before).skip(1).filter_map(|part| part.split('"').next().map(str::to_owned)).collect()
        };
        let kotlin = registered(&kotlin, "register(\"");
        let swift: Vec<String> = registered(&swift, "\n        \"");
        assert!(kotlin.len() > 30 && swift.len() > 30, "{kotlin:?} {swift:?}");
        // ...are the catalog's, and the same on both.
        for function in kotlin.iter().chain(&swift) {
            assert!(is_own_function(function), "the bridge registers `{function}`, which the catalog hasn't got");
        }
        let (mut kotlin, mut swift) = (kotlin, swift);
        kotlin.sort();
        swift.sort();
        assert_eq!(kotlin, swift, "Android's and iOS's bridges register different functions");
    }

    #[test]
    fn functions_belong_to_their_features() {
        assert_eq!(feature_of("Biometrics.Prompt").map(|feature| feature.name), Some("biometrics"));
        assert!(feature("scanner").and_then(Feature::module).is_some());
        assert_eq!(plugin_crate("scanner"), "laranative-plugin-scanner");
    }
}
