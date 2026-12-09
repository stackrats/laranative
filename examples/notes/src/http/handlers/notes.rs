use laranative::NativeEvent;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;

use crate::models::Note;

const CLEAR_ALERT: &str = "clear-notes";

#[laravel::input(fills = Note)]
#[validate(anyone)]
pub struct StoreNote {
    #[validate(required, max_length(500))]
    pub body: String,
}

pub async fn index() -> laravel::Result<Page> {
    let notes = Note::query().latest(Note::created_at).get().await?;

    Ok(inertia::render(
        "Notes",
        props! {
            notes => notes,
            runtime => runtime(),
            device => laranative::device::info().await.ok(),
            battery => laranative::device::battery().await.ok(),
        },
    ))
}

pub async fn store(Valid(form): Valid<StoreNote>) -> laravel::Result<Redirect> {
    create!(Note { ..form }).await?;

    if laranative::is_available() {
        laranative::dialog::toast("Note saved").await?;
    }

    Ok(Redirect::to("/"))
}

pub async fn destroy(note: Note) -> laravel::Result<Redirect> {
    note.delete().await?;

    Ok(Redirect::to("/"))
}

/// Asks before deleting every note. On the web there's no native alert to ask with, so the
/// notes go straight away.
pub async fn clear() -> laravel::Result<Redirect> {
    if !laranative::is_available() {
        Note::query().delete().await?;
        return Ok(Redirect::to("/"));
    }

    laranative::dialog::alert("Delete all notes?", "This can't be undone.")
        .button("Cancel")
        .button("Delete all")
        .id(CLEAR_ALERT)
        .show()
        .await?;

    Ok(Redirect::to("/"))
}

/// The answer to `clear`'s alert arrives later, as a native event.
pub async fn clear_if_confirmed(event: &NativeEvent) -> laravel::Result<()> {
    let confirmed = event.is(laranative::dialog::BUTTON_PRESSED)
        && event.string("id") == Some(CLEAR_ALERT)
        && event.integer("index") == Some(1);

    if confirmed {
        Note::query().delete().await?;
    }

    Ok(())
}

fn runtime() -> String {
    format!(
        "Laravel Rust {} on {}/{}",
        laravel::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}
