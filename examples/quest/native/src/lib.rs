//! Quest as a phone app: LaraNative's shell, with the Laravel app running inside it. Every screen
//! is native, drawn by Jetpack Compose on Android and SwiftUI on iOS; the Vue pages are the
//! website's, which phones never show. `laranative run android --native-only` builds it with no
//! WebView at all. Its background work (sending results saved offline) runs without its screens
//! when the app is closed.

laranative_runtime::app! {
    name: "Quest",
    framework: app::configure(),
    start: "/",
    native_only: true,
}
