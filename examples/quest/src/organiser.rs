//! Organiser mode: making quests, their answer keys, the codes to print, and resetting a quest's
//! progress. It stays open for a few minutes.
//!
//! In the app, it opens with the phone owner's face or fingerprint (or the phone's PIN). On the
//! website, there's no one's face to ask for: it opens with the organiser key in the server's
//! `.env` (`QUEST_ORGANISER_KEY`), or, without one, only while developing.

use std::time::{SystemTime, UNIX_EPOCH};

use laravel::session::Session;
use subtle::ConstantTimeEq;

use crate::config::services::Website;

const UNLOCKED_UNTIL: &str = "organiser.unlocked_until";
const OPEN_FOR_SECONDS: u64 = 10 * 60;

/// How asking to open organiser mode went.
#[derive(Debug, PartialEq, Eq)]
pub enum Unlock {
    Opened,
    /// The wrong face, finger or key, or the owner said no.
    Refused,
    /// The website has no organiser key, and isn't open without one.
    NoKey,
}

/// Open organiser mode for a few minutes: in the app, if the phone's owner proves it's them; on
/// the website, if `key` is the organiser key.
pub async fn unlock(session: &Session, key: Option<&str>) -> laravel::Result<Unlock> {
    let unlock = if laranative::is_available() {
        if confirm("Open organiser mode", "Quest organiser").await? {
            Unlock::Opened
        } else {
            Unlock::Refused
        }
    } else {
        check(key)
    };
    if unlock == Unlock::Opened {
        session.regenerate()?;
        session.put(UNLOCKED_UNTIL, now() + OPEN_FOR_SECONDS);
    }
    Ok(unlock)
}

fn check(key: Option<&str>) -> Unlock {
    let config = laravel::config();
    let website = config.section::<Website>();
    match website.organiser_key.as_deref().filter(|key| !key.is_empty()) {
        Some(expected) => {
            let given = key.unwrap_or_default();
            if bool::from(expected.as_bytes().ct_eq(given.as_bytes())) {
                Unlock::Opened
            } else {
                Unlock::Refused
            }
        }
        None if website.is_open() => Unlock::Opened,
        None => Unlock::NoKey,
    }
}

/// Whether the website asks for a key to open organiser mode, rather than the phone a face.
pub fn needs_key() -> bool {
    !laranative::is_available()
        && laravel::config()
            .section::<Website>()
            .organiser_key
            .as_deref()
            .is_some_and(|key| !key.is_empty())
}

pub fn lock(session: &Session) {
    session.forget(UNLOCKED_UNTIL);
}

pub fn is_unlocked(session: &Session) -> bool {
    session.get::<u64>(UNLOCKED_UNTIL).is_some_and(|until| until > now())
}

/// Ask whoever holds the phone to prove it's them: their face, fingerprint or PIN. Outside the
/// app there's no one to ask, so it's yes.
pub async fn confirm(reason: &str, title: &str) -> laravel::Result<bool> {
    if !laranative::is_available() {
        return Ok(true);
    }
    match laranative::biometrics::prompt(reason).title(title).authenticate().await {
        Ok(confirmed) => Ok(confirmed),
        Err(laranative::Error::Native { message, .. }) => {
            // A phone with no face, fingerprint or PIN set up has nothing to check: it's open to
            // whoever holds it, and so is this...
            let nothing_set_up = laranative::biometrics::status()
                .await
                .is_ok_and(|status| !status.is_available);
            if nothing_set_up {
                return Ok(true);
            }
            // ...otherwise, the phone's own words for what went wrong, rather than the bridge's.
            Err(laravel::Error::msg(format!(
                "The phone couldn't check it's you: {message}"
            )))
        }
        Err(error) => Err(error.into()),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
