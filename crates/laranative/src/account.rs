//! Signing in to the app's server from the phone: a token for this device, which the phone keeps
//! in its Keychain or Keystore, and the server's API routes check. The phone's own data stays in
//! its SQLite; the server, with its MySQL or Postgres, is where it's shared, through routes of the
//! app's own ([`crate::tables`] keeps tables in step with it).
//!
//! On the phone:
//!
//! ```ignore
//! let account = laranative::account::sign_in("https://example.com", &email, &password).await?;
//! laranative::tables::sync("notes", &account.remote("/api/sync/notes")).await?;
//! ```
//!
//! On the server, a route for signing in, which issues a token when the password's right, and a
//! [`RequestGuard`](laravel::auth::RequestGuard) for the API routes, which finds who a token is
//! for. Throttle the route, against guessing:
//! `route.post("/laranative/tokens", sign_in).middleware(Throttle::per_minute(10))`.
//!
//! ```ignore
//! // POST /api/laranative/tokens: `email`, `password`, and `device`, the phone's name
//! pub async fn sign_in(Valid(form): Valid<SignIn>) -> laravel::Result<Response> {
//!     let user = User::query().filter(User::email.eq(&form.email)).first().await?;
//!     match laranative::account::issue_token(user.as_ref(), &form.password, &form.device).await? {
//!         Some(token) => Ok(Json(json!({ "token": token })).into_response()),
//!         None => Ok(laravel::abort(401).into_response()),
//!     }
//! }
//!
//! impl RequestGuard for DeviceTokens {
//!     type User = User;
//!
//!     async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
//!         let Some(id) = laranative::account::token_user(request).await? else { return Ok(None) };
//!         User::find(id.parse::<i64>()?).await
//!     }
//! }
//! ```
//!
//! An account with two-factor authentication on (Laravel's own) is asked for a code too: the server
//! answers `{"two_factor": true}`, which is [`CodeNeeded`] on the phone, and
//! [`sign_in_with_code`] signs in with it.
//!
//! Tokens are random, 40 letters and digits, and the server keeps only their SHA-256, in
//! `laranative_tokens` (made the first time it's needed), with the device's name and when it was
//! last used.

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::Remote;

/// Where the phone keeps its account, in secure storage.
const KEY: &str = "laranative.account";

/// The server's table of devices' tokens.
const TOKENS: &str = "laranative_tokens";

/// The server's route for signing in and out, which the app's routes answer.
pub const TOKENS_PATH: &str = "/api/laranative/tokens";

/// The phone's account on the app's server: where it is, and this device's token for it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The server, such as `https://example.com`.
    pub server: String,
    /// Who's signed in, as the server said it: their email, or name.
    pub name: String,
    /// The email they signed in with (empty, for an account kept by an earlier version): with the
    /// server, whose the phone's data is.
    #[serde(default)]
    pub email: String,
    token: String,
}

/// The token stays out of logs.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account").field("server", &self.server).field("name", &self.name).finish_non_exhaustive()
    }
}

/// Whether a password may go to `server` over plain HTTP: only to this computer, the local network
/// or an emulator's host, as while developing. Anywhere else, it's HTTPS.
fn may_use_http(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") || host.ends_with(".test") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(std::net::IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
        Err(_) => false,
    }
}

/// `server` as the phone signs in to it, read as a URL, so no spelling of its scheme gets past:
/// HTTPS, or plain HTTP to this computer, the local network or an emulator's host only (see
/// [`may_use_http`]), with no name or password in it, and none of a query or fragment.
fn sign_in_server(server: &str) -> laravel::Result<String> {
    use laravel::http::client::reqwest::Url;

    let mut url = Url::parse(server.trim())
        .map_err(|_| laravel::Error::msg("That isn't a server's address: write it as https://example.com."))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(laravel::Error::msg("The server's address can't hold a name or password."));
    }
    match url.scheme() {
        "https" => {}
        "http" if url.host_str().is_some_and(may_use_http) => {}
        "http" => return Err(laravel::Error::msg("Sign in over HTTPS: the server's address starts with http://.")),
        _ => return Err(laravel::Error::msg("The server's address starts with https://.")),
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

impl Account {
    /// The server's route at `path`, such as `/api/sync/notes`, asked with this device's token.
    pub fn remote(&self, path: &str) -> Remote {
        Remote::new(self.url(path)).bearer(&self.token)
    }

    /// The server's address for `path`.
    pub fn url(&self, path: &str) -> String {
        format!("{}/{}", self.server.trim_end_matches('/'), path.trim_start_matches('/'))
    }

    /// This device's token, for a request of the app's own: `Authorization: Bearer`.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Whose the phone's data is: the server, and the email signed in with. The tables kept in
    /// step are kept for it ([`crate::tables::keep`]).
    pub(crate) fn identity(&self) -> String {
        format!("{} {}", self.server.trim_end_matches('/').to_lowercase(), self.email.trim().to_lowercase())
    }
}

/// The account has two-factor authentication on, so it signs in with a code too: ask for the one
/// its authenticator app shows, or a recovery code, and use [`sign_in_with_code`].
///
/// ```ignore
/// match account::sign_in(&server, &email, &password).await {
///     Err(error) if error.is::<account::CodeNeeded>() => ask_for_the_code(),
///     // ...
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeNeeded;

impl std::fmt::Display for CodeNeeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("This account signs in with a code too: the one its authenticator app shows, or a recovery code.")
    }
}

