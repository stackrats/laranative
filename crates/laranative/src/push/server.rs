//! Sending push notifications from the app's server: to Android phones through Firebase Cloud
//! Messaging, and to iPhones through APNs, Apple's push service, with the phones' tokens kept per
//! user. Needs the crate's `push-server` feature, on the server's build.
//!
//! The phone signs in ([`crate::account`]) and sends its token with
//! [`push::share_token`](crate::push::share_token); the server's route keeps it, with the sign-in
//! it came with (the hash of the phone's device token):
//!
//! ```ignore
//! // POST /api/laranative/push-tokens, signed in: `token` and `platform`
//! pub async fn push_token(user: Auth<User>, request: Request) -> laravel::Result<Response> {
//!     laranative::push::server::keep_token_from(&request, user.id).await?;
//!     Ok(StatusCode::NO_CONTENT.into_response())
//! }
//! ```
//!
//! As the phone signs out, its sign-in's push tokens are forgotten, so it's sent nothing more of
//! the account's: [`account::revoke_token`](crate::account::revoke_token) does it, with this
//! feature, as [`forget_tokens_from`] does; and [`account::revoke_all`](crate::account::revoke_all)
//! forgets all the user's, as [`forget_user`] does.
//!
//! Then the server sends to all of a user's phones, as a notification channel:
//!
//! ```ignore
//! use laranative::push::server::{Message, Push};
//!
//! impl Receives<Push> for User {
//!     fn route(&self) -> Option<String> {
//!         Some(self.id.to_string())
//!     }
//! }
//!
//! #[notification]
//! impl Notification<User> for TaskShared {
//!     #[via(Push)]
//!     fn push(&self, _user: &User) -> laravel::Result<Message> {
//!         Ok(Message::new("Task shared", &self.title).data("task", &self.uuid))
//!     }
//! }
//! ```
//!
//! or directly, with [`send`]. A token the push service says is no longer the phone's is
//! forgotten as it says so.
//!
//! The services' keys are the server's settings, in its `.env`:
//!
//! | Key | What it is |
//! | --- | --- |
//! | `FIREBASE_CREDENTIALS` | The Firebase project's service account key: the JSON file's path, or the JSON |
//! | `APNS_KEY` | The APNs key from Apple's developer site: the `.p8` file's path, or its text |
//! | `APNS_KEY_ID` | That key's ID |
//! | `APNS_TEAM_ID` | Your team's ID |
//! | `APNS_TOPIC` | The app's ID, such as `com.example.notes`; `NATIVE_APP_ID` if it isn't set |
//! | `APNS_SANDBOX` | `true` for apps built for development, whose tokens are the sandbox's |

use std::fmt::Display;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::http::client;
use ring::rand::SystemRandom;
use ring::signature::{self, EcdsaKeyPair, RsaKeyPair};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The server's table of phones' push tokens.
const TOKENS: &str = "laranative_push_tokens";

/// Firebase's scope for sending messages.
const FIREBASE_SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

/// How long a Google access token or an APNs token is used before a new one: both last an hour.
const REUSE: Duration = Duration::from_secs(50 * 60);

/// Which push service a token is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    /// Firebase Cloud Messaging.
    Android,
    /// APNs.
    Ios,
}

impl Platform {
    fn as_str(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Ios => "ios",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "android" => Some(Self::Android),
            "ios" | "iphone" | "ipados" => Some(Self::Ios),
            _ => None,
        }
    }
}

/// A phone to send to: its platform and push token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub platform: Platform,
    pub token: String,
}

/// A notification for phones: its title and text, the data the app gets with it, and the number
/// on the app's icon.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub title: Option<String>,
    pub body: Option<String>,
    /// The data the app gets with it, as text: [`Push::data`](crate::push::Push) on the phone.
    pub data: Map<String, Value>,
    /// The number on the app's icon.
    pub badge: Option<u32>,
    /// Without sound.
    pub silent: bool,
}

