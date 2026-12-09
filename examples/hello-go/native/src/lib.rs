//! Hello Go as a phone app: LaraNative's shell, with the Laravel Go app running inside it, as the
//! library build.rs builds beside this one. See docs/backends.md.

laranative_runtime::app! {
    name: "Hello Go",
    framework: laranative_runtime::built_library!(),
}
