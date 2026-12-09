//! Adding an event to the phone's calendar, with the calendar's own screen: the owner checks it,
//! picks the calendar, and adds it, so the app asks for no permission. iOS says whether they saved
//! it; Android's calendars don't, so there the app learns only that the screen opened.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;

use crate::{Error, call};

/// An event to add, which [`event`] makes.
#[derive(Debug, Clone)]
#[must_use]
pub struct Event {
    title: String,
    starts: Option<SystemTime>,
    ends: Option<SystemTime>,
    all_day: bool,
    location: Option<String>,
    notes: Option<String>,
}

/// What became of an event [`add`](Event::add) showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The owner saved it to their calendar (iOS).
    Saved,
    /// The owner closed the calendar's screen without saving it (iOS).
    Cancelled,
    /// The calendar's screen opened, filled in: Android's calendars don't say whether the owner
    /// saved it.
    Opened,
}

impl Outcome {
    /// Its name, as the phone and the conformance suite say it: `saved`, `cancelled` or `opened`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::Cancelled => "cancelled",
            Self::Opened => "opened",
        }
    }
}

/// An event titled `title`, to [`add`](Event::add).
///
/// ```no_run
/// # async fn remind(at: std::time::SystemTime) -> Result<(), laranative::Error> {
/// use laranative::calendar::Outcome;
///
/// match laranative::calendar::event("The quest's finale").starts(at).location("The park").add().await? {
///     Outcome::Saved => { /* it's in their calendar */ }
///     Outcome::Cancelled => { /* they changed their mind */ }
///     Outcome::Opened => { /* Android: the calendar's screen is up, and they'll decide */ }
/// }
/// # Ok(())
/// # }
/// ```
pub fn event(title: impl Into<String>) -> Event {
    Event { title: title.into(), starts: None, ends: None, all_day: false, location: None, notes: None }
}

impl Event {
    /// When it starts: a `SystemTime`, or anything that becomes one, such as a `jiff::Timestamp`.
    pub fn starts(mut self, at: impl Into<SystemTime>) -> Self {
        self.starts = Some(at.into());
        self
    }

    /// When it ends: an hour after it starts, unless it says.
    pub fn ends(mut self, at: impl Into<SystemTime>) -> Self {
        self.ends = Some(at.into());
        self
    }

    /// All day, on the day it starts.
    pub const fn all_day(mut self) -> Self {
        self.all_day = true;
        self
    }

    pub fn location(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }

    pub fn notes(mut self, notes: impl Into<String>) -> Self {
        self.notes = Some(notes.into());
        self
    }

    /// Show the calendar's screen for it, filled in, for the owner to add. On iOS, it waits for
    /// them: [`Outcome::Saved`] or [`Outcome::Cancelled`]. Android's calendars don't say, so there
    /// it's [`Outcome::Opened`] once the screen shows.
    ///
    /// # Errors
    ///
    /// Fails outside a native app, with no calendar app, on iOS before 17, or when the phone
    /// answers with no outcome.
    pub async fn add(self) -> Result<Outcome, Error> {
        let millis = |at: SystemTime| at.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_millis() as u64;
        let starts = self.starts.unwrap_or_else(SystemTime::now);
        let ends = self.ends.unwrap_or(starts + Duration::from_secs(3600));
        let answer = call(
            "Calendar.Add",
            json!({
                "title": self.title,
                "starts": millis(starts),
                "ends": millis(ends),
                "all_day": self.all_day,
                "location": self.location,
                "notes": self.notes,
            }),
        )
        .await?;
        match answer.get("outcome").and_then(serde_json::Value::as_str) {
            Some("saved") => Ok(Outcome::Saved),
            Some("cancelled") => Ok(Outcome::Cancelled),
            Some("opened") => Ok(Outcome::Opened),
            _ => Err(Error::UnexpectedResult {
                function: "Calendar.Add".to_owned(),
                details: format!("it has no outcome, `saved`, `cancelled` or `opened`: {answer}"),
            }),
        }
    }
}