impl Message {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self { title: Some(title.into()), body: Some(body.into()), ..Self::default() }
    }

    /// Data for the app, as `key`: such as the ID of what the notification is about, for the
    /// screen its tap opens. Each value reaches the phone as text.
    #[must_use]
    pub fn data(mut self, key: impl Into<String>, value: impl Display) -> Self {
        self.data.insert(key.into(), Value::String(value.to_string()));
        self
    }

    /// The number on the app's icon: `0` takes it away.
    #[must_use]
    pub const fn badge(mut self, badge: u32) -> Self {
        self.badge = Some(badge);
        self
    }

    /// Without sound.
    #[must_use]
    pub const fn silent(mut self) -> Self {
        self.silent = true;
        self
    }

    /// The data, every value as text, as both services want it.
    fn text_data(&self) -> Map<String, Value> {
        self.data
            .iter()
            .map(|(key, value)| {
                let text = match value {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                (key.clone(), Value::String(text))
            })
            .collect()
    }

    /// Firebase's message for `token`.
    fn firebase(&self, token: &str) -> Value {
        let mut notification = Map::new();
        if let Some(title) = &self.title {
            notification.insert("title".into(), title.clone().into());
        }
        if let Some(body) = &self.body {
            notification.insert("body".into(), body.clone().into());
        }
        let mut android = Map::new();
        if !self.silent {
            android.insert("sound".into(), "default".into());
        }
        if let Some(badge) = self.badge {
            android.insert("notification_count".into(), badge.into());
        }
        json!({
            "message": {
                "token": token,
                "notification": notification,
                "data": self.text_data(),
                "android": { "priority": "high", "notification": android },
            }
        })
    }

    /// APNs's payload: `aps`, and the data beside it, where the iPhone's app reads it.
    fn apns(&self) -> Value {
        let mut aps = Map::new();
        let mut alert = Map::new();
        if let Some(title) = &self.title {
            alert.insert("title".into(), title.clone().into());
        }
        if let Some(body) = &self.body {
            alert.insert("body".into(), body.clone().into());
        }
        aps.insert("alert".into(), alert.into());
        if !self.silent {
            aps.insert("sound".into(), "default".into());
        }
        if let Some(badge) = self.badge {
            aps.insert("badge".into(), badge.into());
        }
        let mut payload = self.text_data();
        payload.remove("aps");
        payload.insert("aps".into(), aps.into());
        Value::Object(payload)
    }
}

/// What a send did: how many phones it reached, how many it didn't, and the tokens it forgot
/// because their service said they're no longer the phone's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sent {
    pub delivered: usize,
    pub failed: usize,
    pub forgotten: usize,
}

/// A key that signs: Google's service account's, or the APNs key.
struct Firebase {
    project: String,
    email: String,
    key_id: Option<String>,
    token_uri: String,
    key: RsaKeyPair,
    access: Mutex<Option<(String, Instant)>>,
}

struct Apns {
    key_id: String,
    team_id: String,
    topic: String,
    key: EcdsaKeyPair,
    token: Mutex<Option<(String, Instant)>>,
}

/// Sends push notifications, with the services' keys: [`Sender::from_env`] reads them from the
/// server's settings, and [`send`] uses those.
#[derive(Clone, Default)]
pub struct Sender {
    firebase: Option<Arc<Firebase>>,
    apns: Option<Arc<Apns>>,
    sandbox: bool,
}

impl std::fmt::Debug for Sender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sender")
            .field("firebase", &self.firebase.as_ref().map(|firebase| &firebase.project))
            .field("apns", &self.apns.as_ref().map(|apns| &apns.topic))
            .field("sandbox", &self.sandbox)
            .finish()
    }
}

/// A setting's value: the file at its path, if it names one, or else the value itself.
fn file_or_text(value: &str) -> laravel::Result<String> {
    let value = value.trim();
    if value.starts_with('{') || value.starts_with("-----") {
        return Ok(value.to_owned());
    }
    std::fs::read_to_string(value).map_err(|error| laravel::Error::msg(format!("couldn't read {value}: {error}")))
}

