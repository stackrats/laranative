//! Organiser mode: on the website, its pages; in the app (and anywhere while developing), its
//! native screens. And what a deployed website shows anyone.

use laravel::testing::prelude::*;
use serde_json::json;

/// A deployed website, with its organiser key.
fn with_key() -> Application {
    app::testing::configure()
        .with_env("QUEST_OPEN_WEBSITE", "false")
        .with_env("QUEST_ORGANISER_KEY", "organiser-test-key")
        .create()
}

#[laravel::test(app = with_key)]
async fn organisers_make_a_quest_and_print_its_codes(app: Application) -> laravel::Result<()> {
    app.get("/organiser")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Organiser")
        .equals("unlocked", false)
        .equals("needsKey", true);
    app.get("/organiser/quests/new").await.assert_redirect_to("/organiser");

    let wrong = app.post("/organiser/unlock").json(json!({ "key": "guess" })).await;
    wrong.assert_redirect_to("/organiser");
    app.get("/organiser/quests/new")
        .with_cookies_from(&wrong)
        .await
        .assert_redirect_to("/organiser");

    let open = app
        .post("/organiser/unlock")
        .json(json!({ "key": "organiser-test-key" }))
        .await;
    open.assert_redirect_to("/organiser");
    app.get("/organiser/quests/new")
        .with_cookies_from(&open)
        .await
        .assert_ok()
        .assert_inertia()
        .component("CreateQuest");

    // A riddle needs its answer...
    let quest = json!({
        "title": "Park Quest",
        "intro": "Around the park, in any order.",
        "minutes": 45,
        "checkpoints": [
            { "title": "The fountain", "clue": "What's carved on it?", "kind": "answer", "answer": "" },
        ],
    });
    app.post("/organiser/quests")
        .with_cookies_from(&open)
        .header("accept", "application/json")
        .json(&quest)
        .await
        .assert_status(422)
        .assert_invalid(&["checkpoints.0.answer"]);

    let quest = json!({
        "title": "Park Quest",
        "intro": "Around the park, in any order.",
        "minutes": 45,
        "checkpoints": [
            { "title": "The fountain", "clue": "What's carved on it?", "kind": "answer", "answer": "Spring" },
            { "title": "The old gate", "clue": "Find the code on the gate.", "kind": "scan" },
            { "title": "The bandstand", "clue": "Sing a line there.", "kind": "voice", "points": 20,
              "latitude": -41.2865, "longitude": 174.7762 },
        ],
    });
    app.post("/organiser/quests")
        .with_cookies_from(&open)
        .json(&quest)
        .await
        .assert_redirect_to("/organiser/quests/1");

    let key = app.get("/organiser/quests/1").with_cookies_from(&open).await;
    let page = key.assert_inertia();
    page.component("AnswerKey")
        .equals("checkpoints.0.answer", "Spring")
        .equals("checkpoints.1.answer", serde_json::Value::Null)
        .equals("checkpoints.1.qr", "/organiser/quests/1/checkpoints/2/qr")
        .equals("checkpoints.2.points", 20);
    let code = page
        .prop("quest.code")
        .and_then(|code| code.as_str())
        .unwrap()
        .to_owned();
    assert_eq!(code.len(), 6);

    // The codes to print: the gate's, for organisers only, and the start line's, for anyone...
    app.get("/organiser/quests/1/checkpoints/2/qr")
        .with_cookies_from(&open)
        .await
        .assert_ok()
        .assert_header("content-type", "image/svg+xml");
    app.get("/organiser/quests/1/checkpoints/2/qr")
        .await
        .assert_redirect_to("/organiser");
    app.get("/organiser/quests/1/checkpoints/1/qr")
        .with_cookies_from(&open)
        .await
        .assert_not_found();
    app.get(format!("/join/{code}/qr"))
        .await
        .assert_ok()
        .assert_header("content-type", "image/svg+xml");

    // ...and its join page, with the leaderboard.
    app.get(format!("/join/{code}"))
        .await
        .assert_ok()
        .assert_inertia()
        .component("Join")
        .equals("quest.title", "Park Quest")
        .equals("joinUrl", format!("{}/join/{code}", laravel::config().app.url));

    app.delete("/organiser/quests/1")
        .with_cookies_from(&open)
        .await
        .assert_redirect_to("/organiser");
    app.get(format!("/join/{code}")).await.assert_not_found();
    Ok(())
}

/// A deployed website, as `APP_ENV=production` makes it.
fn deployed() -> Application {
    app::testing::configure()
        .with_env("QUEST_OPEN_WEBSITE", "false")
        .create()
}

