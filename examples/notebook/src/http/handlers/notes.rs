//! The notebook on the phone: its notes, each a rich text document that several people edit,
//! offline too. Native screens, drawn by Compose and SwiftUI.

use laranative::sync;
use laranative::view::{Screen, card, empty, item, rich_text, section, submit, text, visit};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::time::ToSpan;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::notebook;

/// How long a save waits for its edit to reach the server before the note shows again.
const SYNC_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// The notebook's colour: ink blue.
pub const ACCENT: &str = "#2563eb";

#[derive(Deserialize)]
pub struct Id {
    id: String,
}

/// The notes on this phone, newest edit last synced first. Loading it syncs them with the server,
/// at most every ten seconds: pull to refresh, and others' new notes arrive.
pub async fn index(session: Session) -> laravel::Result<Screen> {
    let server = notebook::server().await?;
    let mut status = session.get::<String>("status").unwrap_or_default();
    if server.is_some()
        && laravel::cache::add("notebook.syncing", true, 10.seconds()).await?
        && let Err(error) = notebook::sync_all().await
    {
        status = format!("Not synced: {error}");
    }

    let mut notes = Vec::new();
    for name in sync::documents(notebook::PREFIX).await? {
        let note = sync::open(&name).await?;
        let id = name.trim_start_matches(notebook::PREFIX).to_owned();
        let mut row = item(notebook::title(&note.text("body")))
            .icon("note")
            .on(visit(format!("/notes/{id}")));
        if sync::is_waiting(&name).await? {
            row = row.subtitle("Waiting to sync");
        }
        notes.push(row);
    }

    let mut screen = Screen::new("Notebook")
        .accent(ACCENT)
        .refreshable()
        .reload_on(sync::CHANGED)
        .message(status)
        .action("add", "New note", submit("/notes"))
        .action("check", "Tasks", visit("/tasks"))
        .action("settings", "Settings", visit("/settings"));
    if server.is_none() {
        screen = screen.child(card([text(
            "Notes stay on this phone. Add your notebook's server in Settings to edit them with others.",
        )
        .muted()]));
    }
    Ok(if notes.is_empty() {
        screen.child(empty("No notes yet").icon("note").message("Tap + to start one."))
    } else {
        screen.child(section(notes))
    })
}

/// A new note, with a heading to write its title in.
pub async fn create() -> laravel::Result<Redirect> {
    let id = laravel::str::uuid().to_string();
    let mut note = sync::open(notebook::document(&id)).await?;
    note.edit_rich_text("body", &json!([{ "insert": "\n", "attributes": { "header": 1 } }]))
        .await?;
    Ok(Redirect::to(format!("/notes/{id}")))
}

/// A note, to read and edit: it saves itself as you type, and others' edits arrive as they're
/// made, while it's open and the server's in reach.
pub async fn show(Params(Id { id }): Params<Id>, session: Session) -> laravel::Result<Response> {
    if !notebook::is_id(&id) {
        return Ok(laravel::abort(404).into_response());
    }
    let name = notebook::document(&id);
    let note = sync::open(&name).await?;
    let remote = notebook::remote(&id).await?;
    if let Some(remote) = &remote {
        sync::watch(&name, remote.clone(), notebook::WATCH);
    }
    let state = if remote.is_none() {
        "Saved on this phone"
    } else if sync::is_waiting(&name).await? {
        "Saved on this phone: it syncs once the server's in reach"
    } else {
        "Synced"
    };
    Ok(Screen::new(notebook::title(&note.text("body")))
        .accent(ACCENT)
        .reload_on(sync::CHANGED)
        .message(session.get::<String>("status").unwrap_or_default())
        .child(
            rich_text("body")
                .value(note.rich_text("body"))
                .placeholder("Start writing…")
                .save(submit(format!("/notes/{id}")).method("PUT")),
        )
        .child(text(state).caption().muted())
        .into_response())
}

/// What the editor sends: its delta, as JSON text.
#[laravel::input]
#[validate(anyone)]
pub struct Save {
    #[validate(required, max_length(2_000_000))]
    body: String,
}

/// What the editor sent, kept as the least edit that makes the note say it, and sent to the
/// server straight away when it's in reach.
pub async fn save(Params(Id { id }): Params<Id>, Valid(form): Valid<Save>) -> laravel::Result<Response> {
    let delta = serde_json::from_str::<Value>(&form.body).ok().filter(Value::is_array);
    let (true, Some(delta)) = (notebook::is_id(&id), delta) else {
        return Ok(laravel::abort(422).into_response());
    };
    let name = notebook::document(&id);
    let mut note = sync::open(&name).await?;
    if note.edit_rich_text("body", &delta).await?
        && let Some(remote) = notebook::remote(&id).await?
    {
        sync::watch(&name, remote.clone(), notebook::WATCH);
        let syncing = laravel::task::spawn(async move {
            // Offline: it waits on this phone, and the watch, or the next sync, sends it...
            let _ = sync::sync(&name, &remote).await;
        });
        // A moment for it to arrive, so the note says it's synced; longer, it carries on alone...
        let _ = tokio::time::timeout(SYNC_WAIT, syncing).await;
    }
    Ok(Redirect::to(format!("/notes/{id}")).into_response())
}