/// The DER inside a PEM block, such as `-----BEGIN PRIVATE KEY-----`.
fn pem(text: &str) -> laravel::Result<Vec<u8>> {
    let body: String =
        text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("-----")).collect();
    STANDARD.decode(body).map_err(|_| laravel::Error::msg("the key isn't PEM text"))
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().map(|value| value.trim().trim_matches('"').to_owned()).filter(|value| !value.is_empty())
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// A signed JWT: its header and claims, each base64url, and then `sign`'s signature of them.
fn jwt(
    header: &Value,
    claims: &Value,
    sign: impl FnOnce(&[u8]) -> laravel::Result<Vec<u8>>,
) -> laravel::Result<String> {
    let signing =
        format!("{}.{}", URL_SAFE_NO_PAD.encode(header.to_string()), URL_SAFE_NO_PAD.encode(claims.to_string()));
    let signature = sign(signing.as_bytes())?;
    Ok(format!("{signing}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

impl Sender {
    /// No services yet: add them with [`firebase`](Self::firebase) and [`apns`](Self::apns).
    pub fn new() -> Self {
        Self::default()
    }

    /// The services the server's settings have keys for (see the module's docs). A service with
    /// no key isn't used: a send to its phones fails.
    ///
    /// # Errors
    ///
    /// Fails when a key is set but can't be read or used.
    pub fn from_env() -> laravel::Result<Self> {
        let mut sender = Self::new();
        if let Some(credentials) = env("FIREBASE_CREDENTIALS") {
            sender = sender.firebase(&file_or_text(&credentials)?)?;
        }
        if let Some(key) = env("APNS_KEY") {
            let (Some(key_id), Some(team_id)) = (env("APNS_KEY_ID"), env("APNS_TEAM_ID")) else {
                return Err(laravel::Error::msg("APNS_KEY is set, but APNS_KEY_ID and APNS_TEAM_ID are needed too"));
            };
            let Some(topic) = env("APNS_TOPIC").or_else(|| env("NATIVE_APP_ID")) else {
                return Err(laravel::Error::msg("APNs needs the app's ID: set APNS_TOPIC, such as com.example.notes"));
            };
            sender = sender.apns(&file_or_text(&key)?, &key_id, &team_id, &topic)?;
            let sandbox = env("APNS_SANDBOX")
                .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on"));
            if sandbox {
                sender = sender.sandbox();
            }
        }
        Ok(sender)
    }

    /// Send to Android phones through Firebase, with its project's service account key: the JSON
    /// the Firebase console downloads (Project settings, Service accounts).
    ///
    /// # Errors
    ///
    /// Fails when it isn't a service account key.
    pub fn firebase(mut self, service_account: &str) -> laravel::Result<Self> {
        #[derive(Deserialize)]
        struct Account {
            project_id: String,
            client_email: String,
            private_key: String,
            private_key_id: Option<String>,
            token_uri: Option<String>,
        }
        let account: Account = serde_json::from_str(service_account)
            .map_err(|_| laravel::Error::msg("FIREBASE_CREDENTIALS isn't a service account key's JSON"))?;
        let key = RsaKeyPair::from_pkcs8(&pem(&account.private_key)?)
            .map_err(|_| laravel::Error::msg("the service account's private key can't sign"))?;
        let token_uri = account.token_uri.unwrap_or_else(|| "https://oauth2.googleapis.com/token".to_owned());
        if !token_uri.starts_with("https://") {
            return Err(laravel::Error::msg("the service account's token_uri must use https://"));
        }
        self.firebase = Some(Arc::new(Firebase {
            project: account.project_id,
            email: account.client_email,
            key_id: account.private_key_id,
            token_uri,
            key,
            access: Mutex::new(None),
        }));
        Ok(self)
    }

    /// Send to iPhones through APNs, with a key from Apple's developer site (Keys, with Apple Push
    /// Notifications service): its `.p8` text, its ID, your team's ID, and the app's ID.
    ///
    /// # Errors
    ///
    /// Fails when the key isn't a `.p8` key.
    pub fn apns(mut self, p8: &str, key_id: &str, team_id: &str, topic: &str) -> laravel::Result<Self> {
        let key =
            EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &pem(p8)?, &SystemRandom::new())
                .map_err(|_| laravel::Error::msg("APNS_KEY isn't an APNs key (.p8)"))?;
        self.apns = Some(Arc::new(Apns {
            key_id: key_id.trim().to_owned(),
            team_id: team_id.trim().to_owned(),
            topic: topic.trim().to_owned(),
            key,
            token: Mutex::new(None),
        }));
        Ok(self)
    }

    /// APNs's sandbox, for apps built for development (from Xcode, or `laranative run ios`):
    /// their tokens are the sandbox's. TestFlight and the App Store use the real one.
    #[must_use]
    pub const fn sandbox(mut self) -> Self {
        self.sandbox = true;
        self
    }

    /// Send `message` to every phone of `user`'s, as [`keep_token`] kept them.
    ///
    /// # Errors
    ///
    /// Fails when the database can't be read, or a phone's service has no key.
    pub async fn to_user(&self, user: impl Display, message: &Message) -> laravel::Result<Sent> {
        let devices = devices(user).await?;
        self.to(&devices, message).await
    }

    /// Send `message` to `devices`. A token its service says is no longer the phone's is
    /// forgotten. A failure delivering to one device is counted in [`Sent::failed`] and doesn't
    /// stop delivery to the remaining devices.
    ///
    /// # Errors
    ///
    /// Fails when the database can't be written while forgetting a gone token.
    pub async fn to(&self, devices: &[Device], message: &Message) -> laravel::Result<Sent> {
        let mut sent = Sent::default();
        for device in devices {
            let outcome = match device.platform {
                Platform::Android => self.to_android(&device.token, message).await,
                Platform::Ios => self.to_iphone(&device.token, message).await,
            };
            match outcome {
                Ok(Outcome::Delivered) => sent.delivered += 1,
                Ok(Outcome::Failed) | Err(_) => sent.failed += 1,
                Ok(Outcome::Gone) => {
                    forget_token(&device.token).await?;
                    sent.failed += 1;
                    sent.forgotten += 1;
                }
            }
        }
        Ok(sent)
    }

    async fn to_android(&self, token: &str, message: &Message) -> laravel::Result<Outcome> {
        if !valid_token(Platform::Android, token) {
            return Ok(Outcome::Failed);
        }
        let firebase = self
            .firebase
            .as_ref()
            .ok_or_else(|| laravel::Error::msg("push to Android needs Firebase's key: set FIREBASE_CREDENTIALS"))?;
        let access = firebase.access_token().await?;
        let url = format!("https://fcm.googleapis.com/v1/projects/{}/messages:send", firebase.project);
        let response =
            client::post(url).token(access).timeout(Duration::from_secs(20)).json(message.firebase(token)).await?;
        if response.successful() {
            return Ok(Outcome::Delivered);
        }
        // The token's gone (the app was removed, or its data cleared), or never was a token...
        let said: Value = response.json().unwrap_or_default();
        let code = said.pointer("/error/details/0/errorCode").and_then(Value::as_str).unwrap_or_default();
        let gone = response.status().as_u16() == 404
            || code == "UNREGISTERED"
            || (code == "INVALID_ARGUMENT"
                && said
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .is_some_and(|text| text.contains("registration token")));
        Ok(if gone { Outcome::Gone } else { Outcome::Failed })
    }

    async fn to_iphone(&self, token: &str, message: &Message) -> laravel::Result<Outcome> {
        if !valid_token(Platform::Ios, token) {
            return Ok(Outcome::Failed);
        }
        let apns =
            self.apns.as_ref().ok_or_else(|| laravel::Error::msg("push to iPhones needs an APNs key: set APNS_KEY"))?;
        let host = if self.sandbox { "api.sandbox.push.apple.com" } else { "api.push.apple.com" };
        let response = client::post(format!("https://{host}/3/device/{token}"))
            .header("authorization", format!("bearer {}", apns.token()?))
            .header("apns-topic", &apns.topic)
            .header("apns-push-type", "alert")
            .header("apns-priority", "10")
            .timeout(Duration::from_secs(20))
            .json(message.apns())
            .await?;
        if response.successful() {
            return Ok(Outcome::Delivered);
        }
        let said: Value = response.json().unwrap_or_default();
        let reason = said.get("reason").and_then(Value::as_str).unwrap_or_default();
        let gone = response.status().as_u16() == 410 || matches!(reason, "BadDeviceToken" | "Unregistered");
        Ok(if gone { Outcome::Gone } else { Outcome::Failed })
    }
}

enum Outcome {
    Delivered,
    Failed,
    Gone,
}

impl Firebase {
    /// A Google access token for Firebase, from the service account: kept for most of the hour it
    /// lasts.
    async fn access_token(&self) -> laravel::Result<String> {
        if let Some((token, made)) = self.access.lock().map_err(|_| laravel::Error::msg("poisoned"))?.clone()
            && made.elapsed() < REUSE
        {
            return Ok(token);
        }
        let now = now_seconds();
        let mut header = json!({ "alg": "RS256", "typ": "JWT" });
        if let Some(key_id) = &self.key_id {
            header["kid"] = key_id.clone().into();
        }
        let claims = json!({
            "iss": self.email,
            "scope": FIREBASE_SCOPE,
            "aud": self.token_uri,
            "iat": now,
            "exp": now + 3600,
        });
        let assertion = jwt(&header, &claims, |signing| {
            let mut signature = vec![0; self.key.public().modulus_len()];
            self.key
                .sign(&signature::RSA_PKCS1_SHA256, &SystemRandom::new(), signing, &mut signature)
                .map_err(|_| laravel::Error::msg("the service account's key couldn't sign"))?;
            Ok(signature)
        })?;
        let response = client::post(&self.token_uri)
            .timeout(Duration::from_secs(20))
            .form([("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", assertion.as_str())])
            .await?;
        if !response.successful() {
            return Err(laravel::Error::msg(format!(
                "Google refused the service account's key (HTTP {}): {}",
                response.status().as_u16(),
                response.text()
            )));
        }
        let answer: Value = response.json()?;
        let token = answer
            .get("access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| laravel::Error::msg("Google gave no access token"))?
            .to_owned();
        *self.access.lock().map_err(|_| laravel::Error::msg("poisoned"))? = Some((token.clone(), Instant::now()));
        Ok(token)
    }
}

impl Apns {
    /// The token APNs wants: a JWT the key signs, kept for most of the hour it lasts (APNs refuses
    /// new ones more often than every twenty minutes).
    fn token(&self) -> laravel::Result<String> {
        let mut kept = self.token.lock().map_err(|_| laravel::Error::msg("poisoned"))?;
        if let Some((token, made)) = kept.as_ref()
            && made.elapsed() < REUSE
        {
            return Ok(token.clone());
        }
        let header = json!({ "alg": "ES256", "kid": self.key_id });
        let claims = json!({ "iss": self.team_id, "iat": now_seconds() });
        let token = jwt(&header, &claims, |signing| {
            self.key
                .sign(&SystemRandom::new(), signing)
                .map(|signature| signature.as_ref().to_vec())
                .map_err(|_| laravel::Error::msg("the APNs key couldn't sign"))
        })?;
        *kept = Some((token.clone(), Instant::now()));
        Ok(token)
    }
}

/// The sender [`send`] uses: the server's settings', made once.
fn sender() -> laravel::Result<&'static Sender> {
    static SENDER: OnceLock<Sender> = OnceLock::new();
    if let Some(sender) = SENDER.get() {
        return Ok(sender);
    }
    let made = Sender::from_env()?;
    Ok(SENDER.get_or_init(|| made))
}

/// Send `message` to every phone of `user`'s, with the keys in the server's settings.
///
/// # Errors
///
/// Fails when a key in the settings can't be used, a phone's service has no key, or the database
/// can't be read or written.
pub async fn send(user: impl Display, message: &Message) -> laravel::Result<Sent> {
    sender()?.to_user(user, message).await
}

/// The notification channel: `#[via(Push)]` on a notification's method that returns a
/// [`Message`], and `Receives<Push>` on the notifiable, whose route is its user's ID, as
/// [`keep_token`] kept it. A queued notification sends from the queue's worker.
#[derive(Debug, Clone, Copy)]
pub struct Push;

#[laravel::notification::channel(name = "laranative-push")]
impl Push {
    async fn send(user: String, message: Message) -> laravel::Result<()> {
        send(user, &message).await.map(|_| ())
    }
}

/// Make the table of phones' push tokens, from one of the app's migrations (MySQL can't make a
/// table in the middle of a request's transaction). Without it, the table's made the first time
/// it's needed, which suits SQLite and Postgres. A table an earlier version made gets the column
/// it lacks, `session`, the sign-in each token came with: on MySQL, from a new migration that
/// calls this again.
///
/// # Errors
///
/// Returns an error when the table can't be made.
pub async fn migrate(tx: &mut laravel::db::AnyTransaction<'_>) -> laravel::Result<()> {
    if !tx.schema().has_table(TOKENS).await? {
        return tx
            .schema()
            .create(TOKENS, |table| {
                table.id();
                table.string("user");
                table.string("platform");
                table.string("token").unique();
                table.string("session").nullable();
                table.big_integer("updated");
                table.index("user");
                table.index("session");
            })
            .await;
    }
    if !tx.schema().has_column(TOKENS, "session").await? {
        tx.schema()
            .alter(TOKENS, |table| {
                table.string("session").nullable();
                table.index("session");
            })
            .await?;
    }
    Ok(())
}

async fn ensure_table() -> laravel::Result<()> {
    laravel::db::transaction(async |tx| migrate(tx).await).await
}

/// The table of push tokens, up to date, if there is one: there's none until a phone shares one.
async fn existing_table() -> laravel::Result<bool> {
    laravel::db::transaction(async |tx| {
        if !tx.schema().has_table(TOKENS).await? {
            return Ok(false);
        }
        migrate(tx).await?;
        Ok(true)
    })
    .await
}

/// Keep `token` as a phone of `user`'s, replacing whoever had it: a phone that's signed in as
/// someone else since now notifies them. It's kept with no sign-in, so signing out doesn't forget
/// it: [`keep_token_from`] keeps a phone's with its sign-in.
///
/// # Errors
///
/// Fails when the token is empty or too long, or the database can't be written.
pub async fn keep_token(user: impl Display, platform: Platform, token: &str) -> laravel::Result<()> {
    keep(user, platform, token, None).await
}

/// Whether `token` is well-formed for `platform`: non-empty, within 255 bytes, and safe for
/// its transport (URL path segment for APNs, no control characters or whitespace for FCM).
fn valid_token(platform: Platform, token: &str) -> bool {
    if token.is_empty() || token.len() > 255 {
        return false;
    }
    match platform {
        Platform::Ios => token.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
        Platform::Android => !token.chars().any(|c| c.is_whitespace() || c.is_control()),
    }
}

/// Keep `token` as a phone of `user`'s, shared signed in as `session` (its device token's hash).
async fn keep(user: impl Display, platform: Platform, token: &str, session: Option<String>) -> laravel::Result<()> {
    let token = token.trim();
    if !valid_token(platform, token) {
        return Err(laravel::abort_with(422, "That isn't a push token."));
    }
    ensure_table().await?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX));
    laravel::db::table(TOKENS)
        .update_or_insert(
            laravel::db::Values::new().set("token", token),
            laravel::db::Values::new()
                .set("user", user.to_string())
                .set("platform", platform.as_str())
                .set("session", laravel::db::Value::Text(session.map(Into::into)))
                .set("updated", now),
        )
        .await?;
    Ok(())
}

