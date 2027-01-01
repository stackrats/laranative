//! The connection to `laranative dev` on a laptop, which the phone shell makes and keeps: these
//! screens ask it to connect, and show how it's going. The shell, in `native/`, installs itself
//! with [`install`] as it starts; tests install a stand-in.
//!
//! Once an app is open, its screens and pages are the laptop's, and taps go there; these screens
//! come back when the connection ends.

use std::sync::{Arc, OnceLock};

use serde::Serialize;

/// The native event the shell sends each time the connection moves on: the home screen loads
/// again on it.
pub const CHANGED: &str = "LaraNative\\Dev\\ConnectionChanged";

/// The native event the shell sends once an app from a laptop is open: the dev server's `url`, and
/// the `link` that opened it. The phone keeps it, to open again.
pub const OPENED: &str = "LaraNative\\Dev\\AppOpened";

/// What the phone shell does for these screens.
pub trait Shell: Send + Sync {
    /// Connect to the dev server `link` points to: a QR code's, a pasted one, or one that opened
    /// the app. Returns at once; [`status`](Self::status) says how it goes. A dev server the owner
    /// hasn't said yes to before is asked about first ([`Stage::Asking`]): connecting gives it the
    /// phone's camera, location, files and the rest.
    fn connect(&self, link: String);

    /// Connect to the dev server being asked about, and remember the owner said yes.
    fn approve(&self);

    /// Don't connect to the dev server being asked about.
    fn decline(&self);

    /// Open LaraNative's demo ([`crate::demo`]), in a copy of its own. Asking for it is saying yes.
    fn demo(&self);

    /// Connect again with the last link, after it failed.
    fn retry(&self);

    /// How the connection is going.
    fn status(&self) -> Status;

    /// LaraNative Dev's version, as the stores show it.
    fn version(&self) -> String;
}

/// How the connection is going.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Status {
    pub stage: Stage,
    /// What's happening, or why it didn't work.
    pub message: String,
    /// Whether the phone's settings can put it right: the camera, or local network access, refused.
    pub settings: bool,
    /// Whether there's a last link to try again.
    pub retry: bool,
    /// While asking: the dev server's address, as `192.168.1.20:8000`.
    pub server: String,
    /// While asking: whether the dev server is somewhere other than the local network, which a
    /// laptop on the same Wi-Fi never is.
    pub elsewhere: bool,
    /// Whether it's LaraNative's demo ([`crate::demo`]), rather than someone's laptop.
    pub demo: bool,
}

impl Status {
    /// What the home screen calls it.
    pub const fn title(&self) -> &'static str {
        match self.stage {
            Stage::Failed if self.demo => "The demo isn't open",
            stage if self.demo && stage.is_under_way() => "Opening the demo",
            stage => stage.title(),
        }
    }
}

/// Where a connection has got to, in order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Nothing under way.
    #[default]
    Idle,
    /// Asking the owner whether to connect to a dev server they haven't connected to before.
    Asking,
    /// Checking the phone may use the local network.
    Network,
    /// Reaching the laptop, over the Wi-Fi or USB.
    Laptop,
    /// Waiting for the app to build on the laptop.
    Building,
    /// Connected: the app is opening.
    Opening,
    /// It didn't connect: [`Status::message`] says why.
    Failed,
}

impl Stage {
    const fn title(self) -> &'static str {
        match self {
            Self::Idle | Self::Asking => "",
            Self::Network => "Checking network access",
            Self::Laptop => "Reaching your laptop",
            Self::Building => "Waiting for your app to build",
            Self::Opening => "Connected",
            Self::Failed => "Couldn't connect",
        }
    }

    /// How far along it is, from 0 to 1, for the home screen's bar.
    pub const fn progress(self) -> f64 {
        match self {
            Self::Idle | Self::Asking | Self::Failed => 0.0,
            Self::Network => 0.25,
            Self::Laptop => 0.5,
            Self::Building => 0.75,
            Self::Opening => 1.0,
        }
    }

    pub const fn is_under_way(self) -> bool {
        matches!(self, Self::Network | Self::Laptop | Self::Building | Self::Opening)
    }
}

static SHELL: OnceLock<Arc<dyn Shell>> = OnceLock::new();

/// Make `shell` the one these screens use. Only the first install counts: there's one shell.
pub fn install(shell: Arc<dyn Shell>) {
    if SHELL.set(shell).is_err() {
        tracing::warn!("a shell was installed already: keeping the first");
    }
}

/// The shell, unless there's none, as on a computer, where these screens show in a browser.
pub fn shell() -> Option<Arc<dyn Shell>> {
    SHELL.get().cloned()
}
