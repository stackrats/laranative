//! Notebook as a phone app: LaraNative's shell, with the Laravel app running inside it.
//! The shell is laranative-runtime's (`app!`), so a newer version of the crate brings its changes.

laranative_runtime::app! {
    name: "Notebook",
    framework: app::configure(),
    start: "/",
    native_only: true,
}
