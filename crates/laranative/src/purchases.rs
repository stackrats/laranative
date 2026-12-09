//! In-app purchases and subscriptions, through the phone's store: Google Play Billing on Android,
//! StoreKit on iOS. The `purchases` plugin.
//!
//! The products are the app's, set up in Google Play Console and App Store Connect, with the same
//! IDs. A purchase comes with its store's `token`, for the app's server to check with the store
//! before it gives what was bought; then the app [`finish`]es it, or the store refunds it (Google
//! Play, after three days).

use serde::Deserialize;
use serde_json::json;

use crate::{Error, call};

/// A product, as the store sells it, in the owner's currency.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Product {
    pub id: String,
    pub title: String,
    pub description: String,
    /// Its price, as the store says it, such as `$4.99`.
    pub price: String,
}

/// A purchase, as the store has it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Purchase {
    /// The product bought.
    pub product: String,
    /// The store's ID for it: Google Play's order ID, or StoreKit's transaction ID.
    pub id: String,
    /// What the app's server checks with the store: Google Play's purchase token, or StoreKit's
    /// signed transaction (a JWS).
    pub token: String,
    /// `purchased`, or `pending`, while the store waits on the owner (a card to approve): it's
    /// bought once [`owned`] says it's purchased.
    pub state: String,
}

impl Purchase {
    /// Whether it's paid for, rather than waiting on the owner.
    pub fn is_purchased(&self) -> bool {
        self.state == "purchased"
    }
}

/// The products with these IDs, as the store sells them: those it doesn't know aren't there.
///
/// # Errors
///
/// Fails outside a native app, without the purchases plugin, or when the store can't be reached.
pub async fn products<T: Into<String>>(ids: impl IntoIterator<Item = T>) -> Result<Vec<Product>, Error> {
    let ids: Vec<String> = ids.into_iter().map(Into::into).collect();
    let answer = call("Purchases.Products", json!({ "ids": ids })).await?;
    Ok(answer.get("products").and_then(|products| serde_json::from_value(products.clone()).ok()).unwrap_or_default())
}

/// Buy the product `id`, with the store's own sheet: the purchase, or `None` when the owner
/// cancels.
///
/// # Errors
///
/// Fails outside a native app, without the purchases plugin, for a product the store doesn't
/// know, or when the store fails.
pub async fn buy(id: &str) -> Result<Option<Purchase>, Error> {
    let answer = call("Purchases.Buy", json!({ "id": id })).await?;
    Ok(answer.get("purchase").and_then(|purchase| serde_json::from_value(purchase.clone()).ok()))
}

/// What the owner has: what they've bought and kept, and the subscriptions running now, as the
/// store has them, for restoring purchases on a new phone.
///
/// # Errors
///
/// Fails outside a native app, without the purchases plugin, or when the store can't be reached.
pub async fn owned() -> Result<Vec<Purchase>, Error> {
    let answer = call("Purchases.Owned", json!({})).await?;
    Ok(answer.get("purchases").and_then(|purchases| serde_json::from_value(purchases.clone()).ok()).unwrap_or_default())
}

/// Tell the store the app has given what was bought, once its server has checked the token:
/// `consumable`, for something bought again and again (coins), which it uses up.
///
/// # Errors
///
/// Fails outside a native app, without the purchases plugin, or when the store fails.
pub async fn finish(purchase: &Purchase, consumable: bool) -> Result<(), Error> {
    call("Purchases.Finish", json!({ "id": purchase.id, "token": purchase.token, "consumable": consumable }))
        .await
        .map(|_| ())
}
