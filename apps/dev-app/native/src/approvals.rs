//! The dev servers the owner said yes to, so connecting to one again asks nothing: each is kept as
//! its fingerprint (see [`ConnectLink::fingerprint`]), which holds neither its address nor its
//! token, in LaraNative Dev's own data folder.

use std::path::{Path, PathBuf};

use laranative_dev_protocol::ConnectLink;
use tauri::{AppHandle, Manager, Runtime};

const FILE: &str = "approved-dev-servers";
/// How many are kept: the newest, as a dev server's address changes with the Wi-Fi.
const KEEP: usize = 100;

/// Whether the owner said yes to `link`'s dev server, with its token.
pub(crate) fn has<R: Runtime>(app: &AppHandle<R>, link: &ConnectLink) -> bool {
    file(app).is_some_and(|file| contains(&file, link))
}

/// Remember the owner said yes to `link`'s dev server, with its token.
pub(crate) fn add<R: Runtime>(app: &AppHandle<R>, link: &ConnectLink) {
    if let Some(file) = file(app)
        && let Err(error) = remember(&file, link)
    {
        tracing::warn!(%error, "keeping the dev server LaraNative Dev may connect to failed");
    }
}

fn file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|dir| dir.join(FILE))
}

fn contains(file: &Path, link: &ConnectLink) -> bool {
    let fingerprint = link.fingerprint();
    std::fs::read_to_string(file).is_ok_and(|kept| kept.lines().any(|line| line.trim() == fingerprint))
}

fn remember(file: &Path, link: &ConnectLink) -> std::io::Result<()> {
    let fingerprint = link.fingerprint();
    let kept = std::fs::read_to_string(file).unwrap_or_default();
    let mut lines: Vec<&str> =
        kept.lines().map(str::trim).filter(|line| !line.is_empty() && *line != fingerprint).collect();
    lines.push(&fingerprint);
    let start = lines.len().saturating_sub(KEEP);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, lines[start..].join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(url: &str, token: &str) -> ConnectLink {
        ConnectLink::new(url.parse().unwrap(), token)
    }

    #[test]
    fn a_dev_server_said_yes_to_is_remembered_with_its_token() {
        let dir = std::env::temp_dir().join(format!("laranative-dev-approvals-{}", std::process::id()));
        let file = dir.join(FILE);
        let laptop = link("http://192.168.1.20:8000", "secret");
        assert!(!contains(&file, &laptop));

        remember(&file, &laptop).unwrap();
        assert!(contains(&file, &laptop));
        // ...whatever page it opens, but not with another token, or at another address...
        assert!(contains(&file, &laptop.clone().with_entry("/notes").unwrap()));
        assert!(!contains(&file, &link("http://192.168.1.20:8000", "guessed")));
        assert!(!contains(&file, &link("http://203.0.113.9:8000", "secret")));
        // ...and it holds neither.
        let kept = std::fs::read_to_string(&file).unwrap();
        assert!(!kept.contains("secret") && !kept.contains("192.168"), "{kept}");

        // Saying yes again keeps one line, and only the newest are kept...
        remember(&file, &laptop).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1);
        for port in 0..KEEP {
            remember(&file, &link(&format!("http://192.168.1.20:{}", 9000 + port), "secret")).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), KEEP);
        assert!(!contains(&file, &laptop));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