/// Keep the token in `request`'s JSON, `{"token": "...", "platform": "android"}`, as a phone of
/// `user`'s: the route [`share_token`](crate::push::share_token) posts to. It's kept with the
/// sign-in the request carries (its bearer token), and forgotten as that signs out
/// ([`forget_tokens_from`]).
///
/// # Errors
///
/// Answers 422 when the JSON has no token, or a platform that isn't `android` or `ios`, and fails
/// when the database can't be written.
pub async fn keep_token_from(request: &laravel::http::Request, user: impl Display) -> laravel::Result<()> {
    let body: Map<String, Value> = request.json().map_err(|_| laravel::abort_with(422, "Send the token as JSON."))?;
    let token = body.get("token").and_then(Value::as_str).unwrap_or_default();
    let platform = body
        .get("platform")
        .and_then(Value::as_str)
        .and_then(Platform::parse)
        .ok_or_else(|| laravel::abort_with(422, "The platform is android or ios."))?;
    keep(user, platform, token, request.bearer_token().map(crate::account::hash)).await
}

/// Forget the push tokens the phone shared signed in with `request`'s token, as it signs out: the
/// sign-out route calls it, or [`account::revoke_token`](crate::account::revoke_token) does, with
/// this feature.
///
/// # Errors
///
/// Fails when the database can't be written.
pub async fn forget_tokens_from(request: &laravel::http::Request) -> laravel::Result<()> {
    let Some(token) = request.bearer_token() else { return Ok(()) };
    if existing_table().await? {
        let session = crate::account::hash(token);
        laravel::db::table(TOKENS).filter(laravel::db::col("session").eq(session)).delete().await?;
    }
    Ok(())
}

