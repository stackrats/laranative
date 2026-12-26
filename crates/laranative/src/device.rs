//! The device itself: the `Device.*` bridge functions.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Error;

/// What the device says about itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub name: Option<String>,
    pub model: Option<String>,
    pub platform: Option<String>,
    pub operating_system: Option<String>,
    pub os_version: Option<String>,
    pub manufacturer: Option<String>,
    pub is_virtual: Option<bool>,
    pub web_view_version: Option<String>,
}

/// The battery's charge, from `0.0` to `1.0`, and whether it's charging.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    pub battery_level: Option<f64>,
    pub is_charging: Option<bool>,
}

/// What the device says about itself. It doesn't change while the app runs, so it's asked once
/// and remembered: a page that shows it costs no round trip after the first.
///
/// # Errors
///
/// Returns an error outside a native app, or when the device doesn't answer.
pub async fn info() -> Result<DeviceInfo, Error> {
    if let Some(info) = KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
        return Ok(info);
    }
    let info: DeviceInfo = decode("Device.GetInfo", crate::call("Device.GetInfo", json!({})).await?)?;
    *KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(info.clone());
    Ok(info)
}

/// The device's own description, once asked.
static KNOWN: std::sync::Mutex<Option<DeviceInfo>> = std::sync::Mutex::new(None);

pub(crate) fn forget() {
    *KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// # Errors
///
/// Returns an error outside a native app, or when the device doesn't answer.
pub async fn battery() -> Result<Battery, Error> {
    let battery: Battery = decode("Device.GetBatteryInfo", crate::call("Device.GetBatteryInfo", json!({})).await?)?;
    Ok(battery.known())
}

impl Battery {
    /// What's known: iOS says -1 for a level it can't tell, as on the simulator.
    fn known(mut self) -> Self {
        self.battery_level = self.battery_level.filter(|level| (0.0..=1.0).contains(level));
        self
    }
}

/// Vibrate briefly.
///
/// # Errors
///
/// Returns an error outside a native app.
pub async fn vibrate() -> Result<(), Error> {
    crate::call("Device.Vibrate", json!({})).await?;
    Ok(())
}

/// Turn the phone's torch on, or (`false`) off. It goes off by itself when the app closes, and the
/// camera may turn it off, as for a photo or a scan.
///
/// # Errors
///
/// Returns an error outside a native app, and on a device with no flash, such as most tablets.
pub async fn flashlight(on: bool) -> Result<(), Error> {
    crate::call("Device.Flashlight", json!({ "on": on })).await?;
    Ok(())
}

/// The device's answers: what it says, in `info`, as an object or as JSON text...
fn decode<T: for<'de> Deserialize<'de>>(function: &str, result: Value) -> Result<T, Error> {
    let unexpected = |details: String| Error::UnexpectedResult { function: function.to_owned(), details };

    let info = match result.get("info") {
        Some(Value::String(json)) => serde_json::from_str(json).map_err(|error| unexpected(error.to_string()))?,
        Some(info) => info.clone(),
        None => result,
    };
    if let Some(error) = info.get("error").and_then(Value::as_str) {
        return Err(unexpected(error.to_owned()));
    }

    serde_json::from_value(info).map_err(|error| unexpected(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_is_remembered_until_the_phone_changes() {
        let info: DeviceInfo = serde_json::from_value(json!({ "model": "Pixel 8" })).unwrap();
        *KNOWN.lock().unwrap() = Some(info);
        let remembered = KNOWN.lock().unwrap().clone().and_then(|info| info.model);
        assert_eq!(remembered.as_deref(), Some("Pixel 8"));
        crate::phone_changed();
        assert!(KNOWN.lock().unwrap().is_none());
    }

    #[test]
    fn an_unknown_battery_level_is_none() {
        let battery = |level| Battery { battery_level: Some(level), is_charging: None }.known().battery_level;
        assert_eq!(battery(-1.0), None);
        assert_eq!(battery(0.42), Some(0.42));
    }
}
