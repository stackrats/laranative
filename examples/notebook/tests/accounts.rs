//! Phones signing in to the notebook's server, each for a token of its own, and the tasks they keep
//! in step with it: the server's MySQL (here, SQLite) is the data, and each phone has its user's.

use std::sync::{Arc, Mutex};

use app::models::User;
use laranative::tables;
use laranative::testing::AssertScreen;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A user to sign in as, with the password `password`.
async fn user(email: &str) -> laravel::Result<User> {
    create!(User::factory() { email: email, password: "password" }).await
}

/// Sign in as `email`, as a phone does: its token.
async fn sign_in(app: &Application, email: &str) -> String {
    let signed_in = app
        .post("/api/laranative/tokens")
        .json(json!({ "email": email, "password": "password", "device": "Pixel 9" }))
        .await;
    signed_in.assert_ok();
    let answer: Value = serde_json::from_str(&signed_in.text()).unwrap();
    answer["token"].as_str().expect("a token").to_owned()
}

/// A phone's sync of its tasks, as `token`'s user.
async fn sync(app: &Application, token: &str, cursor: i64, rows: Value) -> Value {
    let synced = app
        .post("/api/sync/tasks")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "cursor": cursor, "rows": rows }))
        .await;
    synced.assert_ok();
    serde_json::from_str(&synced.text()).unwrap()
}

#[laravel::test]
async fn a_phone_signs_in_for_a_token_of_its_own(app: Application) -> laravel::Result<()> {
    user("ada@example.com").await?;

    // A wrong password, or someone who isn't a user, gets nothing...
    let wrong = app
        .post("/api/laranative/tokens")
        .json(json!({ "email": "ada@example.com", "password": "guess", "device": "Pixel 9" }))
        .await;
    wrong.assert_status(401);
    assert!(
        wrong.text().contains("The email or password is wrong."),
        "{}",
        wrong.text()
    );
    app.post("/api/laranative/tokens")
        .json(json!({ "email": "nobody@example.com", "password": "password" }))
        .await
        .assert_status(401);

    // ...and the right one, a token, which the API's routes take.
    let token = sign_in(&app, "ada@example.com").await;
    assert_eq!(token.len(), 40);
    app.post("/api/sync/tasks")
        .json(json!({ "cursor": 0, "rows": [] }))
        .await
        .assert_status(401);
    app.post("/api/sync/tasks")
        .header("authorization", "Bearer not-a-token")
        .json(json!({ "cursor": 0, "rows": [] }))
        .await
        .assert_status(401);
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
        .assert_status(401);
    Ok(())
}

