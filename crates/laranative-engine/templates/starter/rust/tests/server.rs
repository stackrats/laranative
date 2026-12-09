//! The server's side: phones signing in, each for a token of its own, and keeping their user's
//! tasks in step through it, as two phones' requests show.

use app::models::User;
use laranative::tables;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A user to sign in as, with the password `password`.
async fn user(email: &str) -> laravel::Result<User> {
    create!(User::factory() { email: email, password: "password" }).await
}

/// Sign in as `email` from the phone called `device`, as the phone does: its token.
async fn sign_in(app: &Application, email: &str, device: &str) -> String {
    let signed_in = app
        .post("/api/laranative/tokens")
        .json(json!({ "email": email, "password": "password", "device": device }))
        .await;
    signed_in.assert_ok();
    signed_in.json()["token"].as_str().expect("a token").to_owned()
}

/// A phone's sync of its tasks, as `token`'s user: what it changed since `cursor`, and what the
/// server sends back.
async fn sync(app: &Application, token: &str, cursor: i64, rows: Value) -> Value {
    let synced = app
        .post("/api/sync/tasks")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "cursor": cursor, "rows": rows }))
        .await;
    synced.assert_ok();
    synced.json()
}

#[laravel::test]
async fn a_phone_signs_in_for_a_token_of_its_own(app: Application) -> laravel::Result<()> {
    user("ada@example.com").await?;

    // A wrong password, or someone who isn't a user, gets nothing...
    app.post("/api/laranative/tokens")
        .json(json!({ "email": "ada@example.com", "password": "guess", "device": "Pixel 9" }))
        .await
        .assert_unauthorized()
        .assert_see("The email or password is wrong.");
    app.post("/api/laranative/tokens")
        .json(json!({ "email": "nobody@example.com", "password": "password" }))
        .await
        .assert_unauthorized();

    // ...and the right one, a token, which the routes behind it take, and nothing else.
    let token = sign_in(&app, "ada@example.com", "Pixel 9").await;
    assert_eq!(token.len(), 40);
    app.post("/api/sync/tasks")
        .json(json!({ "cursor": 0, "rows": [] }))
        .await
        .assert_unauthorized();
    app.post("/api/sync/tasks")
        .header("authorization", "Bearer not-a-token")
        .json(json!({ "cursor": 0, "rows": [] }))
        .await
        .assert_unauthorized();
    assert_eq!(sync(&app, &token, 0, json!([])).await["rows"], json!([]));

    // Signing out forgets it: the phone's token is no use to anyone.
    app.delete("/api/laranative/tokens")
        .header("authorization", format!("Bearer {token}"))
        .await
        .assert_ok();
    app.post("/api/sync/tasks")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "cursor": 0, "rows": [] }))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn two_phones_keep_their_users_tasks_in_step(app: Application) -> laravel::Result<()> {
    user("ada@example.com").await?;
    user("grace@example.com").await?;
    let phone = sign_in(&app, "ada@example.com", "Pixel 9").await;
    let tablet = sign_in(&app, "ada@example.com", "iPad").await;
    let graces = sign_in(&app, "grace@example.com", "Pixel 8").await;

    // Ada adds a task on her phone, which the server keeps as hers...
    let task = json!({
        "uuid": "t-1", "title": "Buy milk", "done": false,
        "created_at": "2026-12-08T09:00:00Z", "updated_at": "2026-12-08T09:00:00Z",
    });
    let sent = sync(&app, &phone, 0, json!([task])).await;
    let phones_cursor = sent["cursor"].as_i64().unwrap();

    // ...and her tablet gets it.
    let got = sync(&app, &tablet, 0, json!([])).await;
    assert_eq!(got["rows"].as_array().map(Vec::len), Some(1), "{got}");
    assert_eq!(got["rows"][0]["title"], "Buy milk");
    let tablets_cursor = got["cursor"].as_i64().unwrap();

    // The tablet ticks it done, and the phone gets that, from where it was up to...
    let done = json!([{ "uuid": "t-1", "title": "Buy milk", "done": true, "updated_at": "2026-12-08T10:00:00Z" }]);
    sync(&app, &tablet, tablets_cursor, done).await;
    let got = sync(&app, &phone, phones_cursor, json!([])).await;
    // (Done: a boolean, from Postgres; 1, from MySQL and SQLite, which keep booleans as numbers.)
    let done = &got["rows"][0]["done"];
    assert!(*done == json!(true) || *done == json!(1), "{got}");

    // ...then deletes it, and the phone hears that too.
    let deleted = json!([{
        "uuid": "t-1", "title": "Buy milk", "done": true,
        "updated_at": "2026-12-08T11:00:00Z", "deleted_at": "2026-12-08T11:00:00Z",
    }]);
    sync(&app, &tablet, tablets_cursor, deleted).await;
    let got = sync(&app, &phone, phones_cursor, json!([])).await;
    assert!(got["rows"][0]["deleted_at"].is_string(), "{got}");

    // An older edit changes nothing, and Grace neither gets Ada's tasks nor can change them.
    let older = json!([{ "uuid": "t-1", "title": "Buy bread", "done": false, "updated_at": "2026-12-08T08:00:00Z" }]);
    sync(&app, &phone, 0, older).await;
    let theirs = json!([{ "uuid": "t-1", "title": "Mine now", "done": false, "updated_at": "2027-01-01T00:00:00Z" }]);
    assert_eq!(sync(&app, &graces, 0, theirs).await["rows"], json!([]));
    let title: Option<String> = laravel::db::table("tasks")
        .filter(laravel::db::col("uuid").eq("t-1"))
        .value("title")
        .await?;
    assert_eq!(title.as_deref(), Some("Buy milk"));

    // A phone that's synced gets only what's changed since.
    let later = sync(&app, &phone, tables::version() + 60_000, json!([])).await;
    assert_eq!(later["rows"], json!([]));

    // The tasks' screens are the server's routes too, which show a visitor none of the users'
    // tasks, nor let them be ticked.
    let screen = app.get("/").await;
    screen.assert_ok();
    assert!(!screen.text().contains("Buy milk"), "{}", screen.text());
    app.post("/tasks/t-1/done").await;
    let deleted: Option<String> = laravel::db::table("tasks")
        .filter(laravel::db::col("uuid").eq("t-1"))
        .value("deleted_at")
        .await?;
    assert!(deleted.is_some(), "still as the tablet left it");
    Ok(())
}

#[cfg(feature = "server")]
#[laravel::test]
async fn a_signed_in_phone_shares_its_push_token_until_it_signs_out(app: Application) -> laravel::Result<()> {
    use laranative::push::server::{Device, Platform, devices};

    let ada = user("ada@example.com").await?;
    let token = sign_in(&app, "ada@example.com", "Pixel 9").await;
    app.post("/api/laranative/push-tokens")
        .json(json!({ "token": "fcm-1", "platform": "android" }))
        .await
        .assert_unauthorized();
    app.post("/api/laranative/push-tokens")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "token": "fcm-1", "platform": "android" }))
        .await
        .assert_no_content();
    assert_eq!(
        devices(ada.id).await?,
        [Device {
            platform: Platform::Android,
            token: "fcm-1".into()
        }]
    );

    // Signing out forgets it with the phone's token, so the phone's sent nothing more of Ada's.
    app.delete("/api/laranative/tokens")
        .header("authorization", format!("Bearer {token}"))
        .await
        .assert_ok();
    assert_eq!(devices(ada.id).await?, Vec::<Device>::new());
    Ok(())
}
