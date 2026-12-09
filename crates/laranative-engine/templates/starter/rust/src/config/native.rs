//! The app's server, which phones sign in to and sync their tasks with.

use laravel::config::Section;

/// `NATIVE_SERVER_URL` in `.env`: where the app is deployed, such as `https://example.com`.
#[derive(Debug, Clone, Section)]
pub struct NativeServer {
    #[env("NATIVE_SERVER_URL")]
    pub url: Option<String>,
}

/// The server's address, as this phone reaches it. The phone has no `.env` of its own: LaraNative
/// builds `.env`'s `NATIVE_*` settings into the phone app, this one among them.
pub fn server_url() -> Option<String> {
    let url = laravel::config()
        .section::<NativeServer>()
        .url
        .clone()
        .map(|url| url.trim().trim_end_matches('/').to_owned())
        .filter(|url| !url.is_empty())?;
    Some(if cfg!(target_os = "android") {
        from_the_emulator(&url)
    } else {
        url
    })
}

/// On Android, `localhost` is the phone itself: the emulator reaches the computer it runs on at
/// 10.0.2.2. (A phone reaches it at its address on the network, which `NATIVE_SERVER_URL` says.)
pub fn from_the_emulator(url: &str) -> String {
    for host in ["http://localhost", "http://127.0.0.1"] {
        if let Some(rest) = url.strip_prefix(host)
            && (rest.is_empty() || rest.starts_with([':', '/']))
        {
            return format!("http://10.0.2.2{rest}");
        }
    }
    url.to_owned()
}