#[laravel::test]
async fn the_server_keeps_each_users_tasks_and_the_newer_edit(app: Application) -> laravel::Result<()> {
    user("ada@example.com").await?;
    user("grace@example.com").await?;
    let ada = sign_in(&app, "ada@example.com").await;
    let grace = sign_in(&app, "grace@example.com").await;

    // Ada's phone sends a task, with a column it may not write, and another's user ID...
    let task = json!({
        "uuid": "t-1", "title": "Buy milk", "done": false,
        "created_at": "2025-12-08T09:00:00Z", "updated_at": "2025-12-08T09:00:00Z",
        "user_id": 99, "synced_at": 1,
    });
    let answer = sync(&app, &ada, 0, json!([task])).await;
    // ...which the server keeps as hers, with only the columns phones may write.
    assert_eq!(answer["rows"].as_array().map(Vec::len), Some(1), "{answer}");
    let kept = &answer["rows"][0];
    assert_eq!((&kept["uuid"], &kept["title"]), (&json!("t-1"), &json!("Buy milk")));
    assert!(
        kept.get("user_id").is_none() && kept.get("synced_at").is_none(),
        "{kept}"
    );
    let owner: Option<i64> = laravel::db::table("tasks")
        .filter(laravel::db::col("uuid").eq("t-1"))
        .value("user_id")
        .await?;
    assert_eq!(
        owner,
        User::query()
            .filter(User::email.eq("ada@example.com"))
            .first()
            .await?
            .map(|user| user.id as i64)
    );

    // An older edit of it changes nothing; a newer one does...
    let older = json!([{ "uuid": "t-1", "title": "Buy bread", "done": false, "updated_at": "2025-12-08T08:00:00Z" }]);
    sync(&app, &ada, 0, older).await;
    let newer = json!([{ "uuid": "t-1", "title": "Buy oat milk", "done": true, "updated_at": "2025-12-08T10:00:00Z" }]);
    let answer = sync(&app, &ada, 0, newer).await;
    assert_eq!(answer["rows"][0]["title"], json!("Buy oat milk"));
    // (Done: a boolean, from Postgres; 1, from MySQL and SQLite, which keep booleans as numbers.)
    let done = &answer["rows"][0]["done"];
    assert!(*done == json!(true) || *done == json!(1), "{done}");

    // ...and Grace neither gets Ada's tasks, nor can change them.
    let theirs = json!([{ "uuid": "t-1", "title": "Mine now", "done": false, "updated_at": "2026-01-01T00:00:00Z" }]);
    assert_eq!(sync(&app, &grace, 0, theirs).await["rows"], json!([]));
    let title: Option<String> = laravel::db::table("tasks")
        .filter(laravel::db::col("uuid").eq("t-1"))
        .value("title")
        .await?;
    assert_eq!(title.as_deref(), Some("Buy oat milk"));

    // A phone that's synced gets only what's changed since, give or take a few seconds.
    let cursor = answer["cursor"].as_i64().unwrap();
    assert!(cursor > 0);
    let later = sync(&app, &ada, tables::version() + 60_000, json!([])).await;
    assert_eq!(later["rows"], json!([]));

    // The tasks' screens are the server's routes too, which show a visitor none of the users'
    // tasks, nor let them be changed...
    let screen = app.get("/tasks").await;
    screen.assert_ok();
    assert!(!screen.text().contains("Buy oat milk"), "{}", screen.text());
    app.delete("/tasks/t-1").await;
    let title: Option<String> = laravel::db::table("tasks")
        .filter(laravel::db::col("uuid").eq("t-1"))
        .filter(laravel::db::col("deleted_at").is_null())
        .value("title")
        .await?;
    assert_eq!(title.as_deref(), Some("Buy oat milk"));
    Ok(())
}

/// What the fake server was sent, and answers.
#[derive(Clone, Default)]
struct FakeServer(Arc<Mutex<Vec<Value>>>);

