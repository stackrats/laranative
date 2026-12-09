//! The phone's tasks, kept in step with the notebook's server once it's signed in
//! (`laranative::account`, `laranative::tables`): on every phone of the user's, offline too.

use std::time::Duration;

use laranative::account::{self, Account};
use laranative::tables;
use laranative::view::{Screen, button, card, empty, field, item, menu_item, prompt, section, submit, text, visit};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::session::Session;

use super::notes::ACCENT;
use crate::models::Task;
use crate::notebook;

/// The server's route the tasks sync with.
const TASKS: &str = "/api/sync/tasks";

/// The account the phone's signed in to: none, signed out, or outside the app, with no secure
/// storage (in a browser, say).
async fn signed_in() -> Option<Account> {
    account::current().await.ok().flatten()
}

pub async fn index(session: Session) -> laravel::Result<Screen> {
    let account = signed_in().await;
    // While it's open, others' changes arrive, and its own go...
    if let Some(account) = &account {
        tables::watch("tasks", account.remote(TASKS), Duration::from_secs(120));
    }

    let mut rows = Vec::new();
    for task in Task::listed().await? {
        let mut row = item(task.title.clone())
            .icon(if task.done { "check-circle" } else { "list" })
            .on(submit(format!("/tasks/{}/done", task.uuid)))
            .swipe([
                menu_item("Delete", submit(format!("/tasks/{}", task.uuid)).method("delete"))
                    .icon("delete")
                    .danger(),
            ]);
        if task.done {
            row = row.detail("Done");
        }
        rows.push(laranative::view::keyed(task.uuid.clone(), row));
    }

    let mut screen = Screen::new("Tasks")
        .accent(ACCENT)
        .refreshable()
        .reload_on(tables::CHANGED)
        .message(session.get::<String>("status").unwrap_or_default())
        .action("person", "Account", visit("/account").sheet())
        .floating(
            "add",
            "New task",
            submit("/tasks").prompt(prompt("New task", "title").placeholder("What to do").button("Add")),
        );
    screen = match &account {
        Some(account) => screen.child(
            text(format!("On every phone signed in as {}.", account.name))
                .caption()
                .muted(),
        ),
        None => screen.child(card::<laranative::view::Node>([
            text("Sign in to the notebook's server to keep your tasks on all your phones.")
                .muted()
                .into(),
            button("Sign in", visit("/account").sheet()).tonal().into(),
        ])),
    };
    Ok(if rows.is_empty() {
        screen.child(empty("Nothing to do").icon("check").message("Tap + to add a task."))
    } else {
        screen.child(section(rows))
    })
}

#[laravel::input]
#[validate(anyone)]
pub struct NewTask {
    #[validate(required, max_length(200))]
    title: String,
}

pub async fn create(Valid(form): Valid<NewTask>) -> laravel::Result<Redirect> {
    create!(Task {
        uuid: laravel::str::uuid().to_string(),
        title: form.title.trim().to_owned(),
        done: false,
    })
    .await?;
    tables::changed("tasks");
    Ok(Redirect::to("/tasks"))
}

#[derive(serde::Deserialize)]
pub struct Uuid {
    uuid: String,
}

/// Done, or to do again.
pub async fn done(Params(Uuid { uuid }): Params<Uuid>) -> laravel::Result<Redirect> {
    if let Some(mut task) = Task::by_uuid(&uuid).await? {
        let done = !task.done;
        update!(task {
            done: done,
            updated_at: laravel::now()
        })
        .await?;
        tables::changed("tasks");
    }
    Ok(Redirect::to("/tasks"))
}

/// Deleted, here and, once it syncs, on the other phones.
pub async fn delete(session: Session, Params(Uuid { uuid }): Params<Uuid>) -> laravel::Result<Redirect> {
    if let Some(mut task) = Task::by_uuid(&uuid).await? {
        session.flash("status", format!("Deleted “{}”", task.title));
        update!(task {
            deleted_at: Some(laravel::now()),
            updated_at: laravel::now()
        })
        .await?;
        tables::changed("tasks");
    }
    Ok(Redirect::to("/tasks"))
}

/// Signing in, or who's signed in, in a sheet.
pub async fn account(session: Session) -> laravel::Result<Screen> {
    let screen = Screen::new("Account")
        .accent(ACCENT)
        .message(session.get::<String>("status").unwrap_or_default());
    if let Some(account) = signed_in().await {
        return Ok(screen
            .child(section([item(account.name.clone())
                .subtitle(account.server.clone())
                .icon("person")]))
            .child(button("Sign out", submit("/account/out")).outlined().full_width()));
    }
    let mut server = field("server")
        .label("Server")
        .placeholder("https://notebook.example.com")
        .url();
    if let Some((address, _)) = notebook::server().await? {
        server = server.value(address);
    }
    Ok(screen
        .child(section([
            server,
            field("email").label("Email").email(),
            field("password").label("Password").password(),
        ]))
        .child(button("Sign in", submit("/account")).full_width()))
}

#[laravel::input]
#[validate(anyone)]
pub struct SignIn {
    #[validate(required, max_length(200))]
    server: String,
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, max_length(1024))]
    password: String,
}

pub async fn sign_in(session: Session, Valid(form): Valid<SignIn>) -> laravel::Result<Redirect> {
    match account::sign_in(&form.server, &form.email, &form.password).await {
        Ok(account) => {
            // The tasks keep in step with it from now on, by themselves...
            tables::keep("tasks", TASKS).await?;
            tables::changed("tasks");
            session.flash("status", format!("Signed in as {}", account.name));
            Ok(Redirect::to("/tasks"))
        }
        Err(error) => {
            session.flash("status", error.to_string());
            Ok(Redirect::to("/account"))
        }
    }
}

/// Signing out: the token's forgotten, here and on the server, and so are this phone's tasks, so
/// whoever signs in next sees none of them. Tasks waiting to go have a last try at the server
/// first.
pub async fn sign_out(session: Session) -> laravel::Result<Redirect> {
    account::sign_out().await?;
    session.flash("status", "Signed out");
    Ok(Redirect::to("/tasks"))
}
