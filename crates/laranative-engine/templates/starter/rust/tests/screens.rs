//! The phone's screens, its tabs: Tasks, kept in the phone's SQLite and waiting to sync, and
//! Account, for signing in. (Here there's no phone, so no secure storage: nobody's signed in.)

use app::models::Task;
use laranative::tables;
use laranative::testing::AssertScreen;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

/// The app, with its server at `https://server.test`.
fn with_a_server() -> Application {
    app::testing::configure()
        .with_env("NATIVE_SERVER_URL", "https://server.test/")
        .create()
}

#[laravel::test]
async fn the_tasks_tab_starts_empty_with_the_tab_bar(app: Application) {
    let shown = app.get("/").await;
    shown.assert_screen(|screen| {
        screen
            .title("Tasks")
            .sees("Nothing to do")
            .taps("Tasks", "/")
            .taps("Account", "/account")
            .taps("Sign in", "/account");
    });

    // A task's added in words, with the + button, and the screen shows the server's changes as
    // they arrive...
    let screen = shown.json();
    assert_eq!(screen["floating"]["on"]["prompt"]["name"], "title");
    assert!(
        screen["reload_on"]
            .as_array()
            .is_some_and(|events| events.contains(&json!(tables::CHANGED))),
        "{screen}"
    );
}

#[laravel::test]
async fn tasks_are_added_done_and_deleted_waiting_to_sync(app: Application) -> laravel::Result<()> {
    app.post("/tasks")
        .json(json!({ "title": "  Buy milk " }))
        .await
        .assert_redirect_to("/");
    app.post("/tasks")
        .json(json!({ "title": "Call Ada" }))
        .await
        .assert_redirect_to("/");
    app.post("/tasks")
        .json(json!({ "title": "" }))
        .await
        .assert_invalid(&["title"]);
    assert!(tables::is_waiting("tasks").await?);

    let milk = Task::query().filter(Task::title.eq("Buy milk")).first().await?.unwrap();
    let ada = Task::query().filter(Task::title.eq("Call Ada")).first().await?.unwrap();
    app.post(format!("/tasks/{}/done", milk.uuid))
        .json(json!({}))
        .await
        .assert_redirect_to("/");
    let deleted = app.delete(format!("/tasks/{}", ada.uuid)).json(json!({})).await;
    deleted.assert_redirect_to("/");

    app.get("/").with_cookies_from(&deleted).await.assert_screen(|screen| {
        screen
            .sees("Buy milk")
            .sees("Done")
            .count("item", 1)
            .message("Deleted “Call Ada”");
    });
    // Deleted, it's marked so, for the delete to reach the other phones.
    assert!(Task::by_uuid(&ada.uuid).await?.unwrap().deleted_at.is_some());
    assert!(Task::by_uuid(&milk.uuid).await?.unwrap().done);
    Ok(())
}

#[laravel::test(app = with_a_server)]
async fn the_account_tab_asks_for_an_email_and_password(app: Application) {
    app.get("/account").await.assert_screen(|screen| {
        screen
            .title("Account")
            .sees("Sign in to https://server.test to keep your tasks on all your phones.")
            .count("field", 2)
            .taps("Sign in", "/account")
            .taps("Tasks", "/");
    });

    // The phone sends JSON, and gets each field's error back, to show under it...
    app.post("/account")
        .json(json!({ "email": "not an email", "password": "" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["email", "password"]);

    // ...and a form sent from a page comes back to the screen with them, and what was typed.
    let sent = app.post("/account").form([("email", "ada@example.com")]).await;
    sent.assert_invalid(&["password"]);
    app.get("/account")
        .with_cookies_from(&sent)
        .await
        .assert_screen(|screen| {
            screen
                .value("email", "ada@example.com")
                .error("password", "The password field is required.");
        });
}

#[laravel::test(app = with_a_server)]
async fn the_servers_no_is_shown_under_the_email(app: Application) {
    let _server = client::fake()
        .with(
            "server.test/api/laranative/tokens",
            client::response()
                .status(401)
                .json(json!({ "message": "The email or password is wrong." })),
        )
        .prevent_stray_requests();

    app.post("/account")
        .json(json!({ "email": "ada@example.com", "password": "guess" }))
        .await
        .assert_invalid_messages(&[("email", "The email or password is wrong.")]);
}
