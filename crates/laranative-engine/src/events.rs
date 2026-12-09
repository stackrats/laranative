//! What engine jobs report while they run, for a client to show however it likes.

use std::path::PathBuf;

use serde::Serialize;

/// Something an engine job did or found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// A job started a step, such as "Writing native/".
    Step { title: String },
    /// A file the job created.
    Created { path: PathBuf },
    /// A file the job changed, and how.
    Updated { path: PathBuf, change: String },
    /// Something worth knowing.
    Info { message: String },
    /// Something that may need attention, though the job carried on.
    Warning { message: String },
    /// A line a tool the job runs printed, such as Cargo or Gradle.
    Output { line: String },
    /// The dev server is up: phones connect with `link`, and the dev console is at `console`.
    Serving {
        /// The app's address on this computer's network.
        app: String,
        /// What the QR code holds, for LaraNative Dev to scan.
        link: String,
        /// The dev console, on this computer.
        console: String,
        /// Where phones download LaraNative Dev, when there's an APK to offer.
        dev_app: Option<String>,
    },
}

/// Where a job sends its events. Any `Fn(Event)` is one.
pub trait Reporter: Send + Sync {
    fn report(&self, event: Event);
}

impl<F: Fn(Event) + Send + Sync> Reporter for F {
    fn report(&self, event: Event) {
        self(event);
    }
}

/// A reporter that keeps nothing, for callers that only want the result.
pub fn ignore() -> impl Reporter {
    |_: Event| {}
}