/// Forget `token`: the phone signed out, or its service said it's gone.
///
/// # Errors
///
/// Fails when the database can't be written.
pub async fn forget_token(token: &str) -> laravel::Result<()> {
    ensure_table().await?;
    laravel::db::table(TOKENS).filter(laravel::db::col("token").eq(token.trim())).delete().await?;
    Ok(())
}

/// Forget every phone of `user`'s, as signing all their phones out does
/// ([`account::revoke_all`](crate::account::revoke_all)).
///
/// # Errors
///
/// Fails when the database can't be written.
pub async fn forget_user(user: impl Display) -> laravel::Result<()> {
    if existing_table().await? {
        laravel::db::table(TOKENS).filter(laravel::db::col("user").eq(user.to_string())).delete().await?;
    }
    Ok(())
}

/// `user`'s phones, as [`keep_token`] kept them.
///
/// # Errors
///
/// Fails when the database can't be read.
pub async fn devices(user: impl Display) -> laravel::Result<Vec<Device>> {
    ensure_table().await?;
    let rows = laravel::db::table(TOKENS)
        .filter(laravel::db::col("user").eq(user.to_string()))
        .select(["platform", "token"])
        .get::<(String, String)>()
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(platform, token)| Some(Device { platform: Platform::parse(&platform)?, token }))
        .collect())
}

