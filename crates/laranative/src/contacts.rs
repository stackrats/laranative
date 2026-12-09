//! A contact's phone number or email address, picked with the phone's own contact picker: the
//! app sees only what the owner picks, so it asks for no permission.

use serde::Deserialize;
use serde_json::json;

use crate::{Error, call};

/// What the owner picked: the contact's name, and the phone number or email address.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Picked {
    pub name: String,
    pub value: String,
}

/// Ask for a contact's phone number: `None` when the owner doesn't pick one.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn phone_number() -> Result<Option<Picked>, Error> {
    pick("phone").await
}

/// Ask for a contact's email address: `None` when the owner doesn't pick one.
///
/// # Errors
///
/// Fails outside a native app.
pub async fn email() -> Result<Option<Picked>, Error> {
    pick("email").await
}

async fn pick(detail: &str) -> Result<Option<Picked>, Error> {
    let answer = call("Contacts.Pick", json!({ "detail": detail })).await?;
    Ok(answer.get("contact").and_then(|contact| serde_json::from_value(contact.clone()).ok()))
}
