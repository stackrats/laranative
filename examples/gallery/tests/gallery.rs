//! The gallery's screens, as the phone gets them, and what their inputs send.

use laranative::testing::AssertScreen;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The screen a response is.
fn screen(response: &laravel::testing::TestResponse) -> Value {
    response.assert_header("content-type", laranative::view::CONTENT_TYPE);
    serde_json::from_str(&response.text()).expect("a screen is JSON")
}

/// The types of the nodes in `node`, deeply.
fn types(node: &Value, found: &mut Vec<String>) {
    match node {
        Value::Object(object) => {
            if let Some(kind) = object.get("type").and_then(Value::as_str) {
                found.push(kind.to_owned());
            }
            object.values().for_each(|value| types(value, found));
        }
        Value::Array(values) => values.iter().for_each(|value| types(value, found)),
        _ => {}
    }
}

#[laravel::test]
async fn every_kind_of_control_is_on_a_screen(app: Application) -> laravel::Result<()> {
    let mut found = Vec::new();
    for path in [
        "/",
        "/text",
        "/inputs",
        "/choices",
        "/feedback",
        "/panes",
        "/gestures",
        "/lists",
        "/media",
    ] {
        let response = app.get(path).await;
        types(&screen(&response), &mut found);
    }
    for kind in [
        "field",
        "richtext",
        "select",
        "segmented",
        "checkbox",
        "radio",
        "slider",
        "stepper",
        "date",
        "chips",
        "progress",
        "disclosure",
        "tabs",
        "pager",
        "menu",
        "grid",
        "map",
        "video",
    ] {
        assert!(found.iter().any(|found| found == kind), "no {kind} on any screen");
    }
    Ok(())
}

