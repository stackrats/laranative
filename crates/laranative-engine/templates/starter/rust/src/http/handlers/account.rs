//! The Account tab: signing in to the app's server with an email and password
//! (`laranative::account`), for a token the phone keeps in its Keychain or Keystore; then who's
//! signed in, and signing out.

use laranative::account::{self, Account};
use laranative::tables;
use laranative::view::{Screen, screen};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use laravel::view::data;

use crate::config::native::server_url;
use crate::http::handlers::tasks;

pub async fn show() -> laravel::Result<Screen> {
    let account = account::current().await.ok().flatten();
    screen(
        "account",
        data! {
            name => account.as_ref().map(|account| account.name.clone()),
            server => account.map(|account| account.server).or_else(server_url),
        },
    )
}

#[laravel::input]
#[validate(anyone)]
pub struct SignIn {
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, max_length(1024))]
    password: String,
}

pub async fn store(session: Session, Valid(form): Valid<SignIn>) -> laravel::Result<Redirect> {
    let Some(server) = server_url() else {
        invalid!(email => "The app has no server to sign in to: set NATIVE_SERVER_URL in .env.");
    };
    let account = match account::sign_in(&server, form.email.trim(), &form.password).await {
        Ok(account) => account,
        // The server's answer, such as "The email or password is wrong.", under the email...
        Err(error) => invalid!(email => error.to_string()),
    };

    // The tasks keep in step with the server from now on, by themselves, starting now...
    tables::keep("tasks", tasks::SYNC).await?;
    tables::changed("tasks");
    share_push_token(account.clone());

    session.flash("status", format!("Signed in as {}", account.name));
    Ok(Redirect::to("/account"))
}

/// Signing out: the token's forgotten, here and on the server, and so are this phone's tasks, so
/// whoever signs in next sees none of them. Tasks waiting to go have a last try at the server
/// first.
pub async fn destroy(session: Session) -> laravel::Result<Redirect> {
    account::sign_out().await?;
    session.flash("status", "Signed out");
    Ok(Redirect::to("/account"))
}

/// Push notifications: with the push plugin (`laranative plugin add push`, and the app's Firebase
/// project on Android), this phone's push token goes to the server, which sends to it with
/// `laranative::push::server`. Without them, there's nothing to share.
fn share_push_token(account: Account) {
    laravel::task::spawn(async move {
        if laranative::push::is_configured().await.unwrap_or(false)
            && let Err(error) = laranative::push::share_token(&account).await
        {
            tracing::warn!(%error, "the phone's push token didn't reach the server");
        }
    });
}
