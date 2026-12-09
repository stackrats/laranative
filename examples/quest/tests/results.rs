//! The leaderboard, on the server, and a phone's outbox sending to it.

use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::{Quest, Run};
use app::{answers, sync};
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

const KEY: &str = "a1458031-619f-41a5-b60b-072500565f3b";

fn result(found: serde_json::Value) -> serde_json::Value {
    json!({ "code": "START1", "submission_key": KEY, "team": "The Explorers", "seconds": 600, "found": found })
}

#[laravel::test]
async fn the_leaderboard_checks_answers_itself(app: Application) -> laravel::Result<()> {
    app::sample::quest().await?;
    // A riddle answered wrong, a photo and a song: the riddle doesn't count...
    app.post("/api/results")
        .json(result(json!([
            { "position": 2, "answer": null },
            { "position": 3, "answer": "a piano" },
            { "position": 4, "answer": null },
        ])))
        .await
        .assert_ok()
        .assert_json_path("found", 2)
        .assert_json_path("points", 20)
        .assert_json_path("rank", 1)
        .assert_json_path("teams", 1);

    // ...and sent again, it's the same result, once.
    app.post("/api/results")
        .json(result(json!([{ "position": 3, "answer": "a keyboard" }])))
        .await
        .assert_json_path("found", 2);
    assert_eq!(laravel::db::table("results").count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn the_leaderboard_takes_only_results_it_can_check(app: Application) -> laravel::Result<()> {
    app::sample::quest().await?;
    let send = |body: serde_json::Value| app.post("/api/results").json(body);
    send(json!({ "code": "NOPE42", "submission_key": KEY, "team": "A", "seconds": 1, "found": [] }))
        .await
        .assert_not_found();
    send(json!({ "code": "START1", "submission_key": "not-a-key", "team": "A", "seconds": 1, "found": [] }))
        .await
        .assert_status(422);
    send(json!({ "code": "START1", "submission_key": KEY, "team": "", "seconds": 1, "found": [] }))
        .await
        .assert_status(422);
    send(result(json!([{ "position": 2 }, { "position": 2 }])))
        .await
        .assert_status(422);
    assert_eq!(laravel::db::table("results").count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn phones_download_a_quest_without_its_answers(app: Application) -> laravel::Result<()> {
    app::sample::quest().await?;
    let download = app.get("/api/quests/start1").await;
    download
        .assert_ok()
        .assert_json_path("code", "START1")
        .assert_json_path("checkpoints.2.kind", "answer");
    let body = download.text();
    assert!(!body.contains("keyboard"), "{body}");
    assert!(body.contains(&answers::hash("START1", "a keyboard")), "{body}");
    app.get("/api/quests/NOPE42").await.assert_not_found();
    Ok(())
}

/// A quest on a server, as the server sends it.
fn park_quest() -> serde_json::Value {
    json!({
        "code": "PARK42",
        "title": "Park Quest",
        "intro": "Around the park.",
        "minutes": null,
        "checkpoints": [
            { "title": "The fountain", "clue": "What's carved on it?", "kind": "answer",
              "answer_hash": answers::hash("PARK42", "Spring"), "latitude": null, "longitude": null, "points": 15 },
            { "title": "The bandstand", "clue": "Sing a line there.", "kind": "voice",
              "answer_hash": null, "latitude": -41.2865, "longitude": 174.7762, "points": 10 },
        ],
    })
}

#[laravel::test]
async fn a_result_waits_in_the_outbox_until_the_leaderboard_has_it(app: Application) -> laravel::Result<()> {
    let server = "https://quest.example.test";
    // The leaderboard: down, then answering for another result, then placing this one...
    let calls = AtomicUsize::new(0);
    let http = client::fake()
        .prevent_stray_requests()
        .with(&format!("{server}/api/quests/PARK42"), park_quest())
        .with(&format!("{server}/api/results"), move |request: &client::Request| {
            let key = request.json::<serde_json::Value>().unwrap()["submission_key"].clone();
            match calls.fetch_add(1, Ordering::SeqCst) {
                0 => client::response().status(503),
                1 => client::response()
                    .json(json!({ "submission_key": KEY, "found": 1, "points": 15, "rank": 1, "teams": 1 })),
                _ => client::response()
                    .json(json!({ "submission_key": key, "found": 1, "points": 15, "rank": 3, "teams": 4 })),
            }
        });

    // Joining by code, from the server...
    app.post("/join")
        .json(json!({ "code": "park42", "server": server }))
        .await
        .assert_redirect_to("/quests/1");
    let quest = Quest::find(1).await?.unwrap();
    assert_eq!(quest.origin.as_deref(), Some(server));

    app.post("/quests/1/start").json(json!({ "team": "Sprouts" })).await;
    app.post("/quests/1/checkpoints/1/answer")
        .json(json!({ "answer": "spring" }))
        .await;
    // ...finishing, while the server's down: the result waits...
    app.post("/quests/1/finish")
        .json(json!({}))
        .await
        .assert_redirect_to("/quests/1");
    app.get("/quests/1")
        .await
        .assert_see("Waiting to send")
        .assert_dont_see("1st");
    let pending: i64 = laravel::db::table("result_outbox").value("id").await?.unwrap();

    // ...an answer for another result doesn't count...
    assert!(sync::send(pending).await.is_err());
    assert_eq!(sync::waiting().await?, 1);

    // ...and once the leaderboard has it, it's gone from the outbox, with its place.
    sync::send(pending).await?;
    assert_eq!(sync::waiting().await?, 0);
    app.get("/quests/1")
        .await
        .assert_dont_see("Waiting to send")
        .assert_see("3rd");

    let run = Run::find(1).await?.unwrap();
    let sent: serde_json::Value = http.sent().last().unwrap().json().unwrap();
    assert_eq!(sent["submission_key"], run.submission_key.unwrap().as_str());
    assert_eq!(sent["team"], "Sprouts");
    assert_eq!(sent["found"], json!([{ "position": 1, "answer": "spring" }]));
    Ok(())
}

#[laravel::test]
async fn joining_needs_a_server_it_can_trust(app: Application) {
    let _http = client::fake().prevent_stray_requests();
    app.post("/join")
        .json(json!({ "code": "PARK42", "server": "http://quest.example.test" }))
        .await
        .assert_redirect_to("/");
    app.post("/join")
        .json(json!({ "code": "PARK42" }))
        .await
        .assert_redirect_to("/");
    app.post("/join")
        .json(json!({ "code": "no!" }))
        .await
        .assert_redirect_to("/");
    assert_eq!(laravel::db::table("quests").count().await.unwrap(), 0);
}
