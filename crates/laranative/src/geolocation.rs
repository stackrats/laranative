//! Where the phone is.
//!
//! ```no_run
//! # async fn example() -> Result<(), laranative::Error> {
//! let position = laranative::geolocation::current_position().await?;
//! println!("{}, {} (±{} m)", position.latitude, position.longitude, position.accuracy);
//! # Ok(())
//! # }
//! ```
//!
//! The app needs the `geolocation` plugin: `laranative plugin add geolocation`.

use serde::Deserialize;
use serde_json::json;

use crate::{Error, call};

/// A position, from the phone's location services.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub latitude: f64,
    pub longitude: f64,
    /// How far off it may be, in metres.
    pub accuracy: f64,
    pub altitude: Option<f64>,
    /// Metres per second, when moving.
    pub speed: Option<f64>,
    /// Degrees from north, when moving.
    pub heading: Option<f64>,
    /// When it was measured, in milliseconds since the Unix epoch.
    pub timestamp: u64,
}

/// Whether the app may use the phone's location: `granted`, `denied`, or `prompt` (not asked yet).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub location: String,
    #[serde(default)]
    pub coarse_location: Option<String>,
}

impl Permissions {
    pub fn is_granted(&self) -> bool {
        self.location == "granted" || self.coarse_location.as_deref() == Some("granted")
    }
}

/// The phone's position now, accurately, asking for permission first if it hasn't been asked.
///
/// # Errors
///
/// Fails when permission is refused, location services are off, outside a native app, or
/// without the plugin.
pub async fn current_position() -> Result<Position, Error> {
    if !permissions().await?.is_granted() && !request_permissions().await?.is_granted() {
        return Err(Error::Native {
            function: "Geolocation.GetCurrentPosition".to_owned(),
            code: "PERMISSION_DENIED".to_owned(),
            message: "the app may not use the phone's location: allow it in the app's settings".to_owned(),
        });
    }
    position(true).await
}

/// The phone's position now, without asking for permission. `high_accuracy` uses GPS, which is
/// slower and uses more battery than the network's estimate.
///
/// # Errors
///
/// Fails without permission, when location services are off, outside a native app, or without
/// the plugin.
pub async fn position(high_accuracy: bool) -> Result<Position, Error> {
    locate(high_accuracy, 20_000, 0).await
}

/// A position no older than `max_age`, quickly: one the phone already has comes back at once, and
/// a new one is given five seconds. For pages that show where the phone is without waiting on it.
///
/// # Errors
///
/// As [`position`], and when no position comes in time.
pub async fn recent_position(max_age: std::time::Duration) -> Result<Position, Error> {
    locate(true, 5_000, u64::try_from(max_age.as_millis()).unwrap_or(u64::MAX)).await
}

async fn locate(high_accuracy: bool, timeout: u64, maximum_age: u64) -> Result<Position, Error> {
    #[derive(Deserialize)]
    struct Answer {
        timestamp: u64,
        coords: Coordinates,
    }
    #[derive(Deserialize)]
    struct Coordinates {
        latitude: f64,
        longitude: f64,
        accuracy: f64,
        altitude: Option<f64>,
        speed: Option<f64>,
        heading: Option<f64>,
    }

    let function = "Geolocation.GetCurrentPosition";
    let value =
        call(function, json!({ "enableHighAccuracy": high_accuracy, "timeout": timeout, "maximumAge": maximum_age }))
            .await?;
    let answer: Answer = serde_json::from_value(value)
        .map_err(|error| Error::UnexpectedResult { function: function.to_owned(), details: error.to_string() })?;
    let coords = answer.coords;
    Ok(Position {
        latitude: coords.latitude,
        longitude: coords.longitude,
        accuracy: coords.accuracy,
        altitude: coords.altitude,
        speed: coords.speed,
        heading: coords.heading,
        timestamp: answer.timestamp,
    })
}

/// Whether the app may use the phone's location.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn permissions() -> Result<Permissions, Error> {
    let value = call("Geolocation.CheckPermissions", json!({})).await?;
    serde_json::from_value(value).map_err(|error| Error::UnexpectedResult {
        function: "Geolocation.CheckPermissions".to_owned(),
        details: error.to_string(),
    })
}

/// Ask the owner to let the app use the phone's location.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn request_permissions() -> Result<Permissions, Error> {
    let value =
        call("Geolocation.RequestPermissions", json!({ "permissions": ["location", "coarseLocation"] })).await?;
    serde_json::from_value(value).map_err(|error| Error::UnexpectedResult {
        function: "Geolocation.RequestPermissions".to_owned(),
        details: error.to_string(),
    })
}

/// The distance between two positions in metres, along the Earth's surface.
pub fn distance(from: (f64, f64), to: (f64, f64)) -> f64 {
    const EARTH_RADIUS: f64 = 6_371_000.0;
    let (latitude_a, latitude_b) = (from.0.to_radians(), to.0.to_radians());
    let half_latitude = (to.0 - from.0).to_radians() / 2.0;
    let half_longitude = (to.1 - from.1).to_radians() / 2.0;
    let a = half_latitude.sin().powi(2) + latitude_a.cos() * latitude_b.cos() * half_longitude.sin().powi(2);
    2.0 * EARTH_RADIUS * a.sqrt().atan2((1.0 - a).sqrt())
}

/// The compass bearing from one position to another, in degrees from north.
pub fn bearing(from: (f64, f64), to: (f64, f64)) -> f64 {
    let (latitude_a, latitude_b) = (from.0.to_radians(), to.0.to_radians());
    let longitude = (to.1 - from.1).to_radians();
    let y = longitude.sin() * latitude_b.cos();
    let x = latitude_a.cos() * latitude_b.sin() - latitude_a.sin() * latitude_b.cos() * longitude.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_and_bearings_are_along_the_earth() {
        // Wellington to Auckland: about 494 km, a little west of north...
        let (wellington, auckland) = ((-41.2866, 174.7756), (-36.8485, 174.7633));
        assert!((distance(wellington, auckland) - 493_500.0).abs() < 2_000.0, "{}", distance(wellington, auckland));
        let bearing = bearing(wellington, auckland);
        assert!((358.0..360.0).contains(&bearing), "{bearing}");
        assert!(distance(wellington, wellington) < 0.001);
    }
}
