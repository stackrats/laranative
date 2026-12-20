//! The server's side, for phones: signing in, each for a token of its own (`laranative::account`),
//! and the tasks they sync (`laranative::tables`), behind it.

use laranative::tables;
use laravel::auth::{Authenticated, RequestGuard};
use laravel::prelude::*;
use serde_json::json;

use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct SignIn {
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, max_length(1024))]
    password: String,
    #[validate(max_length(120))]
    device: Option<String>,
}

/// A phone signing in: a token for it, if the password's right.
pub async fn sign_in(Valid(form): Valid<SignIn>) -> laravel::Result<Response> {
    let user = User::query().filter(User::email.eq(form.email.trim())).first().await?;
    let device = form.device.unwrap_or_default();
    match laranative::account::issue_token(user.as_ref(), &form.password, &device).await? {
        Some(token) => Ok(Json(json!({ "token": token, "name": user.map(|user| user.name) })).into_response()),
        None => Err(laravel::abort_with(401, "The email or password is wrong.")),
    }
}

/// A phone signing out: its token's forgotten, and, on the server's build (the `push-server`
/// feature), the push tokens it shared signed in with it, so it's sent nothing more of its user's
/// (`laranative::push::server::forget_tokens_from`).
pub async fn sign_out(request: Request) -> laravel::Result<Response> {
    laranative::account::revoke_token(&request).await?;
    Ok(Json(json!({})).into_response())
}

/// Who a phone's token is for, on the routes behind it.
#[laravel::container::singleton]
pub struct DeviceTokens;

impl RequestGuard for DeviceTokens {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(id) = laranative::account::token_user(request).await? else {
            return Ok(None);
        };
        match id.parse::<u64>() {
            Ok(id) => User::find(id).await,
            Err(_) => Ok(None),
        }
    }
}

/// A phone's changed tasks, and those changed since it last synced: its user's alone, and only
/// their titles and whether they're done.
pub async fn sync_tasks(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<tables::Exchange>> {
    let tasks = tables::table("tasks")
        .owned_by("user_id", user.id)
        .columns(["title", "done"]);
    Ok(Json(tasks.sync(&request).await?))
}

/// A phone's push token, for the notifications its user gets: `laranative::push::share_token`
/// sends it, and `laranative::push::server::Sender` sends to it.
#[cfg(feature = "server")]
pub async fn push_token(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    laranative::push::server::keep_token_from(&request, user.id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
