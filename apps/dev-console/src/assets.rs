//! The console's scripts and styles, built into `public/_laranative/build`: under the console's
//! own path, as everything else on the dev server's port that isn't the console's is the app's,
//! its `/build` included.

use std::path::Path;

use laravel::view::minijinja::value::Rest;
use laravel::view::minijinja::{Environment, Value};

/// The build directory, under `public`.
pub(crate) const BUILD_DIR: &str = "_laranative/build";

/// Vite's build, or its dev server while `npm run dev` runs here.
pub(crate) fn vite(public: &Path, debug: bool) -> vite::Vite {
    vite::Vite::with_public_dir(public).build_dir(BUILD_DIR).watch(debug)
}

/// `console_vite(entries…)`, for the root view: the asset tags Laravel's `vite()` writes, for the
/// console's build directory.
pub(crate) fn register(environment: &mut Environment<'static>, public: &Path, debug: bool) {
    let public = public.to_owned();
    environment.add_function("console_vite", move |entries: Rest<String>| {
        Value::from_safe_string(vite(&public, debug).tags(entries.iter()))
    });
}
