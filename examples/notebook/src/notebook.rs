//! The notebook: each note a synced document, `notes/{id}`, its rich text in `body`, and the
//! server this phone syncs them with, which its settings say.

use std::collections::BTreeSet;
use std::time::Duration;

use laranative::sync::{self, Remote};
use laravel::http::client;
use laravel::time::ToSpan;

/// Notes' documents' names start with this.
pub const PREFIX: &str = "notes/";

/// The settings' keys: the server's address, and the notebook's key there.
const SERVER: &str = "notebook.server";
const KEY: &str = "notebook.key";

/// How long an open note keeps syncing, after it last loaded or saved.
pub const WATCH: Duration = Duration::from_secs(120);

/// A note's document.
pub fn document(id: &str) -> String {
    format!("{PREFIX}{id}")
}

/// Whether `id` is a note's: letters, digits and dashes, as the app makes them.
pub fn is_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// A note's title: its first line that says something.
pub fn title(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Untitled")
        .chars()
        .take(80)
        .collect()
}

/// The server this phone syncs with, and the notebook's key there.
pub async fn server() -> laravel::Result<Option<(String, String)>> {
    let server: Option<String> = laravel::cache::get(SERVER).await?;
    let key: Option<String> = laravel::cache::get(KEY).await?;
    Ok(server.filter(|server| !server.is_empty()).zip(key))
}

/// Sync with `server`, with `key`: or with none, for notes that stay on this phone.
pub async fn set_server(server: &str, key: &str) -> laravel::Result<()> {
    if server.is_empty() {
        laravel::cache::forget(SERVER).await?;
        laravel::cache::forget(KEY).await?;
        return Ok(());
    }
    // The settings are this phone's for good: ten years is as good...
    laravel::cache::put(SERVER, server.trim_end_matches('/'), 3650.days()).await?;
    laravel::cache::put(KEY, key, 3650.days()).await
}

/// Where the note `id` syncs, if this phone syncs.
pub async fn remote(id: &str) -> laravel::Result<Option<Remote>> {
    Ok(server()
        .await?
        .map(|(server, key)| Remote::new(format!("{server}/api/sync/{}", document(id))).bearer(key)))
}

/// Bring this phone's notes in step with the server: its own, and the others' it hasn't got yet.
/// How many changed.
pub async fn sync_all() -> laravel::Result<usize> {
    let Some((server, key)) = server().await? else {
        return Ok(0);
    };
    let response = client::get(format!("{server}/api/notes"))
        .header("authorization", format!("Bearer {key}"))
        .timeout(Duration::from_secs(10))
        .await?;
    if !response.successful() {
        return Err(laravel::Error::msg(format!(
            "the notebook's server answered HTTP {}",
            response.status()
        )));
    }
    let theirs: Vec<String> = response.json()?;
    let mut names: BTreeSet<String> = sync::documents(PREFIX).await?.into_iter().collect();
    names.extend(theirs.iter().filter(|id| is_id(id)).map(|id| document(id)));

    let mut changed = 0;
    for name in names {
        let id = name.trim_start_matches(PREFIX);
        if let Some(remote) = remote(id).await?
            && sync::sync(&name, &remote).await?
        {
            changed += 1;
        }
    }
    Ok(changed)
}
