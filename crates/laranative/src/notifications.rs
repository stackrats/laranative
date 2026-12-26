//! Notifications: reminders the phone shows now or later, even with the app closed. Push, from
//! the app's server, is [`push`](crate::push), a plugin of its own that brings this one.
//!
//! ```no_run
//! # async fn example() -> Result<(), laranative::Error> {
//! use std::time::Duration;
//!
//! laranative::notifications::notification(7, "Revisit the waterfall")
//!     .body("You saved it a week ago.")
//!     .after(Duration::from_secs(7 * 24 * 60 * 60))
//!     .show()
//!     .await?;
//! # Ok(())
//! # }
//! ```
//!
//! One can come round again too, every day or every week, at a time on the phone's own clock:
//!
//! ```no_run
//! # async fn example() -> Result<(), laranative::Error> {
//! use laranative::notifications::{Weekday, notification};
//!
//! notification(8, "Write a few lines").daily(20, 30).show().await?;
//! notification(9, "Put the bins out").weekly(Weekday::Tuesday, 19, 0).show().await?;
//! # Ok(())
//! # }
//! ```
//!
//! Tapping one sends [`TAPPED`] to the app's listeners, with the notification's `extra`: see
//! [`tapped`]. That includes the tap that opened the app.
//!
//! The app needs the `notifications` plugin: `laranative plugin add notifications`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::{Error, NativeEvent, call};

/// A notification was tapped: see [`tapped`]. A push's too.
pub const TAPPED: &str = laranative_catalog::NOTIFICATION_TAPPED;
#[deprecated(note = "push is a plugin of its own: use `laranative::push::TOKEN_GENERATED`")]
pub const TOKEN_GENERATED: &str = crate::push::TOKEN_GENERATED;
#[deprecated(note = "push is a plugin of its own: use `laranative::push::RECEIVED`")]
pub const PUSH_RECEIVED: &str = crate::push::RECEIVED;
#[deprecated(note = "push is a plugin of its own: use `laranative::push::Push`")]
pub type Push = crate::push::Push;

/// A tapped notification: what [`TAPPED`] says.
#[derive(Debug, Clone, PartialEq)]
pub struct Tap {
    /// The id it was shown with; none for a push.
    pub id: Option<i32>,
    /// Its [`extra`](Notification::extra), or a push's data.
    pub data: Value,
}

/// The notification a [`TAPPED`] event is about.
pub fn tapped(event: &NativeEvent) -> Option<Tap> {
    if !event.is(TAPPED) {
        return None;
    }
    let id =
        event.payload.get("id").and_then(Value::as_i64).and_then(|id| i32::try_from(id).ok()).filter(|id| *id >= 0);
    Some(Tap { id, data: event.payload.get("data").cloned().unwrap_or(Value::Null) })
}

/// The push a push's event brings.
#[deprecated(note = "push is a plugin of its own: use `laranative::push::received`")]
pub fn push(event: &NativeEvent) -> Option<crate::push::Push> {
    crate::push::received(event)
}

/// Ask for permission if need be, and return the phone's push token.
///
/// # Errors
///
/// As [`push::register`](crate::push::register).
#[deprecated(note = "push is a plugin of its own: use `laranative::push::register`")]
pub async fn register_for_push() -> Result<String, Error> {
    crate::push::register().await
}

/// Whether the app can get a push token.
///
/// # Errors
///
/// As [`push::is_configured`](crate::push::is_configured).
#[deprecated(note = "push is a plugin of its own: use `laranative::push::is_configured`")]
pub async fn can_push() -> Result<bool, Error> {
    crate::push::is_configured().await
}

/// Stop receiving push notifications.
///
/// # Errors
///
/// As [`push::unregister`](crate::push::unregister).
#[deprecated(note = "push is a plugin of its own: use `laranative::push::unregister`")]
pub async fn unregister_for_push() -> Result<(), Error> {
    crate::push::unregister().await
}

/// A notification with an `id` of the app's choosing, which [`cancel`] takes, and a `title`.
pub fn notification(id: i32, title: impl Into<String>) -> Notification {
    Notification { id, title: title.into(), body: None, when: None, extra: Value::Null }
}

/// A day of the week, for [`Notification::weekly`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weekday {
    Monday = 1,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

/// When a notification is shown, if it isn't now.
#[derive(Debug, Clone, Copy)]
enum When {
    At(SystemTime),
    Every { weekday: Option<Weekday>, hour: u8, minute: u8 },
}

/// A notification to [`show`](Notification::show).
#[derive(Debug, Clone)]
#[must_use]
pub struct Notification {
    id: i32,
    title: String,
    body: Option<String>,
    when: Option<When>,
    extra: Value,
}

impl Notification {
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Show it at `time` rather than now.
    pub const fn at(mut self, time: SystemTime) -> Self {
        self.when = Some(When::At(time));
        self
    }

    /// Show it once `delay` has passed.
    pub fn after(self, delay: Duration) -> Self {
        self.at(SystemTime::now() + delay)
    }

