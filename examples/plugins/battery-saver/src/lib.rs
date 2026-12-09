//! The battery saver plugin's Rust API: whether the phone is saving its battery (Battery Saver on
//! Android, Low Power Mode on iOS), and the event when that changes. An example of someone else's
//! LaraNative plugin: its Kotlin is in `android/`, its Swift in `ios/`, and its manifest in
//! `laranative-plugin.toml`.
//!
//! ```ignore
//! if laranative_plugin_battery_saver::is_on().await? {
//!     // ...sync less often
//! }
//!
//! #[listener]
//! pub async fn on_native_event(event: Event<laranative::NativeEvent>) -> laravel::Result<()> {
//!     if let Some(on) = laranative_plugin_battery_saver::changed(&event) { /* ... */ }
//!     Ok(())
//! }
//! ```

use laranative::{Error, NativeEvent, call};
use serde_json::{Value, json};

/// The phone started or stopped saving its battery: `{on}`.
pub const CHANGED: &str = "BatterySaver\\Changed";

/// Whether the phone is saving its battery.
///
/// # Errors
///
/// Fails outside a native app, or in an app without the plugin.
pub async fn is_on() -> Result<bool, Error> {
    let answer = call("BatterySaver.Status", json!({})).await?;
    answer.get("on").and_then(Value::as_bool).ok_or_else(|| Error::UnexpectedResult {
        function: "BatterySaver.Status".to_owned(),
        details: format!("no `on` in {answer}"),
    })
}

/// Whether the phone is saving its battery now, when `event` says it changed.
pub fn changed(event: &NativeEvent) -> Option<bool> {
    if event.is(CHANGED) { event.payload.get("on").and_then(Value::as_bool) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A phone, saving its battery.
    struct Phone;

    impl laranative::Bridge for Phone {
        fn call(&self, function: &str, _parameters: Value) -> laranative::Call {
            let answer = match function {
                "BatterySaver.Status" => Ok(json!({ "on": true })),
                _ => Err(Error::Native {
                    function: function.to_owned(),
                    code: "FUNCTION_NOT_FOUND".to_owned(),
                    message: String::new(),
                }),
            };
            Box::pin(async move { answer })
        }
    }

    #[tokio::test]
    async fn it_says_whether_the_phone_is_saving_its_battery() {
        laranative::install(Phone);
        assert!(is_on().await.unwrap());

        let event = NativeEvent { name: CHANGED.to_owned(), payload: json!({ "on": false }) };
        assert_eq!(changed(&event), Some(false));
        let other = NativeEvent { name: "LaraNative\\Network\\Changed".to_owned(), payload: json!({ "on": true }) };
        assert_eq!(changed(&other), None);
    }
}
