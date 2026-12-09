//! The notebook from the command line, as another phone: for trying it with someone else's edits,
//! and the walk-throughs.

use laranative::sync;
use laravel::console::{Console, command};
use serde_json::{Value, json};

use crate::notebook;

/// Add a line to a note, as another phone would: it syncs with the server first and after.
#[command("note:append")]
async fn append(
    /// The note's id.
    id: String,
    /// The line to add.
    text: String,
    /// The notebook's server, such as http://127.0.0.1:8001.
    #[arg(long)]
    server: String,
    /// The notebook's key there.
    #[arg(long)]
    key: String,
    console: &mut Console,
) -> laravel::Result<()> {
    notebook::set_server(&server, &key).await?;
    let name = notebook::document(&id);
    let remote = notebook::remote(&id)
        .await?
        .ok_or_else(|| laravel::Error::msg("no server"))?;
    sync::sync(&name, &remote).await?;
    let mut note = sync::open(&name).await?;
    let mut delta = note.rich_text("body");
    if let Value::Array(ops) = &mut delta {
        ops.push(json!({ "insert": text }));
        ops.push(json!({ "insert": "\n" }));
    }
    note.edit_rich_text("body", &delta).await?;
    sync::sync(&name, &remote).await?;
    console.line(sync::open(&name).await?.text("body"));
    Ok(())
}

/// Print a note's text, as this app has it.
#[command("note:read")]
async fn read(
    /// The note's id.
    id: String,
    console: &mut Console,
) -> laravel::Result<()> {
    console.line(sync::open(notebook::document(&id)).await?.text("body"));
    Ok(())
}

/// Print the ids of the notes this app has.
#[command("note:list")]
async fn list(console: &mut Console) -> laravel::Result<()> {
    for name in sync::documents(notebook::PREFIX).await? {
        console.line(name.trim_start_matches(notebook::PREFIX));
    }
    Ok(())
}
