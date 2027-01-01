//! The messages between the LaraNative dev server on a laptop and the LaraNative Dev app on a phone.
//!
//! The laptop runs the application. The phone shows it in a webview loaded from the laptop, and
//! runs the native functions the application calls. They talk over one WebSocket at [`PATH`]:
//!
//! ```text
//! laptop ── Call { id, function, parameters } ──► phone
//! laptop ◄── Result { id, .. } ─────────────────── phone
//! laptop ◄── Event { event, payload } ──────────── phone   (a tapped alert button, …)
//! laptop ── PageEvent { event, payload } ────────► phone   (after the app's listeners ran)
//! laptop ── Telemetry { entry } ─────────────────► phone   (what's happening in the app)
//! ```
//!
//! [`Entry`]s describe what the app is doing: requests, native calls and events, logs, phones.
//! The dev console in the browser and LaraNative Dev's inspector both show them. `laranative dev`
//! adds its own: the app building and starting, and what phones' webviews print to their console.
//!
//! The phone finds the laptop from a [`ConnectLink`], which the dev server shows as a QR code.

#[cfg(feature = "tls")]
pub mod tls;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

/// The dev server's WebSocket path.
pub const PATH: &str = "/_native/dev";

/// The URL scheme of connect links, which opens the dev client on a phone.
pub const SCHEME: &str = "laranative-dev";

/// The web address that opens LaraNative Dev: on a phone with the app, the app; on one without,
/// laranative.com's page, which says how to get it and opens it once it's there.
pub const WEB_LINK: &str = "https://laranative.com/connect";

/// This protocol's version. LaraNative Dev sends its own when it connects, and the dev server
/// says when the two differ, which is when LaraNative Dev needs updating.
pub const VERSION: u32 = 2;

/// The dev server's state, for LaraNative Dev to show while the app restarts: `GET` it from the
/// app's address. JSON: `{"state": "building" | "running" | "failed", "message": "…"}`, the
/// message saying what changed, or the compiler's errors.
pub const STATUS_PATH: &str = "/_laranative/status";

/// Where LaraNative Dev posts what the page prints to its console: `POST` a JSON array of
/// [`ConsoleMessage`]s, with the connect link's token as `?token=`.
pub const CONSOLE_PATH: &str = "/_laranative/console";

/// Where the dev server proves, through a phone's USB connection, that it holds the connect link's
/// token: `GET` it with `?nonce=` (hex), and it answers [`usb_proof`] of the nonce, as text. It only
/// answers through `adb reverse`, never over the network.
///
/// A phone that can't reach the laptop over Wi-Fi tries the dev server's port on its own loopback,
/// where `adb reverse` puts it. Another app on the phone could be listening there instead, so
/// LaraNative Dev asks for the proof first, and only then sends the token.
pub const USB_PATH: &str = "/_laranative/usb";

/// The dev server's answer to `nonce` at [`USB_PATH`]: HMAC-SHA256 of it under the token, in hex.
pub fn usb_proof(token: &str, nonce: &str) -> String {
    use hmac::Mac as _;

    hex(&usb_mac(token, nonce).finalize().into_bytes())
}

/// Whether `proof` is the dev server's answer to `nonce`, compared in constant time.
pub fn is_usb_proof(token: &str, nonce: &str, proof: &str) -> bool {
    use hmac::Mac as _;

    let proof = proof.trim();
    let bytes: Option<Vec<u8>> = proof
        .len()
        .is_multiple_of(2)
        .then(|| (0..proof.len()).step_by(2).map(|at| u8::from_str_radix(proof.get(at..at + 2)?, 16).ok()).collect())
        .flatten();
    bytes.is_some_and(|bytes| usb_mac(token, nonce).verify_slice(&bytes).is_ok())
}

fn usb_mac(token: &str, nonce: &str) -> hmac::Hmac<sha2::Sha256> {
    use hmac::{KeyInit as _, Mac as _};

    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(token.as_bytes()).expect("HMAC takes keys of any length");
    mac.update(b"laranative-dev usb ");
    mac.update(nonce.as_bytes());
    mac
}

/// A line from the page's console, as LaraNative Dev reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleMessage {
    /// `log`, `info`, `warn`, `error` or `debug`.
    pub level: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
}

/// Where files move between the laptop and the phone while developing: a native call can name a
/// file on the laptop, such as a photo to share, and an event or result can name one on the phone,
/// such as a photo just taken. `POST` a phone's file here, with the token as `?token=` and its name
/// as `&name=`, to get `{"path": "…"}` on the laptop; `GET` `FILES_PATH/<id>/<name>` for a laptop
/// file the dev server named in a call.
pub const FILES_PATH: &str = "/_native/dev/files";