#[cfg(test)]
mod tests {
    use ring::signature::{ECDSA_P256_SHA256_FIXED, KeyPair, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};

    use super::*;

    const SERVICE_ACCOUNT: &str = include_str!("../../tests/fixtures/push/firebase-test-service-account.json");
    const APNS_KEY: &str = include_str!("../../tests/fixtures/push/apns-test-key.p8");

    fn parts(jwt: &str) -> (Value, Value, Vec<u8>, String) {
        let pieces: Vec<&str> = jwt.split('.').collect();
        assert_eq!(pieces.len(), 3, "{jwt}");
        let decode = |piece: &str| URL_SAFE_NO_PAD.decode(piece).unwrap();
        (
            serde_json::from_slice(&decode(pieces[0])).unwrap(),
            serde_json::from_slice(&decode(pieces[1])).unwrap(),
            decode(pieces[2]),
            format!("{}.{}", pieces[0], pieces[1]),
        )
    }

    #[test]
    fn a_message_is_what_firebase_and_apns_each_want() {
        let message = Message::new("Task shared", "Buy milk").data("task", "t-1").data("count", 3).badge(2);
        let firebase = message.firebase("phone-token");
        assert_eq!(firebase["message"]["token"], "phone-token");
        assert_eq!(firebase["message"]["notification"], json!({ "title": "Task shared", "body": "Buy milk" }));
        assert_eq!(firebase["message"]["data"], json!({ "task": "t-1", "count": "3" }), "data's values are text");
        assert_eq!(
            firebase["message"]["android"]["notification"],
            json!({ "sound": "default", "notification_count": 2 })
        );

        let apns = message.apns();
        assert_eq!(
            apns["aps"],
            json!({ "alert": { "title": "Task shared", "body": "Buy milk" }, "sound": "default", "badge": 2 })
        );
        assert_eq!(apns["task"], "t-1", "the data beside aps, where the iPhone reads it");

        // Data called `aps` can't take APNs's place...
        let sneaky = Message::new("a", "b").data("aps", "x").silent().apns();
        assert_eq!(sneaky["aps"], json!({ "alert": { "title": "a", "body": "b" } }));
    }

