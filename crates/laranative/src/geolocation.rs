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
//! To follow it as it moves, [`watch`] it: the app's listeners hear [`MOVED`], which [`moved`]
//! reads.
//!
//! The app needs the `geolocation` plugin: `laranative plugin add geolocation`.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Error, NativeEvent, call};

/// The phone moved, while the app [watches](watch): [`moved`] says where to.
pub const MOVED: &str = laranative_catalog::GEOLOCATION_MOVED;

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
    allowed("Geolocation.GetCurrentPosition").await?;
    position(true).await
}

/// The phone's permission, asked for if it hasn't been, for `function`.
async fn allowed(function: &str) -> Result<(), Error> {
    if !permissions().await?.is_granted() && !request_permissions().await?.is_granted() {
        return Err(Error::Native {
            function: function.to_owned(),
            code: "PERMISSION_DENIED".to_owned(),
            message: "the app may not use the phone's location: allow it in the app's settings".to_owned(),
        });
    }
    Ok(())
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
pub async fn recent_position(max_age: Duration) -> Result<Position, Error> {
    locate(true, 5_000, u64::try_from(max_age.as_millis()).unwrap_or(u64::MAX)).await
}

async fn locate(high_accuracy: bool, timeout: u64, maximum_age: u64) -> Result<Position, Error> {
    let function = "Geolocation.GetCurrentPosition";
    let value =
        call(function, json!({ "enableHighAccuracy": high_accuracy, "timeout": timeout, "maximumAge": maximum_age }))
            .await?;
    let fix: Fix = serde_json::from_value(value)
        .map_err(|error| Error::UnexpectedResult { function: function.to_owned(), details: error.to_string() })?;
    Ok(fix.into())
}

/// A position as the phone says it, in an answer or an event.
#[derive(Deserialize)]
struct Fix {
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

impl From<Fix> for Position {
    fn from(Fix { timestamp, coords }: Fix) -> Self {
        Self {
            latitude: coords.latitude,
            longitude: coords.longitude,
            accuracy: coords.accuracy,
            altitude: coords.altitude,
            speed: coords.speed,
            heading: coords.heading,
            timestamp,
        }
    }
}

/// Following the phone as it moves, to [`start`](Watch::start): by default to within metres, and
/// each time it's gone 10 metres.
///
/// ```no_run
/// # async fn track() -> Result<(), laranative::Error> {
/// laranative::geolocation::watch().distance(25.0).start().await?;
/// # Ok(())
/// # }
/// ```
///
/// Each move sends the app's listeners [`MOVED`]:
///
/// ```ignore
/// #[listener]
/// pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
///     if let Some(position) = laranative::geolocation::moved(&event) {
///         track::add(position).await?;
///     }
///     Ok(())
/// }
/// ```
///
/// It's followed while the app's open, not in the background: leaving the app rests it, and coming
/// back goes on. It stops with [`stop_watching`], or when the app closes. One watch runs at a
/// time: starting another takes its place.
pub const fn watch() -> Watch {
    Watch { high_accuracy: true, distance: 10.0, interval: Duration::from_secs(1) }
}

/// How to follow the phone: see [`watch`].
#[derive(Debug, Clone, Copy)]
#[must_use]
pub struct Watch {
    high_accuracy: bool,
    distance: f64,
    interval: Duration,
}

impl Watch {
    /// Say so each time it's gone this many metres; 0 for every position the phone has.
    pub const fn distance(mut self, metres: f64) -> Self {
        self.distance = metres;
        self
    }

    /// Say so no more often than this: every second, unless this says.
    pub const fn interval(mut self, interval: Duration) -> Self {
        self.interval = interval;
        self
    }

    /// Whether to use GPS, as it does by itself; `false` for the network's estimate, to within a
    /// street or so, which uses less battery.
    pub const fn high_accuracy(mut self, high_accuracy: bool) -> Self {
        self.high_accuracy = high_accuracy;
        self
    }

    /// Start following the phone, asking for permission first if it hasn't been asked.
    ///
    /// # Errors
    ///
    /// Fails when permission is refused, location services are off, outside a native app, or
    /// without the plugin.
    pub async fn start(self) -> Result<(), Error> {
        let function = "Geolocation.Watch";
        allowed(function).await?;
        let interval = u64::try_from(self.interval.as_millis()).unwrap_or(u64::MAX);
        call(
            function,
            json!({ "enableHighAccuracy": self.high_accuracy, "distance": self.distance, "interval": interval }),
        )
        .await
        .map(|_| ())
    }
}

/// Stop following the phone. When it isn't followed, that's no failure.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn stop_watching() -> Result<(), Error> {
    call("Geolocation.StopWatching", json!({})).await.map(|_| ())
}

/// Where the phone is now, when `event` says it moved ([`MOVED`]).
pub fn moved(event: &NativeEvent) -> Option<Position> {
    if !event.is(MOVED) {
        return None;
    }
    serde_json::from_value::<Fix>(Value::clone(&event.payload)).ok().map(Position::from)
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

    #[test]
    fn a_move_is_read_from_its_event() {
        let fix = json!({ "timestamp": 1_767_225_600_000_u64, "coords": {
            "latitude": -36.875, "longitude": 174.75, "accuracy": 5.0, "speed": 1.5
        } });
        let position = moved(&NativeEvent { name: MOVED.to_owned(), payload: fix.clone() }).unwrap();
        assert_eq!((position.latitude, position.speed, position.heading), (-36.875, Some(1.5), None));
        assert_eq!(moved(&NativeEvent { name: "LaraNative\\Camera\\PhotoTaken".to_owned(), payload: fix }), None);
        assert_eq!(moved(&NativeEvent { name: MOVED.to_owned(), payload: json!({}) }), None);
    }
}
