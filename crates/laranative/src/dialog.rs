//! Native alerts and toasts: the `Dialog.*` bridge functions.

use serde_json::json;

use crate::Error;

/// The event an alert dispatches when one of its buttons is tapped. Its payload has the button's
/// `index` and `label`, and the alert's `id`.
pub const BUTTON_PRESSED: &str = "LaraNative\\Dialog\\ButtonPressed";

/// Show a short message at the bottom of the screen.
///
/// # Errors
///
/// Returns an error outside a native app, or when the device can't show it.
pub async fn toast(message: impl Into<String>) -> Result<(), Error> {
    crate::call("Dialog.Toast", json!({ "message": message.into(), "duration": "short" })).await?;
    Ok(())
}

/// A native alert with buttons. Tapping one dispatches a [`BUTTON_PRESSED`]
/// [`NativeEvent`](crate::NativeEvent) carrying this alert's id.
#[must_use = "an alert does nothing until `show` is awaited"]
pub struct Alert {
    title: String,
    message: String,
    buttons: Vec<String>,
    id: Option<String>,
}

/// Start building an alert.
pub fn alert(title: impl Into<String>, message: impl Into<String>) -> Alert {
    Alert { title: title.into(), message: message.into(), buttons: Vec::new(), id: None }
}

impl Alert {
    /// Add a button. With none, the alert has a single "OK", in the phone's language.
    pub fn button(mut self, label: impl Into<String>) -> Self {
        self.buttons.push(label.into());
        self
    }

    /// Name this alert, so a listener can tell its button presses apart from other alerts'.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Show the alert. It returns once the alert is on screen; the answer arrives as an event.
    ///
    /// # Errors
    ///
    /// Returns an error outside a native app, or when the device can't show it.
    pub async fn show(self) -> Result<(), Error> {
        crate::call(
            "Dialog.Alert",
            json!({
                "title": self.title,
                "message": self.message,
                "buttons": self.buttons,
                "id": self.id,
            }),
        )
        .await?;
        Ok(())
    }
}