    /// Show it every day at `hour` (0 to 23) and `minute`, by the clock on the phone, until it's
    /// [cancelled](cancel): at half past eight in the evening wherever the phone is, through
    /// daylight saving, and after the phone restarts. Showing another with the same id replaces it.
    pub const fn daily(mut self, hour: u8, minute: u8) -> Self {
        self.when = Some(When::Every { weekday: None, hour, minute });
        self
    }

    /// Show it every week on `weekday`, as [`daily`](Self::daily) does every day.
    pub const fn weekly(mut self, weekday: Weekday, hour: u8, minute: u8) -> Self {
        self.when = Some(When::Every { weekday: Some(weekday), hour, minute });
        self
    }

    /// Data for the app when the notification is tapped.
    pub fn extra(mut self, extra: Value) -> Self {
        self.extra = extra;
        self
    }

    /// Show it, or schedule it, asking for permission first if it hasn't been asked.
    ///
    /// # Errors
    ///
    /// Fails when permission is refused, for a time of day there isn't, outside a native app, or
    /// without the plugin.
    pub async fn show(self) -> Result<(), Error> {
        if !is_permitted().await? && !request_permission().await? {
            return Err(Error::Native {
                function: "Notifications.Show".to_owned(),
                code: "PERMISSION_DENIED".to_owned(),
                message: "the app may not show notifications: allow them in the app's settings".to_owned(),
            });
        }

        let mut notification = json!({ "id": self.id, "title": self.title, "body": self.body });
        if !self.extra.is_null() {
            notification["extra"] = self.extra;
        }
        match self.when {
            Some(When::At(at)) => {
                notification["schedule"] = json!({ "at": { "date": iso8601(at), "allowWhileIdle": true } });
            }
            Some(When::Every { weekday, hour, minute }) => {
                let mut every = json!({ "hour": hour, "minute": minute });
                if let Some(weekday) = weekday {
                    every["weekday"] = json!(weekday as u8);
                }
                notification["schedule"] = json!({ "every": every });
            }
            None => {}
        }
        call("Notifications.Show", notification).await.map(|_| ())
    }
}

/// Cancel scheduled notifications by their ids, those that come round again included.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn cancel(ids: &[i32]) -> Result<(), Error> {
    call("Notifications.Cancel", json!({ "notifications": ids })).await.map(|_| ())
}

/// The notifications scheduled and not shown yet, and those that come round again, as the plugin
/// describes them.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn pending() -> Result<Vec<Value>, Error> {
    let value = call("Notifications.Pending", json!({})).await?;
    Ok(value.as_array().cloned().unwrap_or_default())
}

/// Whether the app may show notifications.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn is_permitted() -> Result<bool, Error> {
    Ok(granted(&call("Notifications.CheckPermissions", json!({})).await?))
}

/// Ask the owner to let the app show notifications.
///
/// # Errors
///
/// Fails outside a native app, or without the plugin.
pub async fn request_permission() -> Result<bool, Error> {
    Ok(granted(&call("Notifications.RequestPermissions", json!({})).await?))
}

fn granted(answer: &Value) -> bool {
    answer.get("permissionState").and_then(Value::as_str) == Some("granted")
}

/// `time` as JavaScript's `toISOString()` writes it, in UTC: what the plugin reads.
fn iso8601(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs();
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil_from_days(i64::try_from(days).unwrap_or_default());
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        since.subsec_millis()
    )
}

/// The calendar date `days` after 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = u32::try_from(day_of_year - (153 * month_index + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if month_index < 10 { month_index + 3 } else { month_index - 9 }).unwrap_or(1);
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// Put `count` on the app's icon, or none for 0: on iOS, where the owner allows notifications'
/// badges. Android shows a dot for the app's notifications by itself, with no count to set, so
/// there it does nothing.
///
/// # Errors
///
/// Fails outside a native app, or without the notifications plugin.
pub async fn set_badge(count: u32) -> Result<(), Error> {
    call("Notifications.SetBadge", json!({ "count": count })).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_and_pushes_are_read_from_their_events() {
        let event = NativeEvent { name: TAPPED.to_owned(), payload: json!({ "id": 7, "data": { "waypoint": 3 } }) };
        assert_eq!(tapped(&event), Some(Tap { id: Some(7), data: json!({ "waypoint": 3 }) }));
        // A push has no id of the app's...
        let event = NativeEvent { name: TAPPED.to_owned(), payload: json!({ "id": -1, "data": { "chat": "42" } }) };
        assert_eq!(tapped(&event).and_then(|tap| tap.id), None);
        assert_eq!(crate::push::received(&event), None);

        let event = NativeEvent {
            name: crate::push::RECEIVED.to_owned(),
            payload: json!({ "title": "New message", "data": { "chat": "42" } }),
        };
        let received = crate::push::received(&event).unwrap();
        assert_eq!(
            (received.title.as_deref(), received.body, received.data),
            (Some("New message"), None, json!({ "chat": "42" }))
        );
    }

    #[test]
    fn times_are_written_as_javascript_writes_them() {
        assert_eq!(iso8601(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        // 2026-12-04T09:30:15.250Z...
        let time = UNIX_EPOCH + Duration::from_millis(1_796_376_615_250);
        assert_eq!(iso8601(time), "2026-12-04T09:30:15.250Z");
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }
}