/// Where LaraNative Dev's webview gets the dev server's session: `GET` it with the connect link's
/// token as `?token=` and the page to open as `&to=`, and it sets [`SESSION_COOKIE`] and sends the
/// webview on. Pages, and Vite's modules, need the session (or [`TOKEN_HEADER`]) unless they're
/// asked for from this computer, at `localhost`.
pub const SESSION_PATH: &str = "/_laranative/session";

/// The cookie that carries the dev server's session in LaraNative Dev's webview: [`session`] of
/// the token, rather than the token itself. HttpOnly, so the page's scripts can't read it.
pub const SESSION_COOKIE: &str = "laranative_dev_session";

/// The header that carries the token for what isn't a webview, such as LaraNative Dev's own
/// requests for the dev server's status.
pub const TOKEN_HEADER: &str = "x-laranative-dev-token";

/// The value of [`SESSION_COOKIE`] for `token`: HMAC-SHA256 of a fixed text under the token, in hex.
pub fn session(token: &str) -> String {
    use hmac::{KeyInit as _, Mac as _};

    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(token.as_bytes()).expect("HMAC takes keys of any length");
    mac.update(b"laranative-dev session");
    hex(&mac.finalize().into_bytes())
}

/// Whether a request carries the dev server's token: as [`TOKEN_HEADER`], or as the session in its
/// `Cookie` headers. Compared in constant time.
pub fn has_token<'a>(
    token: &str,
    token_header: Option<&str>,
    cookie_headers: impl IntoIterator<Item = &'a str>,
) -> bool {
    if token_header.is_some_and(|offered| same(offered.trim().as_bytes(), token.as_bytes())) {
        return true;
    }
    let expected = session(token);
    // Every cookie is looked at, so how long the answer takes doesn't say where the session was...
    cookie_headers
        .into_iter()
        .flat_map(|header| header.split(';'))
        .filter_map(|cookie| cookie.trim().split_once('='))
        .filter(|(name, _)| *name == SESSION_COOKIE)
        .fold(false, |found, (_, value)| same(value.trim_matches('"').as_bytes(), expected.as_bytes()) | found)
}

/// Whether `offered` is `token`, compared in constant time.
pub fn is_token(token: &str, offered: &str) -> bool {
    same(offered.as_bytes(), token.as_bytes())
}

/// Whether `a` and `b` are the same, taking as long whatever they hold.
fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    std::hint::black_box(a.iter().zip(b).fold(0u8, |difference, (x, y)| difference | (x ^ y))) == 0
}

/// Whether a request's `Host` names this computer: `localhost`, `127.0.0.1` or `[::1]`, with or
/// without a port. A web page that reaches this computer through a DNS name it controls names
/// that instead.
pub fn is_local_host(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => name,
        _ => host,
    };
    matches!(name, "localhost" | "127.0.0.1" | "[::1]")
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// Where an app kept what developing made before it moved out of the app, under its root:
/// [`dev_dir`] moves it.
pub const LEGACY_DEV_DIR: &str = "storage/laranative";

/// The token phones connect with, in [`dev_dir`]. It stays the same across restarts, so a phone
/// reconnects by itself.
pub const TOKEN_FILE: &str = "dev.token";

/// The connect code as an SVG image, in [`dev_dir`], for sharing or printing. It holds the token.
pub const QR_FILE: &str = "dev-qr.svg";

/// The cookies the app set for the phone, in [`dev_dir`], so the phone stays signed in across
/// restarts.
pub const COOKIES_FILE: &str = "cookies";

/// Where `laranative dev` keeps what developing the app at `app_dir` makes: the token phones
/// connect with, the connect code as an image, and the phone's cookies. It's outside the app, in
/// `~/.laranative/dev/<the app's folder name>-<a hash of its path>/`, readable by its owner only,
/// so nothing that serves the app's files, such as Vite, can serve these, and Git never sees them.
/// What an older version kept in the app's `storage/laranative` moves there.
///
/// # Errors
///
/// When the directory can't be made, or is a symbolic link.
pub fn dev_dir(app_dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).filter(|home| !home.is_empty());
    let Some(home) = home else {
        // Nowhere else to keep them: the app's own directory, kept out of Git...
        let dir = app_dir.join(LEGACY_DEV_DIR);
        private_dir(&dir)?;
        let ignore = dir.join(".gitignore");
        if !ignore.exists() {
            std::fs::write(ignore, "*\n")?;
        }
        return Ok(dir);
    };
    let dir = dev_dir_in(std::path::Path::new(&home), app_dir);
    private_dir(&dir)?;
    move_legacy(app_dir, &dir);
    Ok(dir)
}