    #[test]
    fn apns_tokens_are_signed_with_the_key_and_kept() {
        let sender = Sender::new().apns(APNS_KEY, "KEY123", "TEAM456", "com.example.notes").unwrap();
        let apns = sender.apns.as_ref().unwrap();
        let token = apns.token().unwrap();
        let (header, claims, signature, signed) = parts(&token);
        assert_eq!(header, json!({ "alg": "ES256", "kid": "KEY123" }));
        assert_eq!(claims["iss"], "TEAM456");
        let public = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, apns.key.public_key().as_ref().to_vec());
        public.verify(signed.as_bytes(), &signature).expect("signed by the APNs key");
        assert_eq!(apns.token().unwrap(), token, "APNs refuses new tokens too often");
    }

    #[test]
    fn googles_assertion_is_signed_with_the_service_accounts_key() {
        let sender = Sender::new().firebase(SERVICE_ACCOUNT).unwrap();
        let firebase = sender.firebase.as_ref().unwrap();
        assert_eq!(firebase.project, "laranative-test");
        let header = json!({ "alg": "RS256", "typ": "JWT", "kid": "test-key" });
        let claims = json!({ "iss": firebase.email, "scope": FIREBASE_SCOPE, "aud": firebase.token_uri });
        let assertion = jwt(&header, &claims, |signing| {
            let mut signature = vec![0; firebase.key.public().modulus_len()];
            firebase.key.sign(&signature::RSA_PKCS1_SHA256, &SystemRandom::new(), signing, &mut signature).unwrap();
            Ok(signature)
        })
        .unwrap();
        let (_, read, signature, signed) = parts(&assertion);
        assert_eq!(read["scope"], FIREBASE_SCOPE);
        let public = UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, firebase.key.public().as_ref().to_vec());
        public.verify(signed.as_bytes(), &signature).expect("signed by the service account's key");
    }

    #[test]
    fn keys_that_arent_say_so() {
        assert!(Sender::new().firebase("{}").is_err());
        assert!(Sender::new().firebase("not json").is_err());
        assert!(
            Sender::new().apns("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----", "k", "t", "a").is_err()
        );
        let both = Sender::new().firebase(SERVICE_ACCOUNT).unwrap().apns(APNS_KEY, "k", "t", "a").unwrap().sandbox();
        assert!(both.sandbox && both.firebase.is_some() && both.apns.is_some());
        assert!(!format!("{both:?}").contains("PRIVATE"), "the keys stay out of logs");
    }

    #[test]
    fn platforms_read_as_phones_name_themselves() {
        assert_eq!(Platform::parse("Android"), Some(Platform::Android));
        assert_eq!(Platform::parse("ios"), Some(Platform::Ios));
        assert_eq!(Platform::parse("iPadOS"), Some(Platform::Ios));
        assert_eq!(Platform::parse("windows"), None);
    }

    #[test]
    fn tokens_and_token_uri_are_validated() {
        assert!(valid_token(Platform::Ios, "0123456789abcdefABCDEF"));
        assert!(valid_token(Platform::Ios, "apns-1"));
        for bad in ["", "../other", "tok?x=1", "tok#frag", "tok/path", "tok\r\n", "tok space", "tok%2f.."] {
            assert!(!valid_token(Platform::Ios, bad), "{bad:?}");
        }
        assert!(valid_token(Platform::Android, "fcm:token_1-2"));
        for bad in ["", "fcm\r\n", "fcm\0", "fcm token"] {
            assert!(!valid_token(Platform::Android, bad), "{bad:?}");
        }

        let mut account: Value = serde_json::from_str(SERVICE_ACCOUNT).unwrap();
        account["token_uri"] = json!("http://oauth2.googleapis.com/token");
        assert!(Sender::new().firebase(&account.to_string()).is_err());
    }

    #[tokio::test]
    async fn one_failing_device_does_not_abort_remaining_devices() {
        let sender = Sender::new();
        let devices = [
            Device { platform: Platform::Android, token: "fcm-1".into() },
            Device { platform: Platform::Ios, token: "../evil".into() },
            Device { platform: Platform::Ios, token: "apns-1".into() },
        ];
        let sent = sender.to(&devices, &Message::new("Hi", "Body")).await.unwrap();
        assert_eq!(sent, Sent { delivered: 0, failed: 3, forgotten: 0 });
    }
}