#[laravel::test]
async fn a_phone_sends_its_changes_and_keeps_the_servers(_app: Application) -> laravel::Result<()> {
    // The phone's tasks: one it changed since it last synced...
    let row = |uuid: &str, title: &str, updated: &str| {
        let updated: laravel::time::civil::DateTime = updated.parse().unwrap();
        laravel::db::Values::new()
            .set("uuid", uuid)
            .set("title", title)
            .set("done", false)
            .set("created_at", updated)
            .set("updated_at", updated)
    };
    laravel::db::table("tasks")
        .insert(row("mine", "Call the plumber", "2025-12-08 09:00:00"))
        .await?;
    laravel::db::table("tasks")
        .insert(row("edited-here", "Water the plants", "2025-12-08 11:00:00"))
        .await?;

    // ...and the server's, with a task from another of the user's phones, and an older edit of one
    // this phone changed since.
    let server = FakeServer::default();
    let heard = server.clone();
    let _http = client::fake().with("notebook.test/api/sync/tasks", move |request: &client::Request| {
        let sent: Value = serde_json::from_slice(request.body()).unwrap();
        heard.0.lock().unwrap().push(sent);
        json!({
            "cursor": 1_765_000_000_000_i64,
            "rows": [
                { "uuid": "from-the-tablet", "title": "Book the dentist", "done": false,
                  "created_at": "2025-12-08 10:00:00", "updated_at": "2025-12-08 10:00:00", "deleted_at": null },
                { "uuid": "edited-here", "title": "Water the plant", "done": false,
                  "created_at": "2025-12-08 08:00:00", "updated_at": "2025-12-08 08:00:00", "deleted_at": null },
            ],
        })
    });

    let remote = laranative::Remote::new("https://notebook.test/api/sync/tasks").bearer("token");
    assert!(tables::is_waiting("tasks").await?);
    let synced = tables::sync("tasks", &remote).await?;
    assert_eq!((synced.sent, synced.received), (2, 1));

    // It sent both, without their IDs, which are this database's own...
    let sent = server.0.lock().unwrap()[0].clone();
    assert_eq!(sent["cursor"], 0);
    let uuids: Vec<&str> = sent["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["uuid"].as_str())
        .collect();
    assert_eq!(uuids, ["mine", "edited-here"]);
    assert!(sent["rows"][0].get("id").is_none());

    // ...kept the tablet's task, and its own newer edit.
    let titles: Vec<String> = laravel::db::table("tasks")
        .order_by(laravel::db::col("uuid"))
        .pluck("title")
        .await?;
    assert_eq!(titles, ["Water the plants", "Book the dentist", "Call the plumber"]);
    assert!(!tables::is_waiting("tasks").await?);

    // The next sync starts where the server said.
    tables::sync("tasks", &remote).await?;
    assert_eq!(server.0.lock().unwrap()[1]["cursor"], 1_765_000_000_000_i64);
    assert_eq!(server.0.lock().unwrap()[1]["rows"], json!([]));
    Ok(())
}

#[laravel::test]
async fn a_phone_whose_clock_is_wrong_still_has_its_edits_in_order(app: Application) -> laravel::Result<()> {
    user("ada@example.com").await?;
    let token = sign_in(&app, "ada@example.com").await;
    let at = |milliseconds: i64| {
        laravel::time::Timestamp::from_millisecond(milliseconds)
            .unwrap()
            .to_string()
    };
    let send = |rows: Value, clock: i64| {
        app.post("/api/sync/tasks")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({ "cursor": 0, "rows": rows, "clock": clock }))
    };

    // One phone, its clock right, edits a task a minute ago...
    let now = tables::version();
    let first = json!([{ "uuid": "t-1", "title": "Buy milk", "done": false, "updated_at": at(now - 60_000) }]);
    send(first, now).await.assert_ok();

    // ...and another, its clock an hour slow, edits it just now: by its clock, before the first
    // edit, but made after it, which the server reads on its own clock.
    let slow = now - 3_600_000;
    let second = json!([{ "uuid": "t-1", "title": "Buy oat milk", "done": false, "updated_at": at(slow) }]);
    let answer: Value = serde_json::from_str(&send(second, slow).await.text()).unwrap();
    assert_eq!(answer["rows"][0]["title"], json!("Buy oat milk"), "{answer}");
    assert!(answer["clock"].as_i64().unwrap() >= now);
    Ok(())
}

#[laravel::test]
async fn a_phone_cant_send_an_edit_from_the_future(app: Application) -> laravel::Result<()> {
    user("ada@example.com").await?;
    let token = sign_in(&app, "ada@example.com").await;
    let at = |milliseconds: i64| {
        laravel::time::Timestamp::from_millisecond(milliseconds)
            .unwrap()
            .to_string()
    };
    let send = |rows: Value, clock: i64| {
        app.post("/api/sync/tasks")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({ "cursor": 0, "rows": rows, "clock": clock }))
    };

    // A phone claims an edit a year from now, or its clock at 1970, which moves its times as far...
    let now = tables::version();
    let year = 365 * 24 * 3_600_000;
    send(
        json!([{ "uuid": "t-1", "title": "Mine forever", "done": false, "updated_at": at(now + year) }]),
        now,
    )
    .await
    .assert_ok();
    send(
        json!([{ "uuid": "t-2", "title": "Mine too", "done": false, "updated_at": at(now) }]),
        1,
    )
    .await
    .assert_ok();

    // ...but the server keeps them as made now, so the next real edit of each still wins.
    let later = json!([
        { "uuid": "t-1", "title": "Buy milk", "done": false, "updated_at": at(now + 90_000) },
        { "uuid": "t-2", "title": "Buy bread", "done": false, "updated_at": at(now + 90_000) },
    ]);
    let answer: Value = serde_json::from_str(&send(later, now + 90_000).await.text()).unwrap();
    let mut titles: Vec<&str> = answer["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["title"].as_str())
        .collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Buy bread", "Buy milk"], "{answer}");
    Ok(())
}

/// The screen a response is.
fn screen(response: &laravel::testing::TestResponse) -> Value {
    serde_json::from_str(&response.text()).expect("a screen is JSON")
}

