//! Where this phone syncs its notes: the notebook's server, and its key.

use laranative::view::{Screen, button, field, section, submit, text};
use laravel::prelude::*;
use laravel::session::Session;

use super::notes::ACCENT;
use crate::notebook;

pub async fn show(session: Session) -> laravel::Result<Screen> {
    let mut server = field("server")
        .label("Server")
        .placeholder("https://notebook.example.com");
    if let Some((address, _)) = notebook::server().await? {
        server = server.value(address);
    }
    Ok(Screen::new("Settings")
        .accent(ACCENT)
        .message(session.get::<String>("status").unwrap_or_default())
        .child(section([server, field("key").label("Notebook key").secret()]).title("Sync"))
        .child(
            text("The same notebook on every phone that has its server and key. Leave the server empty to keep notes on this phone.")
                .caption()
                .muted(),
        )
        .child(button("Save", submit("/settings")).full_width()))
}

#[laravel::input]
#[validate(anyone)]
pub struct Settings {
    #[validate(max_length(200))]
    server: Option<String>,
    #[validate(max_length(200))]
    key: Option<String>,
}

pub async fn save(session: Session, Valid(form): Valid<Settings>) -> laravel::Result<Redirect> {
    let server = form.server.unwrap_or_default().trim().to_owned();
    let allowed = server.is_empty()
        || server.starts_with("https://")
        || (cfg!(debug_assertions) && server.starts_with("http://"));
    if !allowed {
        session.flash("status", "The server's address starts with https://");
        return Ok(Redirect::to("/settings"));
    }
    notebook::set_server(&server, form.key.as_deref().unwrap_or_default()).await?;
    session.flash(
        "status",
        if server.is_empty() {
            "Notes stay on this phone"
        } else {
            "Syncing with the server"
        },
    );
    Ok(Redirect::to("/"))
}