#[laravel::test]
async fn a_screen_shows_what_it_sent(app: Application) -> laravel::Result<()> {
    let sent = app
        .post("/echo?back=/inputs")
        .json(json!({ "size": "m", "terms": true, "distance": 12.0, "day": "2026-12-08", "tags": ["home"] }))
        .await;
    sent.assert_redirect_to("/inputs");
    app.get("/inputs")
        .with_cookies_from(&sent)
        .await
        .assert_screen(|screen| {
            screen
                .title("Inputs")
                .message(r#"Sent day: "2026-12-08", distance: 12.0, size: "m", tags: ["home"], terms: true"#)
                .value("size", "m")
                .value("terms", false)
                .value("distance", 25)
                .taps("Send", "/echo?back=/inputs");
        });
    // Text as it was typed, and rich text as the editor sends it: its delta, as JSON text (a JSON
    // body's strings are trimmed, which would take the newlines ending a delta's lines)...
    let story = json!([{ "insert": "Once\n" }]).to_string();
    let sent = app
        .post("/echo?back=/text")
        .json(json!({ "name": "Ada", "email": "ada@example.com", "story": story }))
        .await;
    sent.assert_redirect_to("/text");
    app.get("/text").with_cookies_from(&sent).await.assert_screen(|screen| {
        screen
            .title("Text")
            .message(r#"Sent email: "ada@example.com", name: "Ada", story: "[{\"insert\":\"Once\\n\"}]""#)
            .has("richtext")
            .count("field", 8);
    });
    // Somewhere else is the gallery's start...
    app.post("/echo?back=https://example.com")
        .json(json!({}))
        .await
        .assert_redirect_to("/");
    Ok(())
}

#[laravel::test]
async fn rows_are_keyed_so_the_phone_animates_them(app: Application) -> laravel::Result<()> {
    let keys = |screen: &Value| -> Vec<String> {
        screen["body"][1]["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["key"].as_str().unwrap().to_owned())
            .collect()
    };
    let mut last = app.get("/gestures").await;
    last.assert_screen(|screen| {
        assert_eq!(keys(screen.json()), ["row-1", "row-2", "row-3"]);
        screen.count("item", 3).taps("Delete", "/gestures/1").no_message();
    });

    // A row added slides in at the end; one pinned moves to the top; one deleted goes, all in
    // the one session...
    last = app.post("/gestures").with_cookies_from(&last).json(json!({})).await;
    last.assert_redirect_to("/gestures");
    last = app
        .post("/gestures/3/pin")
        .with_cookies_from(&last)
        .json(json!({}))
        .await;
    last = app.delete("/gestures/1").with_cookies_from(&last).json(json!({})).await;
    last = app.get("/gestures").with_cookies_from(&last).await;
    last.assert_screen(|screen| {
        assert_eq!(keys(screen.json()), ["row-3", "row-2", "row-4"]);
        screen
            .message("Deleted “Swipe me left”")
            .sees("Pinned")
            .sees("Unpin")
            .count("item", 3);
    });

    last = app
        .post("/feedback/step")
        .with_cookies_from(&last)
        .json(json!({}))
        .await;
    last.assert_redirect_to("/feedback");
    app.get("/feedback")
        .with_cookies_from(&last)
        .await
        .assert_screen(|screen| {
            assert_eq!(screen.json()["body"][0]["value"], 0.1);
            assert_eq!(screen.json()["body"][3]["key"], "count");
            screen.sees("1 of 10").count("progress", 3);
        });
    Ok(())
}

#[laravel::test]
async fn the_tabs_and_a_sheet_move_between_screens(app: Application) -> laravel::Result<()> {
    app.get("/").await.assert_screen(|screen| {
        screen
            .taps("Components", "/")
            .taps("Navigation", "/navigation")
            .taps("About", "/about");
    });
    app.get("/navigation").await.assert_screen(|screen| {
        screen
            .title("Navigation")
            .sees("Groceries")
            .opens_sheet("New note", "/navigation/new")
            .opens_sheet("A sheet with two screens", "/navigation/sheet")
            .taps("Go to the About tab", "/about");
    });
    // The sheet's screens have no tab bar of their own...
    let sheet = app.get("/navigation/new").await;
    assert!(screen(&sheet).get("tab_bar").is_none());

    // ...and its form leads back to the notes under it, with the new one.
    let added = app
        .post("/navigation/notes")
        .json(json!({ "title": "  Call Ada " }))
        .await;
    added.assert_redirect_to("/navigation");
    app.get("/navigation")
        .with_cookies_from(&added)
        .await
        .assert_screen(|screen| {
            screen.message("Added “Call Ada”").sees("Call Ada").sees("Groceries");
        });
    app.post("/navigation/notes")
        .json(json!({ "title": "" }))
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn a_list_searches_and_comes_a_page_at_a_time(app: Application) -> laravel::Result<()> {
    app.get("/lists").await.assert_screen(|screen| {
        screen
            .title("Lists")
            .sees("60 waypoints")
            .sees("Waypoint 15")
            .doesnt_see("Waypoint 16")
            .count("image", 6);
    });
    let first = screen(&app.get("/lists").await);
    assert_eq!(first["search"]["name"], "q");
    let section = first["body"]
        .as_array()
        .and_then(|body| body.iter().find(|node| node["type"] == "section"))
        .cloned();
    assert_eq!(
        section.as_ref().map(|section| &section["more"]),
        Some(&json!("/lists?page=2"))
    );

    // The last page has no more...
    let last = screen(&app.get("/lists?page=4").await);
    let section = last["body"]
        .as_array()
        .and_then(|body| body.iter().find(|node| node["type"] == "section"))
        .cloned();
    assert!(section.is_some_and(|section| section.get("more").is_none()));

    // ...and a search finds by name, a page at a time too, with no photos.
    app.get("/lists?q=waypoint%201").await.assert_screen(|screen| {
        screen
            .sees("11 waypoints")
            .sees("Waypoint 1")
            .sees("Waypoint 19")
            .doesnt_see("Waypoint 2")
            .count("image", 0);
    });
    app.get("/lists?q=nowhere").await.assert_screen(|screen| {
        screen.sees("Nothing found");
    });
    Ok(())
}

#[laravel::test]
async fn a_row_renames_by_its_prompt_and_comes_back_with_undo(app: Application) -> laravel::Result<()> {
    let first = app.get("/gestures").await;
    let row = &screen(&first)["body"][1]["children"][0];
    let rename = row["menu"]
        .as_array()
        .and_then(|menu| menu.iter().find(|item| item["label"] == "Rename"))
        .cloned();
    assert_eq!(
        rename.as_ref().map(|item| &item["on"]["prompt"]["name"]),
        Some(&json!("title"))
    );
    assert_eq!(
        rename.as_ref().map(|item| &item["on"]["prompt"]["value"]),
        Some(&json!("Swipe me left"))
    );

    let renamed = app
        .post("/gestures/1/rename")
        .with_cookies_from(&first)
        .json(json!({ "title": "Swiped" }))
        .await;
    renamed.assert_redirect_to("/gestures");
    let deleted = app.delete("/gestures/1").with_cookies_from(&renamed).await;
    let shown = app.get("/gestures").with_cookies_from(&deleted).await;
    shown.assert_screen(|screen| {
        screen.message("Deleted “Swiped”").count("item", 2);
    });
    assert_eq!(screen(&shown)["message_action"]["label"], "Undo");

    let restored = app.post("/gestures/restore").with_cookies_from(&shown).await;
    app.get("/gestures")
        .with_cookies_from(&restored)
        .await
        .assert_screen(|screen| {
            screen.message("Restored “Swiped”").count("item", 3);
        });
    Ok(())
}

#[laravel::test]
async fn the_phones_pickers_say_they_need_the_phone_in_a_browser(app: Application) -> laravel::Result<()> {
    app.get("/phone").await.assert_screen(|screen| {
        screen
            .title("The phone")
            .taps("Pick a file", "/phone/file")
            .taps("Pick a phone number", "/phone/contact")
            .value("awake", false)
            // ...and the example plugin's row, which asks again as the phone's battery saver changes.
            .sees("Battery saver")
            .sees("Open Gallery in the app to see");
    });
    let phone = app.get("/phone").await;
    assert_eq!(
        phone.json()["reload_on"],
        json!([laranative_plugin_battery_saver::CHANGED])
    );
    // Here there's no phone to ask...
    let asked = app.post("/phone/file").json(json!({})).await;
    asked.assert_redirect_to("/phone");
    app.get("/phone")
        .with_cookies_from(&asked)
        .await
        .assert_screen(|screen| {
            screen.message("That needs the phone: open Gallery in the app.");
        });
    Ok(())
}

#[laravel::test]
async fn out_and_about_says_where_the_phone_went_and_how_long_it_was_away(app: Application) -> laravel::Result<()> {
    app.get("/outside").await.assert_screen(|screen| {
        screen
            .title("Out and about")
            .value("follow", false)
            .value("at", "20:30")
            .sees("Go somewhere else, and come back")
            .sees("Open Gallery in the app for reminders.")
            .taps("Read the leaflet", "/outside/leaflet");
    });
    let screen = app.get("/outside").await;
    assert_eq!(
        screen.json()["reload_on"],
        json!([laranative::geolocation::MOVED, laranative::system::RESUMED])
    );

    // The phone says it moved, twice, and that its owner came back...
    let fix = |longitude: f64| json!({ "timestamp": 1, "coords": { "latitude": -36.8485, "longitude": longitude, "accuracy": 4.6 } });
    for (name, payload) in [
        (laranative::geolocation::MOVED, fix(174.7622)),
        (laranative::geolocation::MOVED, fix(174.7631)),
        (laranative::system::RESUMED, json!({ "seconds": 42 })),
    ] {
        app::http::handlers::outside::note(&laranative::NativeEvent {
            name: name.to_owned(),
            payload,
        })
        .await?;
    }
    app.get("/outside").await.assert_screen(|screen| {
        screen
            .sees("-36.8485, 174.7631")
            .sees("2 so far, to within 5 m")
            .sees("For 42 seconds");
    });

    // Here there's no phone to remind anyone with...
    let asked = app
        .post("/outside/remind")
        .json(json!({ "often": "monday", "at": "09:00" }))
        .await;
    app.get("/outside")
        .with_cookies_from(&asked)
        .await
        .assert_screen(|screen| {
            screen.message("That needs the phone: open Gallery in the app.");
        });
    Ok(())
}