#[laravel::test]
async fn tasks_are_added_done_and_deleted_on_the_phone_waiting_to_sync(app: Application) -> laravel::Result<()> {
    // Not signed in (there's no secure storage here), the screen says how...
    let shown = app.get("/tasks").await;
    shown.assert_screen(|screen| {
        screen
            .title("Tasks")
            .sees("Nothing to do")
            .opens_sheet("Sign in", "/account");
    });

    // ...and a task added, done, and another deleted, wait to sync, as the model wrote them.
    app.post("/tasks")
        .json(json!({ "title": "  Buy milk " }))
        .await
        .assert_redirect_to("/tasks");
    app.post("/tasks")
        .json(json!({ "title": "Call Ada" }))
        .await
        .assert_redirect_to("/tasks");
    assert!(tables::is_waiting("tasks").await?);
    let milk = app::models::Task::query()
        .filter(app::models::Task::title.eq("Buy milk"))
        .first()
        .await?
        .unwrap();
    let ada = app::models::Task::query()
        .filter(app::models::Task::title.eq("Call Ada"))
        .first()
        .await?
        .unwrap();
    app.post(format!("/tasks/{}/done", milk.uuid))
        .json(json!({}))
        .await
        .assert_redirect_to("/tasks");
    let gone = app.delete(format!("/tasks/{}", ada.uuid)).json(json!({})).await;
    gone.assert_redirect_to("/tasks");

    let listed = app.get("/tasks").with_cookies_from(&gone).await;
    listed.assert_screen(|screen| {
        screen
            .sees("Buy milk")
            .sees("Done")
            .count("item", 1)
            .message("Deleted “Call Ada”");
    });
    assert_eq!(screen(&listed)["floating"]["on"]["prompt"]["name"], "title");
    let deleted = app::models::Task::by_uuid(&ada.uuid).await?.unwrap();
    assert!(deleted.deleted_at.is_some());

    // The account sheet asks for the server, an email and a password.
    app.get("/account").await.assert_screen(|screen| {
        screen
            .title("Account")
            .has("field")
            .count("field", 3)
            .taps("Sign in", "/account");
    });
    Ok(())
}

/// A task as a phone sends it, as `title`, edited at `at`.
fn edit(uuid: &str, title: &str, at: &str) -> serde_json::Map<String, Value> {
    let row = json!({ "uuid": uuid, "title": title, "done": false, "created_at": at, "updated_at": at });
    row.as_object().cloned().unwrap()
}

#[laravel::test]
async fn two_edits_of_a_task_at_once_leave_the_newer(_app: Application) -> laravel::Result<()> {
    let ada = user("ada@example.com").await?;
    let tasks = tables::table("tasks")
        .owned_by("user_id", ada.id)
        .columns(["title", "done"]);
    let sent = |title: &str, at: String| tables::Exchange {
        rows: vec![edit("t-1", title, &at)],
        ..tables::Exchange::default()
    };

    // Two phones send the same task at once, the newer edit first, so that if the server checked
    // and then wrote, apart, the older would be written over it: first as a new task, then as
    // edits of it...
    for minute in 0..5 {
        let (newer, older) = tokio::join!(
            tasks.exchange(sent("Newer", format!("2025-12-08 09:{minute:02}:30"))),
            tasks.exchange(sent("Older", format!("2025-12-08 09:{minute:02}:00"))),
        );
        newer?;
        older?;
        // ...and each time, the newer edit's the one kept, once.
        let titles: Vec<String> = laravel::db::table("tasks")
            .filter(laravel::db::col("uuid").eq("t-1"))
            .pluck("title")
            .await?;
        assert_eq!(titles, ["Newer"], "round {minute}");
    }
    Ok(())
}

