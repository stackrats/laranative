//! Photos and videos from the camera, and from the phone's library.
//!
//! The camera opens over the app, and the result comes later, as a [`NativeEvent`]: listen for
//! [`PHOTO_TAKEN`] and read it with [`media`]. The `id` you give comes back with it, to tell which
//! of the app's things the photo is for.
//!
//! ```no_run
//! # async fn example() -> Result<(), laranative::Error> {
//! laranative::camera::take_photo("find-12-3").await?;
//! # Ok(())
//! # }
//! ```
//!
//! The app needs the `camera` plugin, for its permissions: `laranative plugin add camera`.

use serde_json::json;

use crate::{Error, NativeEvent, call};

pub use laranative_catalog::media_event::{MEDIA_SELECTED, PHOTO_TAKEN, VIDEO_RECORDED};
pub const PHOTO_CANCELLED: &str = "LaraNative\\Camera\\PhotoCancelled";
pub const VIDEO_CANCELLED: &str = "LaraNative\\Camera\\VideoCancelled";
pub const PERMISSION_DENIED: &str = "LaraNative\\Camera\\PermissionDenied";

/// A photo or video, from an event.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    /// Where it is: on the phone in the app, or on the laptop while developing.
    pub path: String,
    pub mime_type: Option<String>,
    /// The `id` the call was given.
    pub id: Option<String>,
    /// When it was taken, as ISO 8601, when the phone knows.
    pub taken_at: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

impl Media {
    fn from(value: &serde_json::Value, id: Option<String>) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(serde_json::Value::as_str).map(str::to_owned);
        let number = |key: &str| value.get(key).and_then(serde_json::Value::as_f64);
        Some(Self {
            path: text("path").filter(|path| !path.is_empty())?,
            mime_type: text("mimeType"),
            id: text("id").or(id),
            taken_at: text("takenAt"),
            latitude: number("latitude"),
            longitude: number("longitude"),
        })
    }
}

/// The photos and videos an event brings: one for [`PHOTO_TAKEN`] and [`VIDEO_RECORDED`], any
/// number for [`MEDIA_SELECTED`].
pub fn media(event: &NativeEvent) -> Vec<Media> {
    let id = event.string("id").map(str::to_owned);
    match event.payload.get("files").and_then(serde_json::Value::as_array) {
        Some(files) => files.iter().filter_map(|file| Media::from(file, id.clone())).collect(),
        None => Media::from(&event.payload, id).into_iter().collect(),
    }
}

/// Open the camera to take a photo; [`PHOTO_TAKEN`] follows, or [`PHOTO_CANCELLED`].
///
/// # Errors
///
/// Fails outside a native app.
pub async fn take_photo(id: impl Into<String>) -> Result<(), Error> {
    call("Camera.GetPhoto", json!({ "id": id.into(), "event": PHOTO_TAKEN })).await.map(|_| ())
}

/// Open the camera to record a video, of up to `max_seconds`; [`VIDEO_RECORDED`] follows, or
/// [`VIDEO_CANCELLED`].
///
/// # Errors
///
/// Fails outside a native app.
pub async fn record_video(id: impl Into<String>, max_seconds: Option<u32>) -> Result<(), Error> {
    call("Camera.RecordVideo", json!({ "id": id.into(), "event": VIDEO_RECORDED, "maxDuration": max_seconds }))
        .await
        .map(|_| ())
}

/// What to pick from the phone's library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Images,
    Videos,
    All,
}

/// Open the phone's library to pick photos or videos, up to `max`; [`MEDIA_SELECTED`] follows.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn pick(id: impl Into<String>, kind: Kind, max: u32) -> Result<(), Error> {
    let media_type = match kind {
        Kind::Images => "image",
        Kind::Videos => "video",
        Kind::All => "all",
    };
    let parameters = json!({ "id": id.into(), "event": MEDIA_SELECTED, "mediaType": media_type, "multiple": max > 1, "maxItems": max });
    call("Camera.PickMedia", parameters).await.map(|_| ())
}