#[laravel::test(app = deployed)]
async fn a_deployed_website_has_join_pages_and_leaderboards_only(app: Application) -> laravel::Result<()> {
    let quest = app::sample::quest().await?;
    app.get("/")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Home")
        .equals("code", serde_json::Value::Null);
    // No playing, and no peeking at quests by number...
    app.get(format!("/quests/{}", quest.id)).await.assert_redirect_to("/");
    app.post(format!("/quests/{}/start", quest.id))
        .json(json!({ "team": "Anyone" }))
        .await
        .assert_redirect_to("/");
    // ...a code goes to its join page...
    app.post("/join")
        .json(json!({ "code": "start1" }))
        .await
        .assert_redirect_to("/join/START1");
    app.get("/join/START1")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Join");
    app.get("/leaderboard/START1")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Leaderboard");
    // ...and without an organiser key, organiser mode stays shut.
    let refused = app.post("/organiser/unlock").json(json!({ "key": "" })).await;
    app.get("/organiser/quests/new")
        .with_cookies_from(&refused)
        .await
        .assert_redirect_to("/organiser");
    Ok(())
}

#[laravel::test]
async fn while_developing_organiser_mode_needs_no_key(app: Application) {
    // The app opens on its home screen, which makes the starter quest...
    app.get("/").await.assert_ok();
    app.get("/organiser")
        .await
        .assert_ok()
        .assert_header("content-type", laranative::view::CONTENT_TYPE)
        .assert_see("Open organiser mode")
        .assert_dont_see("Organiser key");
    let open = app.post("/organiser/unlock").json(json!({})).await;
    app.get("/organiser")
        .with_cookies_from(&open)
        .await
        .assert_see("Make a quest")
        .assert_see("Starter Quest")
        .assert_dont_see("Open organiser mode");
    let locked = app
        .post("/organiser/lock")
        .with_cookies_from(&open)
        .json(json!({}))
        .await;
    app.get("/organiser")
        .with_cookies_from(&locked)
        .await
        .assert_see("Open organiser mode")
        .assert_dont_see("Make a quest");
}

/// On the phone, a quest is made a step at a time, as native screens have no lists to add rows
/// to: the quest, then each checkpoint, with the code to hide at a scan one.
#[laravel::test]
async fn on_the_phone_a_quest_is_made_a_checkpoint_at_a_time(app: Application) -> laravel::Result<()> {
    let open = app.post("/organiser/unlock").json(json!({})).await;
    let new = app.get("/organiser/quests/new").with_cookies_from(&open).await;
    new.assert_ok()
        .assert_header("content-type", laranative::view::CONTENT_TYPE)
        .assert_see("Make the quest");

    // Minutes come as the number field sends them: text, from 1 to 600...
    app.post("/organiser/quests/new")
        .with_cookies_from(&open)
        .json(json!({ "title": "Park Quest", "intro": "", "minutes": "0" }))
        .await
        .assert_redirect_to("/organiser/quests/new");
    let made = app
        .post("/organiser/quests/new")
        .with_cookies_from(&open)
        .json(json!({ "title": "Park Quest", "intro": "Around the park.", "minutes": "45" }))
        .await;
    let quest = app::models::Quest::query()
        .latest(app::models::Quest::id)
        .first()
        .await?
        .unwrap();
    made.assert_redirect_to(format!("/organiser/quests/{}", quest.id));
    assert_eq!(quest.minutes, Some(45));
    let key = format!("/organiser/quests/{}", quest.id);
    app.get(&key)
        .with_cookies_from(&open)
        .await
        .assert_see("No checkpoints yet")
        .assert_see("Add a checkpoint");

    // A riddle needs its answer...
    let riddle = format!("{key}/checkpoints/new/answer");
    app.get(&riddle)
        .with_cookies_from(&open)
        .await
        .assert_ok()
        .assert_see("The answer");
    app.post(&riddle)
        .with_cookies_from(&open)
        .json(json!({ "title": "The fountain", "clue": "What's carved on it?", "answer": " ", "points": "15", "here": false }))
        .await
        .assert_redirect_to(&riddle);
    app.post(&riddle)
        .with_cookies_from(&open)
        .json(json!({ "title": "The fountain", "clue": "What's carved on it?", "answer": "Spring", "points": "15", "here": false }))
        .await
        .assert_redirect_to(&key);
    // ...and a code to scan gets one of its own, as a PNG the phone draws.
    app.post(format!("{key}/checkpoints/new/scan"))
        .with_cookies_from(&open)
        .json(json!({ "title": "The old gate", "clue": "Find the code on the gate.", "points": "", "here": false }))
        .await
        .assert_redirect_to(&key);
    let answers = app.get(&key).with_cookies_from(&open).await;
    answers
        .assert_see("1. The fountain")
        .assert_see("“Spring”")
        .assert_see("15 points")
        .assert_see("2. The old gate")
        .assert_see("10 points")
        .assert_see(&format!("{key}/checkpoints/2/qr.png"));
    let png = app
        .get(format!("{key}/checkpoints/2/qr.png"))
        .with_cookies_from(&open)
        .await;
    png.assert_ok().assert_header("content-type", "image/png");
    assert!(png.text().contains("IHDR"), "a PNG, with its header chunk");
    app.get(format!("{key}/checkpoints/1/qr.png"))
        .with_cookies_from(&open)
        .await
        .assert_not_found();

    // It plays as any quest does.
    app.get(format!("/quests/{}", quest.id))
        .await
        .assert_see("2 checkpoints, in any order, in 45 minutes")
        .assert_see("Start the quest");
    Ok(())
}
