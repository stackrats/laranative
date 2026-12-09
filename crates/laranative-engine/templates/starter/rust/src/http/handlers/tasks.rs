//! The Tasks tab: the phone's tasks, kept in its own SQLite, offline too, and once it's signed in
//! to the app's server, in step with it (`laranative::tables`), on every phone of the user's.

use std::time::Duration;

use laranative::account;
use laranative::tables;
use laranative::view::{Screen, screen};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::view::data;

use crate::models::Task;

/// The server's route the tasks sync with (`routes/api.rs`).
pub const SYNC: &str = "/api/sync/tasks";

pub async fn index() -> laravel::Result<Screen> {
    // The account the phone's signed in to: none, or none to be had outside the app (in a browser,
    // say, with no secure storage)...
    let account = account::current().await.ok().flatten();
    // ...and while the tasks are open, others' changes arrive, and the phone's go.
    if let Some(account) = &account {
        tables::watch("tasks", account.remote(SYNC), Duration::from_secs(120));
    }
    screen(
        "tasks",
        data! {
            tasks => Task::listed().await?,
            signed_in_as => account.map(|account| account.name),
        },
    )
}

#[laravel::input]
#[validate(anyone)]
pub struct NewTask {
    #[validate(required, max_length(200))]
    title: String,
}

pub async fn store(Valid(form): Valid<NewTask>) -> laravel::Result<Redirect> {
    create!(Task {
        uuid: laravel::str::uuid().to_string(),
        title: form.title.trim().to_owned(),
        done: false,
    })
    .await?;
    // It syncs now, if the phone's signed in and online, and otherwise once it is.
    tables::changed("tasks");
    Ok(Redirect::to("/"))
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
    Ok(Redirect::to("/"))
}

/// Deleted, here and, once it syncs, on the other phones: it's marked deleted, rather than gone,
/// so the delete can reach them.
pub async fn destroy(session: Session, Params(Uuid { uuid }): Params<Uuid>) -> laravel::Result<Redirect> {
    if let Some(mut task) = Task::by_uuid(&uuid).await? {
        session.flash("status", format!("Deleted “{}”", task.title));
        update!(task {
            deleted_at: Some(laravel::now()),
            updated_at: laravel::now()
        })
        .await?;
        tables::changed("tasks");
    }
    Ok(Redirect::to("/"))
}
