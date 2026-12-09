//! Saving a photo or a video to the phone's library, where the owner's other photos are. The
//! `photos` plugin, which, on iOS, asks the owner first, with what `Info.plist` says it's for.

use serde_json::json;

use crate::{Error, call};

/// Save the photo or video at `path`, a file the app has, such as one the camera took, to the
/// phone's library: in Pictures (or Movies) under the app's name, on Android.
///
/// # Errors
///
/// Fails outside a native app, without the photos plugin, when the owner doesn't allow it
/// (`PERMISSION_DENIED`), on Android before 10, or for a file that isn't a photo or a video.
pub async fn save(path: &str) -> Result<(), Error> {
    call("Photos.Save", json!({ "path": path })).await.map(|_| ())
}
