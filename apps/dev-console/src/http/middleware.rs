use std::path::PathBuf;

use laravel::inertia;

/// Inertia, with the console's build as its asset version: a page open across an upgrade of
/// `laranative` loads afresh.
pub(crate) struct HandleInertiaRequests {
    public: PathBuf,
}

impl HandleInertiaRequests {
    pub(crate) const fn new(public: PathBuf) -> Self {
        Self { public }
    }
}

impl inertia::Middleware for HandleInertiaRequests {
    fn version(&self) -> Option<String> {
        crate::assets::vite(&self.public, false).manifest_hash()
    }
}
