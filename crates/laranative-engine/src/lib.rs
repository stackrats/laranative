//! Everything the LaraNative tooling does, as a library any client can drive.
//!
//! The `laranative` command is one client; a desktop app can be another. Neither reimplements
//! anything: they call the engine and show the [`Event`]s it reports. The engine never prints.
//!
//! - [`doctor`]: what this machine has, what's missing, and how to fix it.
//! - [`toolchain`]: finds Rust, Node, the Tauri CLI, the JDK and the Android SDK, NDK and `adb`,
//!   so nobody has to set `ANDROID_HOME`, `NDK_HOME` or `JAVA_HOME` by hand.
//! - [`project`]: recognises a Laravel Rust app and the workspace it's in.
//! - [`install`]: adds LaraNative to an app: its phone app in `native/`, and the dependency.
//! - [`frontend`]: builds the app's frontend, which the phone app embeds.
//! - [`android`]: generates, builds, installs and launches the Android app.
//! - [`dev`]: serves the app for LaraNative Dev and restarts it when files change, with the dev
//!   console: what the app does, and the phones and emulators to run it on, preview and inspect.
//! - [`signing`]: creates the Android upload key and signs release builds with it.
//! - [`dev_app`]: builds LaraNative Dev from a checkout, for the dev server to offer phones.
//! - [`plugins`]: the native features an app includes, with what each needs on Android and iOS.
//! - [`links`]: the links that open the app: its website's (App Links, Universal Links), or its
//!   own scheme's.
//! - [`updates`]: updates over the air: new web files and views for the phones that have the app.
//! - [`new`]: creates a Laravel Rust app with LaraNative installed.
//! - [`starter`]: the starter kit `new --starter` adds: Tasks and Account tabs, synced with the
//!   app's server.
//!
//! This crate is development tooling. Apps never depend on it; they depend on `laranative`.

pub mod android;
pub mod appearance;
mod changes;
pub mod config;
pub mod dev;
pub mod dev_app;
pub mod doctor;
pub mod events;
pub mod frontend;
pub mod install;
pub mod ios;
pub mod links;
pub mod native;
pub mod new;
pub mod plugins;
mod process;
pub mod project;
pub mod push;
pub mod quick;
pub mod signing;
pub mod starter;
mod template;
pub mod toolchain;
pub mod updates;
pub mod vue;

use std::path::PathBuf;

pub use events::{Event, Reporter};

/// Why an engine job failed, in words a person can act on.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no Laravel Rust app here: no Cargo.toml in `{0}` or above it depends on `laravel-rust`")]
    NotALaravelApp(PathBuf),
    #[error("LaraNative is already installed: `{0}` exists")]
    AlreadyInstalled(PathBuf),
    #[error("`{identifier}` isn't a valid app ID: {reason}")]
    InvalidIdentifier { identifier: String, reason: &'static str },
    #[error("couldn't read `{path}`: {source}")]
    Read { path: PathBuf, source: std::io::Error },
    #[error("couldn't write `{path}`: {source}")]
    Write { path: PathBuf, source: std::io::Error },
    #[error("`{path}` isn't valid TOML: {message}")]
    Toml { path: PathBuf, message: String },
    #[error("`{path}` doesn't have the shape LaraNative expects: {message}")]
    Manifest { path: PathBuf, message: String },
    #[error("LaraNative isn't installed in this app yet: run `laranative install`")]
    NotInstalled,
    #[error("couldn't run `{program}`: {source}")]
    Spawn { program: String, source: std::io::Error },
    #[error("`{command}` failed{}", .code.map(|code| format!(" (exit code {code})")).unwrap_or_default())]
    Failed { command: String, code: Option<i32> },
    #[error("{0}")]
    Toolchain(String),
    #[error("couldn't watch the app's files: {0}")]
    Watch(String),
    #[error("`{0}` already exists")]
    Exists(PathBuf),
    #[error("{0}")]
    Serve(String),
}
