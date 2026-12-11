//! Chrome's DevTools, served from the dev console's own address.
//!
//! A webview names the DevTools that match its version, hosted by Google. Opened from there,
//! they can't connect back to this computer: Chrome blocks public sites from reaching `localhost`
//! (its Local Network Access checks). So the console serves them itself, fetched once per version
//! and kept in `~/.laranative/devtools/`.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bytes::Bytes;
use http::StatusCode;

const UPSTREAM: &str = "https://chrome-devtools-frontend.appspot.com/serve_rev/";
/// Where the console serves them: `/_laranative/devtools/@<revision>/inspector.html`.
pub(crate) const PATH: &str = "/_laranative/devtools";
/// The largest DevTools file the proxy buffers from upstream.
const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
static NEXT_PARTIAL: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Frontend {
    cache: Option<PathBuf>,
    client: OnceLock<Option<reqwest::Client>>,
}

impl Frontend {
    pub(crate) fn new() -> Self {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
        Self { cache: home.map(|home| home.join(".laranative/devtools")), client: OnceLock::new() }
    }

    /// The file at `path`, such as `@49ec…/inspector.html`, and its content type.
    pub(crate) async fn file(&self, path: &str) -> Result<(&'static str, Bytes), StatusCode> {
        let (revision, file) = path.split_once('/').ok_or(StatusCode::NOT_FOUND)?;
        if !is_revision(revision) || !is_safe(file) {
            return Err(StatusCode::NOT_FOUND);
        }
        let content_type = content_type(file);

        let cached = self.cache.as_ref().map(|cache| cache.join(revision).join(file));
        if let Some(cached) = &cached
            && let Ok(bytes) = tokio::fs::read(cached).await
        {
            return Ok((content_type, Bytes::from(bytes)));
        }

        let client = self.client.get_or_init(client).as_ref().ok_or(StatusCode::BAD_GATEWAY)?;
        let mut response =
            client.get(format!("{UPSTREAM}{revision}/{file}")).send().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
        if !response.status().is_success() {
            return Err(StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY));
        }
        if response.content_length().is_some_and(|length| length > MAX_FILE_BYTES as u64) {
            return Err(StatusCode::BAD_GATEWAY);
        }
        let mut collected = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| StatusCode::BAD_GATEWAY)? {
            if collected.len().saturating_add(chunk.len()) > MAX_FILE_BYTES {
                return Err(StatusCode::BAD_GATEWAY);
            }
            collected.extend_from_slice(&chunk);
        }
        let bytes = Bytes::from(collected);

        if let Some(cached) = cached {
            keep(&cached, &bytes).await;
        }
        Ok((content_type, bytes))
    }
}

/// The local address of the DevTools a webview names, from its `devtoolsFrontendUrl`.
pub(crate) fn local_url(frontend: &str) -> Option<String> {
    let rest = frontend.strip_prefix(UPSTREAM)?;
    let revision = rest.split('/').next()?;
    is_revision(revision).then(|| format!("{PATH}/{revision}/inspector.html"))
}

fn client() -> Option<reqwest::Client> {
    // The same TLS as Laravel's own client; installing it twice changes nothing...
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent("laranative-dev")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .ok()
}

/// Write a fetched file where the next request finds it, without ever leaving half of one.
async fn keep(path: &std::path::Path, bytes: &[u8]) {
    let (Some(parent), Some(file_name)) = (path.parent(), path.file_name()) else { return };
    if tokio::fs::create_dir_all(parent).await.is_err() {
        return;
    }
    let unique = NEXT_PARTIAL.fetch_add(1, Ordering::Relaxed);
    let mut partial_name = file_name.to_os_string();
    partial_name.push(format!(".partial-{}-{unique}", std::process::id()));
    let partial = parent.join(partial_name);
    if tokio::fs::write(&partial, bytes).await.is_err() || tokio::fs::rename(&partial, path).await.is_err() {
        let _ = tokio::fs::remove_file(&partial).await;
    }
}

/// `@` and a commit hash: only DevTools' own versions are fetched.
fn is_revision(revision: &str) -> bool {
    revision.strip_prefix('@').is_some_and(|hash| !hash.is_empty() && hash.chars().all(|c| c.is_ascii_hexdigit()))
}

/// A plain relative path, which can't climb out of the revision's folder.
fn is_safe(file: &str) -> bool {
    !file.is_empty()
        && file.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
        && file.chars().all(|c| c.is_ascii_alphanumeric() || "-_./@+~".contains(c))
}

fn content_type(file: &str) -> &'static str {
    match file.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "avif" => "image/avif",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webviews_devtools_are_served_from_here() {
        let hosted = "https://chrome-devtools-frontend.appspot.com/serve_rev/@49ec12cc/inspector.html";
        assert_eq!(local_url(hosted).as_deref(), Some("/_laranative/devtools/@49ec12cc/inspector.html"));
        assert_eq!(local_url("https://example.com/serve_rev/@49ec/inspector.html"), None);
    }

    #[test]
    fn only_devtools_files_are_fetched() {
        assert!(is_revision("@49ec12cc413ffec7"));
        assert!(!is_revision("49ec") && !is_revision("@") && !is_revision("@../x"));
        assert!(is_safe("entrypoints/inspector/inspector.js"));
        assert!(!is_safe("../secrets") && !is_safe("a//b") && !is_safe("a?b=c") && !is_safe(""));
    }
}
