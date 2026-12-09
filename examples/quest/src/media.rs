//! The photos and voice answers teams give, in the app's storage.
//!
//! The camera and microphone leave their files where the phone's native code keeps them (or, while
//! developing, where the dev server put the phone's upload); a run keeps its own copy, under
//! `storage/app/runs/<id>/`.

use std::path::{Path, PathBuf};

/// Copy the file at `from` into the run's storage as `name`, and return its path from the app's
/// base, as `laravel::http::File` serves it.
pub async fn keep(run: i64, from: &str, name: &str) -> laravel::Result<String> {
    let relative = format!("storage/app/runs/{run}/{name}");
    let to = absolute(&relative);
    if let Some(parent) = to.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::copy(from, &to).await?;
    // The original was a temporary file: native code's cache, or the dev server's upload...
    let _ = tokio::fs::remove_file(from).await;
    Ok(relative)
}

/// The run's files, gone with it.
pub async fn forget(run: i64) {
    let _ = tokio::fs::remove_dir_all(absolute(&format!("storage/app/runs/{run}"))).await;
}

/// A path from the app's base, as an absolute one.
pub fn absolute(relative: &str) -> PathBuf {
    laravel::config().app.base_path.join(relative)
}

/// A file's extension, from its path, for the copy's name.
pub fn extension(path: &str, fallback: &str) -> String {
    Path::new(path).extension().map_or_else(
        || fallback.to_owned(),
        |extension| extension.to_string_lossy().to_lowercase(),
    )
}