/// [`dev_dir`] for the app at `app_dir`, in the home directory `home`.
fn dev_dir_in(home: &std::path::Path, app_dir: &std::path::Path) -> std::path::PathBuf {
    use sha2::Digest as _;

    let app_dir = std::fs::canonicalize(app_dir).unwrap_or_else(|_| app_dir.to_owned());
    let hash = hex(&sha2::Sha256::digest(app_dir.to_string_lossy().as_bytes())[..8]);
    let name: String = app_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '-' })
        .take(40)
        .collect();
    let name = if name.is_empty() { "app".to_owned() } else { name };
    home.join(".laranative/dev").join(format!("{name}-{hash}"))
}

/// Make `dir`, readable by its owner only, and refuse it when it's a symbolic link.
fn private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;

        builder.mode(0o700);
    }
    builder.create(dir)?;
    if !std::fs::symlink_metadata(dir)?.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the dev directory must not be a symbolic link",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Move the token and cookies an older version kept in the app to `dir`, so phones reconnect as
/// they did, and remove the rest: the connect code, which holds the token, and the folder.
fn move_legacy(app_dir: &std::path::Path, dir: &std::path::Path) {
    let legacy = app_dir.join(LEGACY_DEV_DIR);
    if !std::fs::symlink_metadata(&legacy).is_ok_and(|metadata| metadata.is_dir()) {
        return;
    }
    for name in [TOKEN_FILE, COOKIES_FILE] {
        let (old, new) = (legacy.join(name), dir.join(name));
        if old.is_file() && !new.exists() && std::fs::copy(&old, &new).is_ok() {
            restrict(&new);
        }
        if new.exists() {
            let _ = std::fs::remove_file(&old);
        }
    }
    let _ = std::fs::remove_file(legacy.join(QR_FILE));
    // The folder goes once nothing but its `.gitignore` is left...
    let left: Vec<_> =
        std::fs::read_dir(&legacy).into_iter().flatten().flatten().map(|entry| entry.file_name()).collect();
    if left.iter().all(|name| name == ".gitignore") {
        let _ = std::fs::remove_file(legacy.join(".gitignore"));
        let _ = std::fs::remove_dir(&legacy);
    }
}

/// Write `contents` to `path`, readable by its owner only.
///
/// # Errors
///
/// When the file can't be written.
pub fn write_private(path: &std::path::Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write as _;

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;

        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(contents.as_ref())
}