impl std::error::Error for CodeNeeded {}

/// On the phone: sign in to the app's server at `server`, with `email` and `password`, and keep
/// the token it gives this device, in the phone's Keychain or Keystore. The server's route at
/// [`TOKENS_PATH`] answers, with `{"token": "..."}`.
///
/// # Errors
///
/// Fails when the server can't be reached, or says no: the message is the server's (`The email
/// or password is wrong.`, for its 401), and outside a native app, where there's no secure storage.
/// An account with two-factor authentication on fails with [`CodeNeeded`], for
/// [`sign_in_with_code`]. A server on the internet is asked over HTTPS: plain HTTP is only for this
/// computer and the local network, while developing.
pub async fn sign_in(server: &str, email: &str, password: &str) -> laravel::Result<Account> {
    sign_in_as(server, email, json!({ "email": email, "password": password })).await
}

/// [`sign_in`], for an account with two-factor authentication on, with the `code` its
/// authenticator app shows, or one of its recovery codes. The server has it as `code`.
///
/// # Errors
///
/// Fails as [`sign_in`] does. A code that's wrong is the server's to say, as a password is.
pub async fn sign_in_with_code(server: &str, email: &str, password: &str, code: &str) -> laravel::Result<Account> {
    sign_in_as(server, email, json!({ "email": email, "password": password, "code": code.trim() })).await
}

async fn sign_in_as(server: &str, email: &str, mut form: serde_json::Value) -> laravel::Result<Account> {
    let server = sign_in_server(server)?;
    let device = crate::device::info().await.ok().and_then(|info| info.model).unwrap_or_else(|| "A phone".to_owned());
    form["device"] = device.into();
    let response = laravel::http::client::post(format!("{server}{TOKENS_PATH}"))
        .timeout(std::time::Duration::from_secs(20))
        // The password goes to this address alone: a redirect is an answer, not somewhere else to
        // send it...
        .configure_transport(|transport| transport.redirect(laravel::http::client::reqwest::redirect::Policy::none()))
        .header("accept", "application/json")
        .json(form)
        .await?;
    if !response.successful() {
        let said: serde_json::Value = response.json().unwrap_or_default();
        let message = said.get("message").and_then(serde_json::Value::as_str).filter(|message| !message.is_empty());
        return Err(laravel::Error::msg(match (response.status().as_u16(), message) {
            (_, Some(message)) => message.to_owned(),
            (401 | 403, None) => "The email or password is wrong.".to_owned(),
            (status, None) => format!("The server answered HTTP {status}."),
        }));
    }
    let answer: serde_json::Value = response.json()?;
    if answer.get("two_factor") == Some(&serde_json::Value::Bool(true)) {
        return Err(CodeNeeded.into());
    }
    let token = answer
        .get("token")
        .and_then(serde_json::Value::as_str)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| laravel::Error::msg("The server signed in without a token."))?;
    let name = answer.get("name").and_then(serde_json::Value::as_str).unwrap_or(email);
    let account = Account { server, name: name.to_owned(), email: email.trim().to_owned(), token: token.to_owned() };
    // Someone else was signed in, or to another server: they're signed out first, as `sign_out`
    // does, so nothing of theirs stays. The same account again keeps what's waiting to go, but no
    // table kept for anyone else (whose account's gone from the phone, say).
    match current().await? {
        Some(before) if before.identity() != account.identity() => leave(Some(&before)).await?,
        _ => crate::tables::forget_others(&account.identity()).await?,
    }
    crate::secure_storage::set(KEY, &serde_json::to_string(&account)?).await?;
    Ok(account)
}

/// On the phone: the account it's signed in to, if it is.
///
/// # Errors
///
/// Fails outside a native app, where there's no secure storage.
pub async fn current() -> laravel::Result<Option<Account>> {
    let stored = crate::secure_storage::get(KEY).await?;
    Ok(stored.and_then(|stored| serde_json::from_str(&stored).ok()))
}