#[laravel::test]
async fn the_server_answers_a_page_at_a_time(_app: Application) -> laravel::Result<()> {
    let ada = user("ada@example.com").await?;
    let tasks = tables::table("tasks")
        .owned_by("user_id", ada.id)
        .columns(["title", "done"])
        .page_size(2);

    // Five tasks, sent at once, so all taken at the same moment (their `synced_at`)...
    let rows = (1..=5)
        .map(|n| edit(&format!("t-{n}"), &format!("Task {n}"), "2025-12-08 09:00:00"))
        .collect();
    let all = tasks
        .exchange(tables::Exchange {
            rows,
            ..tables::Exchange::default()
        })
        .await?;
    // ...come back all at once to a phone of an earlier version, which doesn't send `after`...
    assert_eq!((all.rows.len(), all.more, all.after.is_none()), (5, false, true));

    // ...and two at a time to this version's, which asks for each page until there are no more:
    // each task once, in order, though they share their `synced_at`.
    let page = |after: &str| {
        tasks.exchange(tables::Exchange {
            after: Some(after.to_owned()),
            ..tables::Exchange::default()
        })
    };
    let uuids = |page: &tables::Exchange| -> Vec<String> {
        page.rows
            .iter()
            .filter_map(|row| row["uuid"].as_str().map(str::to_owned))
            .collect()
    };
    let first = page("").await?;
    assert_eq!(
        (uuids(&first), first.more, first.cursor),
        (vec!["t-1".to_owned(), "t-2".to_owned()], true, 0)
    );
    let after = first.after.clone().expect("where the next page starts");

    // The phone loses the second page's answer, and asks again from where it was: the same page,
    // and a task changed meanwhile comes in its turn, not before.
    let second = page(&after).await?;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    tasks
        .exchange(tables::Exchange {
            rows: vec![edit("t-0", "Task 0", "2025-12-08 10:00:00")],
            ..tables::Exchange::default()
        })
        .await?;
    let again = page(&after).await?;
    assert_eq!(
        (uuids(&again), again.after.clone()),
        (uuids(&second), second.after.clone())
    );
    assert_eq!(uuids(&again), ["t-3", "t-4"]);
    let last = page(&again.after.unwrap()).await?;
    assert_eq!(
        (uuids(&last), last.more, last.after.is_none()),
        (vec!["t-5".to_owned(), "t-0".to_owned()], false, true)
    );
    // Once it has every page, it's up to where the first settled, a few seconds before it was asked.
    assert!(last.cursor > 0 && last.cursor <= tables::version(), "{}", last.cursor);

    // Somewhere no page ended is refused.
    assert!(page("nowhere").await.is_err());
    Ok(())
}

#[laravel::test]
async fn an_interrupted_sync_starts_again_where_it_stopped(_app: Application) -> laravel::Result<()> {
    let task = |uuid: &str| {
        let at = "2025-12-08 09:00:00";
        json!({ "uuid": uuid, "title": format!("Task {uuid}"), "done": false, "created_at": at, "updated_at": at, "deleted_at": null })
    };
    let asked = Arc::new(Mutex::new(Vec::<Value>::new()));
    let heard = Arc::clone(&asked);
    let _http = client::fake().with(
        "notebook.test/api/sync/tasks",
        move |request: &client::Request| -> client::FakeHandler {
            let mut heard = heard.lock().unwrap();
            heard.push(serde_json::from_slice(request.body()).unwrap());
            match heard.len() {
                // The first page...
                1 => json!({ "cursor": 0, "after": "7:5:b", "more": true, "rows": [task("a"), task("b")] }).into(),
                // ...then the server's out of reach...
                2 => client::failed_connection(),
                // ...and, next time, the rest.
                3 => json!({ "cursor": 7, "rows": [task("c")] }).into(),
                _ => json!({ "cursor": 7, "rows": [] }).into(),
            }
        },
    );
    let remote = laranative::Remote::new("https://notebook.test/api/sync/tasks").bearer("token");
    let titles = || {
        laravel::db::table("tasks")
            .order_by(laravel::db::col("uuid"))
            .pluck::<String>("title")
    };

    // The first page is kept, and then the sync fails...
    assert!(tables::sync("tasks", &remote).await.is_err());
    assert_eq!(titles().await?, ["Task a", "Task b"]);
    // ...and the next starts where it stopped, for the rest.
    let synced = tables::sync("tasks", &remote).await?;
    assert_eq!(synced.received, 1);
    assert_eq!(titles().await?, ["Task a", "Task b", "Task c"]);
    tables::sync("tasks", &remote).await?;

    let asked = asked.lock().unwrap();
    let from = |n: usize| (asked[n]["cursor"].clone(), asked[n]["after"].clone());
    assert_eq!(from(0), (json!(0), json!("")));
    assert_eq!(from(1), (json!(0), json!("7:5:b")));
    assert_eq!(from(2), (json!(0), json!("7:5:b")), "where it stopped");
    assert_eq!(from(3), (json!(7), json!("")), "from the cursor the last page gave");
    Ok(())
}