fn restrict(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Pick the IPv4 address the system routes local broadcasts through. Connecting
/// the socket selects an interface without sending any network traffic.
pub fn lan_ip() -> Option<std::net::IpAddr> {
    use std::net::{Ipv4Addr, UdpSocket};

    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.set_broadcast(true).ok()?;
    socket.connect((Ipv4Addr::BROADCAST, 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// Replace each string in `value` that `replace` returns a replacement for, however deep: the file
/// paths in native calls, results and events.
pub fn replace_strings(value: &mut Value, replace: &mut impl FnMut(&str) -> Option<String>) {
    match value {
        Value::String(text) => {
            if let Some(replacement) = replace(text) {
                *text = replacement;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| replace_strings(item, replace)),
        Value::Object(fields) => fields.values_mut().for_each(|field| replace_strings(field, replace)),
        _ => {}
    }
}

/// The strings in `value`, however deep.
pub fn strings(value: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut value = value.clone();
    replace_strings(&mut value, &mut |text| {
        found.push(text.to_owned());
        None
    });
    found
}

/// What the dev server sends the phone.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToPhone {
    /// Run a bridge function, such as `Dialog.Toast`, and answer with a [`ToHost::Result`].
    Call { id: u64, function: String, parameters: Value },
    /// Dispatch a `native-event` DOM event in the page.
    PageEvent { event: String, payload: Value },
    /// Something that happened in the app, for LaraNative Dev's inspector.
    Telemetry { entry: Entry },
}

/// Something that happened in the app, as the dev console and LaraNative Dev's inspector show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Increasing, so clients can tell which entries they have.
    pub id: u64,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    #[serde(flatten)]
    pub kind: EntryKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EntryKind {
    /// A request the app handled.
    Request {
        method: String,
        path: String,
        status: u16,
        /// Whole microseconds: some apps' dependencies turn on serde_json's `arbitrary_precision`,
        /// which can't read floats in tagged messages like these.
        duration_us: u64,
        /// Whether Inertia sent it, rather than a full page load.
        inertia: bool,
        /// Where a redirect sent the browser.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<String>,
        /// A built asset, such as a script or stylesheet, rather than a page.
        asset: bool,
        /// Laravel refused it for its CSRF token: a `403` with `X-CSRF-Error: token-mismatch`,
        /// rather than one of the app's own, such as a policy's.
        #[serde(default)]
        csrf: bool,
    },
    /// A native function the app called on the phone.
    NativeCall {
        function: String,
        parameters: Value,
        duration_us: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Something the phone reported, such as a tapped alert button.
    NativeEvent { event: String, payload: Value },
    /// A line from the app's log: warnings and errors, and information from the app itself.
    Log { level: String, target: String, message: String },
    /// A phone connected or left.
    Phone {
        connected: bool,
        device: String,
        #[serde(default)]
        ready: bool,
    },
    /// `laranative dev` building, starting or stopping the app, or the app failing to build.
    Server {
        state: ServerState,
        /// What happened, for people: what changed, how long the start took, or the compiler's
        /// errors.
        message: String,
    },
    /// What a phone's webview printed to its console, an uncaught error, or a failed load.
    Console {
        /// `log`, `info`, `warn`, `error` or `debug`.
        level: String,
        message: String,
        /// Where it came from, as `url:line`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
        /// An error's stack trace.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stack: Option<String>,
        /// The phone or emulator.
        device: String,
    },
}

/// What `laranative dev` is doing with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerState {
    /// Building and starting the app, after a change or at first.
    Building,
    /// The app is answering.
    Running,
    /// The app didn't build or start, or it stopped by itself.
    Failed,
}

/// What the phone sends the dev server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToHost {
    /// Sent once a connection opens.
    Hello {
        platform: String,
        device: String,
        /// The [`VERSION`] the phone speaks: 0 from LaraNative Dev builds older than versions.
        #[serde(default)]
        protocol: u32,
    },
    /// The app's preview has loaded on the phone.
    PreviewReady,
    /// The answer to a [`ToPhone::Call`].
    Result {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<CallError>,
    },
    /// Something that happened on the device.
    Event { event: String, payload: Value },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallError {
    pub code: String,
    pub message: String,
}

/// Where a dev server is, and the token it accepts: what its QR code holds.
///
/// As a web address, which a phone's camera opens in LaraNative Dev, or on laranative.com without
/// it: `https://laranative.com/connect#url=http://preview.test:8000&token=…`. Its details are the
/// fragment, which browsers never send to a server, so laranative.com never sees the token. In
/// the app's own scheme, for opening it directly:
/// `laranative-dev://connect?url=http://preview.test:8000&token=…`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectLink {
    /// The application's URL on the laptop, such as `http://preview.test:8000`.
    pub url: Url,
    pub token: String,
    /// TLS raw public key (SubjectPublicKeyInfo), received out of band in the code.
    server_key: Option<Vec<u8>>,
    entry: Option<String>,
}

/// Whether `token` is safe to carry in connect links and HTTP headers: non-empty, with no
/// whitespace or ASCII/Unicode control characters (`\r`, `\n`, etc.).
fn is_valid_token(token: &str) -> bool {
    !token.is_empty() && !token.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl ConnectLink {
    /// Create a connect link for `url` and `token`.
    ///
    /// # Panics
    ///
    /// Panics if `token` is empty or contains whitespace or control characters.
    pub fn new(url: Url, token: impl Into<String>) -> Self {
        let token = token.into();
        assert!(
            is_valid_token(&token),
            "connect link token must not be empty or contain whitespace or control characters"
        );
        Self { url, token, server_key: None, entry: None }
    }

    /// Bind the connection to the project's TLS identity, including when reached through USB.
    pub fn with_server_key(mut self, spki: &[u8]) -> Self {
        self.server_key = Some(spki.to_vec());
        self
    }

    /// Whether this code carries a key for an encrypted preview.
    pub fn is_secure(&self) -> bool {
        self.url.scheme() == "https" && self.server_key.is_some()
    }

    /// Whether both lead to the same server, wherever they say it is: it proves it has the key each
    /// of them carries.
    pub fn is_same_server(&self, other: &Self) -> bool {
        self.server_key.is_some() && self.server_key == other.server_key
    }

    /// Whether this is a local relay created for a secure link.
    pub fn is_preview_relay(&self) -> bool {
        self.server_key.is_some() && self.url.scheme() == "http" && self.is_over_usb()
    }

    /// The local address the phone's TLS relay listens on. The runtime uses it for absolute
    /// URLs, including file tickets. Keep it stable across reconnects, away from the adb port.
    pub fn preview_url(&self) -> Url {
        use sha2::Digest as _;
        let Some(key) = &self.server_key else { return self.url.clone() };
        let hash = sha2::Sha256::digest(key);
        let mut port = 18000 + u16::from_be_bytes([hash[0], hash[1]]) % 14000;
        if self.url.scheme() == "https" && self.url.port_or_known_default() == Some(port) {
            port += 1;
        }
        Url::parse(&format!("http://127.0.0.1:{port}")).expect("valid loopback URL")
    }

    /// Choose the same-origin route opened after a phone connects.
    ///
    /// # Errors
    ///
    /// An entry must be an absolute path on the dev server.
    pub fn with_entry(mut self, entry: &str) -> Result<Self, String> {
        let target = self.url.join(entry).map_err(|_| "The dev entry isn't a valid route.")?;
        if !entry.starts_with('/') || target.origin() != self.url.origin() {
            return Err("The dev entry must be a path on the dev server.".to_owned());
        }
        self.entry = Some(entry.to_owned());
        Ok(self)
    }

    pub fn entry_url(&self) -> Url {
        self.entry.as_deref().and_then(|entry| self.url.join(entry).ok()).unwrap_or_else(|| self.url.clone())
    }

    /// Read a connect link, as a QR code or a deep link delivers it.
    ///
    /// # Errors
    ///
    /// Returns a message for people when the text isn't a connect link.
    pub fn parse(text: &str) -> Result<Self, String> {
        let link = Url::parse(text.trim()).map_err(|_| format!("`{}` isn't a link", text.trim()))?;
        // Its details: the query, in the app's scheme; the fragment, on the web...
        let details = if link.scheme() == SCHEME {
            link.query().unwrap_or_default()
        } else if link.as_str().split('#').next() == Some(WEB_LINK) {
            link.fragment().unwrap_or_default()
        } else {
            return Err(format!("That's not a dev server code: it should start with `{SCHEME}://` or `{WEB_LINK}`."));
        };
        let pairs: Vec<(String, String)> = url::form_urlencoded::parse(details.as_bytes()).into_owned().collect();

        let query = |name: &str| pairs.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
        let url = query("url").ok_or("The code has no server URL.")?;
        let url = Url::parse(&url).map_err(|_| format!("The server URL `{url}` isn't valid."))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(format!("The server URL `{url}` should be http or https."));
        }
        let token = query("token").filter(|token| !token.is_empty()).ok_or("The code has no token.")?;
        if !is_valid_token(&token) {
            return Err("The code's token isn't valid.".to_owned());
        }

        let mut link = Self::new(url, token);
        if let Some(key) = query("key") {
            if key.len() != 59
                || link.url.scheme() != "https"
                || !link.url.username().is_empty()
                || link.url.password().is_some()
                || link.url.path() != "/"
                || link.url.query().is_some()
                || link.url.fragment().is_some()
            {
                return Err("Invalid secure preview code. Scan the code from laranative dev again.".into());
            }
            link.server_key = Some(URL_SAFE_NO_PAD.decode(key).map_err(|_| "Invalid server key.")?);
        }
        match query("entry") {
            Some(entry) => link.with_entry(&entry),
            None => Ok(link),
        }
    }

    /// The same dev server through the phone's USB connection, on the dev server's port on the
    /// phone's own loopback: `adb reverse` leads an Android phone's there, and on an iPhone
    /// LaraNative Dev waits on it for the computer to connect.
    #[must_use]
    pub fn over_usb(&self) -> Self {
        let mut link = self.clone();
        let port = self.url.port_or_known_default().unwrap_or(80);
        link.url = Url::parse(&format!("{}://127.0.0.1:{port}", self.url.scheme())).expect("a valid URL");
        link
    }

    /// Whether this link reaches the dev server through the phone's USB connection.
    pub fn is_over_usb(&self) -> bool {
        self.url.host() == Some(url::Host::Ipv4(std::net::Ipv4Addr::LOCALHOST))
    }

    /// Where LaraNative Dev's webview opens the app: [`SESSION_PATH`], which gives it the dev
    /// server's session and sends it on to [`entry_url`](Self::entry_url).
    pub fn session_url(&self) -> Url {
        let entry = self.entry_url();
        let to = &entry[url::Position::BeforePath..url::Position::AfterQuery];
        let mut url = self.url.clone();
        url.set_path(SESSION_PATH);
        url.set_fragment(None);
        url.query_pairs_mut().clear().append_pair("token", &self.token).append_pair("to", to);
        url
    }

    /// Where the dev server is, for people: `192.168.1.20:8000`.
    pub fn address(&self) -> String {
        let host = self.url.host_str().unwrap_or_default();
        match self.url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        }
    }

    /// The dev server and its token, as one string that holds neither: SHA-256 of the server's
    /// origin and the token, in hex. LaraNative Dev keeps it for the servers its owner said yes to.
    pub fn fingerprint(&self) -> String {
        use sha2::Digest as _;

        let mut hash = sha2::Sha256::new();
        hash.update(self.url.origin().ascii_serialization().as_bytes());
        hash.update(b"\n");
        hash.update(self.token.as_bytes());
        if let Some(key) = &self.server_key {
            hash.update(b"\n");
            hash.update(key);
        }
        hex(&hash.finalize())
    }

    /// Whether the dev server is on the local network, or this device: a private, link-local or
    /// loopback address, or a `.local` or `localhost` name. Anywhere else is worth a stronger
    /// warning before connecting, as a laptop on the same Wi-Fi is always on one of these.
    pub fn is_on_local_network(&self) -> bool {
        match self.url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => {
                let first = ip.segments()[0];
                ip.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
            }
            Some(url::Host::Domain(name)) => {
                let name = name.trim_end_matches('.').to_ascii_lowercase();
                name == "localhost" || name.ends_with(".localhost") || name.ends_with(".local")
            }
            None => false,
        }
    }

    /// The URL the dev client's WebSocket connects to.
    pub fn socket_url(&self) -> Url {
        let mut socket = self.url.clone();
        if matches!(socket.scheme(), "http" | "https") {
            let scheme = if socket.scheme() == "https" { "wss" } else { "ws" };
            let _ = socket.set_scheme(scheme);
        }
        socket.set_path(PATH);
        socket.query_pairs_mut().clear().append_pair("token", &self.token);
        socket
    }
}

impl ConnectLink {
    /// Its details, for a link's query or fragment: `url=…&token=…&entry=…`.
    fn details(&self) -> String {
        let mut details = url::form_urlencoded::Serializer::new(String::new());
        details.append_pair("url", self.url.as_str().trim_end_matches('/')).append_pair("token", &self.token);
        if let Some(key) = &self.server_key {
            details.append_pair("key", &URL_SAFE_NO_PAD.encode(key));
        }
        if let Some(entry) = &self.entry {
            details.append_pair("entry", entry);
        }
        // `:` and `/` mean nothing in a query or a fragment, so they stay as they are: the QR code
        // is the smaller for it. (Links that escape them read the same.)
        details.finish().replace("%3A", ":").replace("%2F", "/")
    }

    /// The link as a web address, for QR codes a phone's camera reads:
    /// `https://laranative.com/connect#url=…&token=…`. A phone with LaraNative Dev opens it there;
    /// one without opens laranative.com's page, which never sees the details.
    #[must_use]
    pub fn web(&self) -> String {
        format!("{WEB_LINK}#{}", self.details())
    }
}

/// The link in the app's own scheme: `laranative-dev://connect?url=…&token=…`.
impl std::fmt::Display for ConnectLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{SCHEME}://connect?{}", self.details())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dev_directory_is_outside_the_app_and_takes_over_the_old_one() {
        let root = std::env::temp_dir().join(format!("laranative-dev-dir-{}", std::process::id()));
        let (home, app) = (root.join("home"), root.join("projects/my app"));
        // An older version's token, cookies and code, in the app...
        let legacy = app.join(LEGACY_DEV_DIR);
        std::fs::create_dir_all(&legacy).unwrap();
        for (name, text) in
            [(TOKEN_FILE, "kept-token"), (COOKIES_FILE, "{}"), (QR_FILE, "<svg/>"), (".gitignore", "*\n")]
        {
            std::fs::write(legacy.join(name), text).unwrap();
        }

        let dir = dev_dir_in(&home, &app);
        private_dir(&dir).unwrap();
        move_legacy(&app, &dir);
        assert!(dir.starts_with(home.join(".laranative/dev")) && !dir.starts_with(&app), "{}", dir.display());
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("my-app-") && name.len() == "my-app-".len() + 16, "{name}");
        // ...moves, so phones reconnect with the same token, and the rest goes...
        assert_eq!(std::fs::read_to_string(dir.join(TOKEN_FILE)).unwrap(), "kept-token");
        assert_eq!(std::fs::read_to_string(dir.join(COOKIES_FILE)).unwrap(), "{}");
        assert!(!legacy.exists(), "the old folder is gone");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(dir.join(TOKEN_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Another app gets a directory of its own...
        assert_ne!(dev_dir_in(&home, &root.join("projects/other")), dir);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn requests_carry_the_token_as_a_header_or_the_session_cookie() {
        let session = session("secret");
        assert_eq!(session.len(), 64);
        assert!(!session.contains("secret"));
        assert!(has_token("secret", Some("secret"), []));
        assert!(!has_token("secret", Some("secreT"), []));
        let cookie = format!("theme=dark; {SESSION_COOKIE}={session}; other=1");
        assert!(has_token("secret", None, [cookie.as_str()]));
        assert!(has_token("secret", None, ["a=b", cookie.as_str()]));
        // ...not the token itself as the cookie, another token's session, or another cookie's name...
        assert!(!has_token("secret", None, [format!("{SESSION_COOKIE}=secret").as_str()]));
        assert!(!has_token("secret", None, [format!("{SESSION_COOKIE}={}", super::session("other")).as_str()]));
        assert!(!has_token("secret", None, [format!("x{SESSION_COOKIE}={session}").as_str()]));
        assert!(!has_token("secret", None, []));
        assert!(is_token("secret", "secret") && !is_token("secret", "secre") && !is_token("secret", ""));
    }

    #[test]
    fn only_this_computers_names_are_local() {
        for local in ["localhost", "localhost:8000", "127.0.0.1:8000", "[::1]:8000"] {
            assert!(is_local_host(local), "{local}");
        }
        for elsewhere in ["192.168.1.20:8000", "localhost.evil.example:8000", "rebound.example", "localhost:", ""] {
            assert!(!is_local_host(elsewhere), "{elsewhere}");
        }
    }

    #[test]
    fn a_link_names_its_server_and_says_whether_its_on_the_local_network() {
        let link = |url: &str| ConnectLink::new(Url::parse(url).unwrap(), "secret");
        for local in [
            "http://192.168.1.20:8000",
            "http://10.0.2.2:8000",
            "http://172.20.0.5:8000",
            "http://169.254.3.4:8000",
            "http://127.0.0.1:8000",
            "http://my-laptop.local:8000",
            "http://[fd00::1]:8000",
            "http://[fe80::1]:8000",
        ] {
            assert!(link(local).is_on_local_network(), "{local}");
        }
        for elsewhere in ["http://203.0.113.9:8000", "https://evil.example", "http://local.example.com:8000"] {
            assert!(!link(elsewhere).is_on_local_network(), "{elsewhere}");
        }
        assert_eq!(link("http://192.168.1.20:8000").address(), "192.168.1.20:8000");
        assert_eq!(link("https://evil.example").address(), "evil.example");

        // The same server and token are the same fingerprint, whatever the entry; another isn't...
        let first = link("http://192.168.1.20:8000");
        assert_eq!(first.fingerprint(), link("http://192.168.1.20:8000/").with_entry("/notes").unwrap().fingerprint());
        assert_ne!(first.fingerprint(), link("http://192.168.1.21:8000").fingerprint());
        assert_ne!(first.fingerprint(), ConnectLink::new(first.url.clone(), "other").fingerprint());
        assert!(!first.fingerprint().contains("secret"));
    }

    #[test]
    fn the_webview_opens_the_app_through_its_session() {
        let link = ConnectLink::new(Url::parse("http://192.168.1.20:8000").unwrap(), "a&b")
            .with_entry("/?view=native")
            .unwrap();
        let url = link.session_url();
        assert_eq!(url.path(), SESSION_PATH);
        let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        assert_eq!(query, [("token".to_owned(), "a&b".to_owned()), ("to".to_owned(), "/?view=native".to_owned())]);
        let plain = ConnectLink::new(Url::parse("http://192.168.1.20:8000").unwrap(), "t").session_url();
        assert_eq!(plain.query_pairs().find(|(name, _)| name == "to").unwrap().1, "/");
    }

    #[test]
    fn a_link_reaches_the_same_port_over_usb() {
        let link =
            ConnectLink::new(Url::parse("http://192.0.2.10:8123").unwrap(), "secret").with_entry("/places").unwrap();
        let usb = link.over_usb();
        assert!(!link.is_over_usb());
        assert!(usb.is_over_usb());
        assert_eq!(usb.url.as_str(), "http://127.0.0.1:8123/");
        assert_eq!(usb.entry_url().as_str(), "http://127.0.0.1:8123/places");
        assert_eq!(usb.token, "secret");
    }

    #[test]
    fn only_the_token_answers_a_usb_nonce() {
        let proof = usb_proof("secret", "00ff");
        assert_eq!(proof.len(), 64);
        assert!(is_usb_proof("secret", "00ff", &proof));
        assert!(is_usb_proof("secret", "00ff", &format!(" {proof}\n")));
        assert!(!is_usb_proof("secret", "00fe", &proof));
        assert!(!is_usb_proof("other", "00ff", &proof));
        assert!(!is_usb_proof("secret", "00ff", "zz"));
        assert!(!is_usb_proof("secret", "00ff", ""));
    }

    #[test]
    fn a_link_survives_its_round_trip() {
        let link = ConnectLink::new(Url::parse("http://preview.test:8000").unwrap(), "abc123");
        let text = link.to_string();
        assert_eq!(text, "laranative-dev://connect?url=http://preview.test:8000&token=abc123");

        let parsed = ConnectLink::parse(&text).unwrap();
        // ...as a link that escapes its URL, from an older dev server, does...
        let escaped = "laranative-dev://connect?url=http%3A%2F%2Fpreview.test%3A8000&token=abc123";
        assert_eq!(ConnectLink::parse(escaped).unwrap(), parsed);
        assert_eq!(parsed.url.as_str(), "http://preview.test:8000/");
        assert_eq!(parsed.socket_url().as_str(), "ws://preview.test:8000/_native/dev?token=abc123");
    }

    #[test]
    fn the_dev_entry_survives_a_qr_round_trip() {
        let link = super::ConnectLink::new("http://preview.test:8000".parse().unwrap(), "test-token")
            .with_entry("/?view=native")
            .unwrap();
        let restored = super::ConnectLink::parse(&link.to_string()).unwrap();
        assert_eq!(restored.entry_url().as_str(), "http://preview.test:8000/?view=native");
        assert_eq!(restored.socket_url(), link.socket_url());
        assert!(restored.with_entry("//other.example/").is_err());
    }

    #[test]
    fn a_web_link_keeps_its_details_from_the_server() {
        let link = super::ConnectLink::new("http://preview.test:8000".parse().unwrap(), "abc123")
            .with_entry("/?view=native")
            .unwrap();
        let web = link.web();
        assert_eq!(
            web,
            "https://laranative.com/connect#url=http://preview.test:8000&token=abc123&entry=/%3Fview%3Dnative"
        );
        // Everything after the path is the fragment, which a browser keeps to itself...
        let (page, _) = web.split_once('#').unwrap();
        assert_eq!(page, super::WEB_LINK);
        assert_eq!(super::ConnectLink::parse(&web).unwrap(), link);
        assert_eq!(super::ConnectLink::parse(&link.to_string()).unwrap(), link);
    }

    #[test]
    fn other_codes_are_refused_with_a_reason() {
        assert!(ConnectLink::parse("https://example.com").unwrap_err().contains("laranative-dev://"));
        assert!(ConnectLink::parse("laranative-dev://connect?url=http%3A%2F%2Fx").unwrap_err().contains("token"));
        // Only laranative.com's page, and only with its details in the fragment...
        assert!(ConnectLink::parse("https://laranative.com.evil.test/connect#url=http%3A%2F%2Fx&token=t").is_err());
        assert!(ConnectLink::parse("https://laranative.com/connect?url=http%3A%2F%2Fx&token=t").is_err());
        // Tokens with whitespace or control characters (such as CRLF) are refused...
        assert!(ConnectLink::parse("laranative-dev://connect?url=http://x&token=bad%0d%0aX-Evil:%201").is_err());
        assert!(ConnectLink::parse("laranative-dev://connect?url=http://x&token=bad%20token").is_err());
        assert!(ConnectLink::parse("laranative-dev://connect?url=http://x&token=bad%00token").is_err());
    }

    #[test]
    #[should_panic(expected = "whitespace or control")]
    fn new_link_rejects_control_characters_in_token() {
        let _ = ConnectLink::new(Url::parse("http://preview.test:8000").unwrap(), "bad\r\nheader");
    }

    #[test]
    fn socket_url_handles_non_http_schemes_without_panicking() {
        let ftp = ConnectLink::new(Url::parse("ftp://preview.test:21").unwrap(), "abc123");
        assert_eq!(ftp.socket_url().scheme(), "ftp");
        let https = ConnectLink::new(Url::parse("https://preview.test").unwrap(), "abc123");
        assert_eq!(https.socket_url().as_str(), "wss://preview.test/_native/dev?token=abc123");
    }

    #[test]
    fn telemetry_entries_are_flat_json() {
        let entry = Entry {
            id: 3,
            at: 1_700_000_000_000,
            kind: EntryKind::Phone { connected: true, device: "OPPO Reno14 Pro 5G".into(), ready: false },
        };
        let json = serde_json::to_string(&entry).unwrap();
        assert_eq!(
            json,
            r#"{"id":3,"at":1700000000000,"kind":"phone","connected":true,"device":"OPPO Reno14 Pro 5G","ready":false}"#
        );
        assert_eq!(serde_json::from_str::<Entry>(&json).unwrap(), entry);
    }

    #[test]
    fn server_states_are_words() {
        let entry = Entry {
            id: 1,
            at: 2,
            kind: EntryKind::Server { state: ServerState::Failed, message: "error[E0308]".into() },
        };
        let json = serde_json::to_string(&entry).unwrap();
        assert_eq!(json, r#"{"id":1,"at":2,"kind":"server","state":"failed","message":"error[E0308]"}"#);
        assert_eq!(serde_json::from_str::<Entry>(&json).unwrap(), entry);
    }

    #[test]
    fn strings_are_replaced_however_deep() {
        let mut value = serde_json::json!({ "path": "/a.jpg", "files": [{ "path": "/b.jpg" }, 3], "keep": "x" });
        replace_strings(&mut value, &mut |text| text.starts_with('/').then(|| format!("laptop{text}")));
        assert_eq!(
            value,
            serde_json::json!({ "path": "laptop/a.jpg", "files": [{ "path": "laptop/b.jpg" }, 3], "keep": "x" })
        );
        assert_eq!(strings(&value).len(), 3);
    }

    #[test]
    fn messages_are_tagged_json() {
        let call = ToPhone::Call { id: 7, function: "Dialog.Toast".into(), parameters: serde_json::json!({}) };
        assert_eq!(
            serde_json::to_string(&call).unwrap(),
            r#"{"type":"call","id":7,"function":"Dialog.Toast","parameters":{}}"#
        );
    }
}