/// On the phone: sign out, forgetting the token, and asking the server to forget it too (which it
/// may not hear, offline: the token's no use to anyone without the phone), and with it the push
/// token the phone shared. The phone stops receiving pushes ([`push::unregister`](crate::push::unregister)),
/// and nothing of the account's stays: every table kept in step or watched is
/// [forgotten](crate::tables::forget), its rows and where it's up to. Edits waiting to go (made
/// offline) have a last try at the server first; what still can't go is dropped with the rest.
/// [`tables::is_waiting`](crate::tables::is_waiting) says beforehand whether there's any.
///
/// # Errors
///
/// Fails outside a native app, where there's no secure storage, and when the tables can't be
/// forgotten: the account's signed out even so.
pub async fn sign_out() -> laravel::Result<()> {
    let account = current().await?;
    leave(account.as_ref()).await
}

/// Sign `account` out of the phone (none: no one's signed in, but something of someone's may be
/// left, such as when the phone's secure storage was cleared).
async fn leave(account: Option<&Account>) -> laravel::Result<()> {
    if let Some(account) = account {
        // What's waiting goes first, if it can, while the token still works...
        crate::tables::last_try(account).await;
        let _ = laravel::http::client::delete(account.url(TOKENS_PATH))
            .timeout(std::time::Duration::from_secs(10))
            .header("authorization", format!("Bearer {}", account.token))
            .await;
    }
    // ...no more pushes, as far as the phone can tell, even offline (without the push plugin,
    // there are none)...
    let _ = crate::push::unregister().await;
    crate::secure_storage::delete(KEY).await?;
    // ...and nothing of theirs stays for whoever signs in next.
    crate::tables::forget_all().await
}

/// On the server: make the table of devices' tokens, from one of the app's migrations, as
/// MySQL needs (it can't make a table in the middle of a request's transaction). Without it, the
/// table's made the first time it's needed, which suits SQLite and Postgres.
///
/// ```ignore
/// // database/migrations/2026_12_09_000001_create_laranative_tokens_table.rs
/// pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
///     laranative::account::migrate(tx).await
/// }
/// ```
///
/// # Errors
///
/// Returns an error when the table can't be made.
pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    if tx.schema().has_table(TOKENS).await? {
        return Ok(());
    }
    tx.schema()
        .create(TOKENS, |table| {
            table.id();
            table.string("user");
            table.string("device");
            table.string("hash").unique();
            table.big_integer("last_used").nullable();
            table.big_integer("created");
            table.index("user");
        })
        .await
}

/// The server's table of tokens, made the first time it's needed if no migration's made it.
async fn ensure_table() -> laravel::Result<()> {
    laravel::db::transaction(async |tx| migrate(tx).await).await
}

/// A device's token as the server keeps it: its SHA-256, in hex. Push tokens are kept with it too,
/// as the sign-in they were shared with.
pub(crate) fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn now() -> i64 {
    laravel::time::Timestamp::now().as_millisecond()
}

/// On the server: a new token for `user`'s phone, named `device`, if `password` is theirs; `None`
/// when it isn't, or there's no such user. The check takes as long either way, so it doesn't say
/// which emails are users'.
///
/// # Errors
///
/// Fails when the database can't be written, and, once the password's right, for a user with
/// two-factor authentication on, whose password isn't enough: return the error with `?`, and the
/// phone is told a code's needed. Checking one is Laravel's `Auth::validate` and
/// `TwoFactor::verify`, and then [`create_token`].
pub async fn issue_token<U: laravel::auth::Authenticatable>(
    user: Option<&U>,
    password: &str,
    device: &str,
) -> laravel::Result<Option<String>>
where
    U::Id: std::fmt::Display,
{
    // With no user, or no password, the same time's spent hashing, so a wrong email takes as long
    // as a wrong password...
    let Some((user, stored)) = user.and_then(|user| Some((user, user.auth_password()?))) else {
        let _ = laravel::hash::make(password).await;
        return Ok(None);
    };
    if !laravel::hash::check(password, stored).await {
        return Ok(None);
    }
    if user.two_factor().is_some() {
        return Err(laravel::Error::new(401, laravel::auth::TwoFactorRequired));
    }
    create_token(user, device).await.map(Some)
}

/// On the server: a new token for the phone named `device` of `user`, who you've checked is
/// signing in: their password, and their code if they have two-factor authentication on.
/// [`issue_token`] checks a password itself.
///
/// ```ignore
/// let Some(user) = auth.validate(&form.email, &form.password).await? else {
///     return Err(laravel::abort_with(401, "The email or password is wrong."));
/// };
/// if user.has_two_factor() {
///     let Some(code) = &form.code else { return Err(laravel::Error::new(401, TwoFactorRequired)) };
///     two_factor.verify(&user, code).await?;
/// }
/// let token = laranative::account::create_token(&user, &device).await?;
/// ```
///
/// # Errors
///
/// Fails when the database can't be written.
pub async fn create_token<U: laravel::auth::Authenticatable>(user: &U, device: &str) -> laravel::Result<String>
where
    U::Id: std::fmt::Display,
{
    ensure_table().await?;
    let token = laravel::str::random(40);
    let device: String = device.trim().chars().take(120).collect();
    laravel::db::table(TOKENS)
        .insert(
            laravel::db::Values::new()
                .set("user", user.auth_id().to_string())
                .set("device", if device.is_empty() { "A phone".to_owned() } else { device })
                .set("hash", hash(&token))
                .set("created", now()),
        )
        .await?;
    Ok(token)
}

