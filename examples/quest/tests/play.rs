//! Playing a quest on its native screens, as the app does, and anywhere while developing: the
//! phone's features step aside (a photo arrives as the camera's event would), and the game still
//! works.

use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The screen a response is.
fn screen(response: &laravel::testing::TestResponse) -> Value {
    response.assert_header("content-type", laranative::view::CONTENT_TYPE);
    serde_json::from_str(&response.text()).expect("a screen is JSON")
}

/// The nodes of `kind` in `node`, wherever they are.
fn nodes<'a>(node: &'a Value, kind: &str, found: &mut Vec<&'a Value>) {
    match node {
        Value::Object(object) => {
            if object.get("type").and_then(Value::as_str) == Some(kind) {
                found.push(node);
            }
            object.values().for_each(|value| nodes(value, kind, found));
        }
        Value::Array(values) => values.iter().for_each(|value| nodes(value, kind, found)),
        _ => {}
    }
}

fn first<'a>(screen: &'a Value, kind: &str) -> Option<&'a Value> {
    let mut found = Vec::new();
    nodes(screen, kind, &mut found);
    found.first().copied()
}

#[laravel::test]
async fn the_home_screen_has_the_starter_quest(app: Application) {
    let home = app.get("/").await;
    home.assert_ok()
        .assert_see("Starter Quest")
        .assert_see("START1")
        .assert_see("4 checkpoints")
        .assert_see("Scan to join a quest");
    assert_eq!(screen(&home)["title"], "Quest");
}

/// An app whose files go to a folder of its own, for the photo a test takes: with its pages' view.
fn with_storage() -> Application {
    let base = std::env::temp_dir().join(format!("quest-test-{}", laravel::str::uuid()));
    std::fs::create_dir_all(base.join("resources/views")).unwrap();
    let view = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/views/app.html");
    std::fs::copy(view, base.join("resources/views/app.html")).unwrap();
    app::testing::configure()
        .with_env("DB_CONNECTION", "sqlite")
        .with_env(
            "DATABASE_URL",
            format!("sqlite://{}?mode=rwc", base.join("quest.sqlite").display()),
        )
        .with_env("APP_BASE_PATH", base.to_string_lossy().into_owned())
        .create()
}

#[laravel::test(app = with_storage)]
async fn a_team_plays_the_starter_quest(app: Application) -> laravel::Result<()> {
    app.get("/").await.assert_ok();
    app.post("/quests/1/start")
        .json(json!({ "team": "The Explorers" }))
        .await
        .assert_redirect_to("/quests/1");
    // Starting again, while playing, changes nothing...
    app.post("/quests/1/start").json(json!({ "team": "Others" })).await;
    let playing = app.get("/quests/1").await;
    playing
        .assert_ok()
        .assert_see("The Explorers")
        .assert_dont_see("Others")
        .assert_see("0/4")
        .assert_see("Finish and send our result");
    // ...and the clock is the phone's to keep ticking, to the quest's time limit.
    let quest = screen(&playing);
    let clock = first(&quest, "clock").expect("a clock");
    let run = app::models::Run::find(1).await?.unwrap();
    assert_eq!(clock["until"], run.started_at.as_second() + 15 * 60);
    assert_eq!(clock["done"], "Time's up");

    // The riddle: wrong, then right, however it's written...
    let riddle = "/quests/1/checkpoints/3";
    app.post(format!("{riddle}/answer"))
        .json(json!({ "answer": "a piano" }))
        .await
        .assert_redirect_to(riddle);
    app.get(riddle)
        .await
        .assert_see("Check my answer")
        .assert_dont_see("Found it!");
    app.post(format!("{riddle}/answer"))
        .json(json!({ "answer": "A Keyboard!" }))
        .await;
    app.get(riddle)
        .await
        .assert_see("Found it!")
        .assert_see("A Keyboard!")
        .assert_dont_see("Check my answer");

    // The photo, as the camera's event brings it, which loads the screen again...
    let base = laravel::config().app.base_path.clone();
    let taken = base.join("camera.jpg");
    std::fs::write(&taken, [0xff, 0xd8, 0xff, 0xe0])?;
    laranative::NativeEvent {
        name: laranative::camera::PHOTO_TAKEN.to_owned(),
        payload: json!({ "id": "find-1-2", "path": taken, "mimeType": "image/jpeg" }),
    }
    .dispatch()
    .await?;
    let photo = app.get("/quests/1/checkpoints/2").await;
    photo
        .assert_see("Found it!")
        .assert_see("Take another")
        .assert_dont_see("Play your answer");
    let checkpoint = screen(&photo);
    assert!(
        checkpoint["reload_on"]
            .as_array()
            .unwrap()
            .contains(&json!(laranative::camera::PHOTO_TAKEN))
    );
    let url = first(&checkpoint, "image").expect("the photo")["src"]
        .as_str()
        .unwrap()
        .to_owned();
    app.get(&url).await.assert_ok();
    assert!(!taken.exists(), "the camera's copy was moved into the run's storage");

    // The scanner needs the phone...
    app.post("/quests/1/checkpoints/1/scan")
        .json(json!({}))
        .await
        .assert_redirect_to("/quests/1/checkpoints/1");

    // Finishing, while developing, needs no face: the result goes on this leaderboard.
    app.post("/quests/1/finish")
        .json(json!({}))
        .await
        .assert_redirect_to("/quests/1");
    app.get("/quests/1")
        .await
        .assert_see("1st")
        .assert_see("2 of 4 found")
        .assert_dont_see("Waiting to send")
        .assert_see("Play again");
    app.get("/leaderboard/START1")
        .await
        .assert_ok()
        .assert_see("The Explorers")
        .assert_see("2 found")
        .assert_see("20 points");

    // Once it's finished, nothing more counts.
    app.post("/quests/1/checkpoints/4/answer")
        .json(json!({ "answer": "la la la" }))
        .await;
    app.get("/quests/1").await.assert_see("2 of 4 found");

    std::fs::remove_dir_all(base)?;
    Ok(())
}

#[laravel::test]
async fn a_checkpoint_belongs_to_its_quest(app: Application) {
    app.get("/").await;
    app.get("/quests/1/checkpoints/99").await.assert_not_found();
    app.get("/quests/1/checkpoints/1").await.assert_redirect_to("/quests/1");
}

#[laravel::test]
async fn a_tapped_reminder_opens_its_quest(app: Application) {
    app.get("/").await;
    laranative::NativeEvent {
        name: laranative::notifications::TAPPED.to_owned(),
        payload: json!({ "id": 1000, "data": { "quest": 1 } }),
    }
    .dispatch()
    .await
    .unwrap();

    // The app starts on the home page, which opens the quest...
    app.get("/").await.assert_redirect_to("/quests/1");
    // ...once.
    app.get("/").await.assert_ok();
}