/// On the server: who `request`'s token is for (the user's ID, as [`issue_token`] kept it), if it
/// carries one this server issued and hasn't revoked. For the app's
/// [`RequestGuard`](laravel::auth::RequestGuard), which finds the user.
///
/// # Errors
///
/// Fails when the database can't be read.
pub async fn token_user(request: &laravel::http::Request) -> laravel::Result<Option<String>> {
    let Some(token) = request.bearer_token() else { return Ok(None) };
    ensure_table().await?;
    let tokens = laravel::db::table(TOKENS).filter(laravel::db::col("hash").eq(hash(token)));
    let user: Option<String> = tokens.value("user").await?;
    if user.is_some() {
        tokens.update(laravel::db::Values::new().set("last_used", now())).await?;
    }
    Ok(user)
}

/// On the server: forget `request`'s token, as the phone signs out. With the `push-server`
/// feature, the push tokens the phone shared signed in with it go too
/// ([`push::server::forget_tokens_from`](crate::push::server::forget_tokens_from)), so the phone's
/// sent nothing more of the account's.
///
/// # Errors
///
/// Fails when the database can't be written.
pub async fn revoke_token(request: &laravel::http::Request) -> laravel::Result<()> {
    let Some(token) = request.bearer_token() else { return Ok(()) };
    ensure_table().await?;
    laravel::db::table(TOKENS).filter(laravel::db::col("hash").eq(hash(token))).delete().await?;
    #[cfg(feature = "push-server")]
    crate::push::server::forget_tokens_from(request).await?;
    Ok(())
}

/// On the server: forget every token of `user`'s, signing out all their phones, as after their
/// password changes. With the `push-server` feature, their phones' push tokens go too
/// ([`push::server::forget_user`](crate::push::server::forget_user)).
///
/// # Errors
///
/// Fails when the database can't be written.
pub async fn revoke_all(user: impl std::fmt::Display) -> laravel::Result<()> {
    ensure_table().await?;
    laravel::db::table(TOKENS).filter(laravel::db::col("user").eq(user.to_string())).delete().await?;
    #[cfg(feature = "push-server")]
    crate::push::server::forget_user(&user).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_go_over_plain_http_only_while_developing() {
        for server in [
            "http://localhost:8000",
            "http://127.0.0.1:8000",
            "http://10.0.2.2:8000",
            "http://192.168.1.20:8000/",
            "http://notebook.test",
            "http://laptop.local:8000",
            "http://[::1]:8000",
            "http://[fd00::5]",
        ] {
            assert!(sign_in_server(server).is_ok(), "{server}");
        }
        for server in [
            "http://example.com",
            "HTTP://example.com",
            "Http://8.8.8.8",
            "http://example.com.evil",
            "http://[2001:db8::1]",
            "http://localhost@example.com",
            "https://name:secret@example.com",
            "ftp://example.com",
            "example.com",
        ] {
            assert!(sign_in_server(server).is_err(), "{server}");
        }
        assert_eq!(
            sign_in_server(" HTTPS://Notebook.Example.com/app/?x=1#y ").unwrap(),
            "https://notebook.example.com/app"
        );
    }

    #[test]
    fn the_phones_data_is_the_servers_and_emails() {
        let account = |server: &str, email: &str| Account {
            server: server.into(),
            name: "Ada".into(),
            email: email.into(),
            token: "token".into(),
        };
        let ada = account("https://example.com", "ada@example.com").identity();
        assert_eq!(account("https://Example.com/", " Ada@Example.com").identity(), ada);
        assert_ne!(account("https://example.com", "grace@example.com").identity(), ada);
        assert_ne!(account("https://other.example.com", "ada@example.com").identity(), ada);
        // An account an earlier version kept has no email: it's no one else's.
        assert_ne!(account("https://example.com", "").identity(), ada);
    }

    #[test]
    fn tokens_stay_out_of_logs() {
        let account = Account {
            server: "https://example.com".into(),
            name: "Ada".into(),
            email: "ada@example.com".into(),
            token: "secret-token".into(),
        };
        assert!(!format!("{account:?}").contains("secret-token"));
        assert!(!format!("{:?}", account.remote("/api/sync/tasks")).contains("secret-token"));
    }
}
