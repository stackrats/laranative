# Testing

Tests check a native screen as Laravel's check a page: what it says, what its inputs hold, and where its taps lead. This page covers screen assertions, testing forms and native features, and walk-throughs on a phone.

## Checking a screen

```rust title="tests/settings.rs"
use laranative::testing::AssertScreen;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_settings_screen(app: Application) -> laravel::Result<()> {
    app.get("/settings").await.assert_screen(|screen| {
        screen
            .title("Settings")
            .sees("Weekly digest")
            .value("digest", true)
            .taps("Account", "/account");
    });
    Ok(())
}
```

`assert_screen` checks the response is a native screen, then hands it to you to check:

| Assertion | Checks |
| --- | --- |
| `title("Settings")` | The screen's title |
| `message("Saved")`, `no_message()` | The message it shows as it appears, such as a flashed status, or that it has none |
| `sees("Weekly digest")`, `doesnt_see("Large")` | Text anywhere a person sees it: a text, a title, a label, a subtitle, an error |
| `has("slider")` | That it has a part of this type |
| `count("item", 3)` | How many parts of this type it has |
| `value("size", "m")` | An input's value, as it would send it: `"m"`, `true`, `25.0`, `["home"]`, or `""` with nothing in it |
| `error("name", "Too short")` | The error under an input |
| `taps("Account", "/account")` | Where a part that says this leads when it's tapped: a button, an item, a menu's item, a top bar button, a tab |
| `opens_sheet("New note", "/notes/new")` | That a part that says this opens the screen at the URL in a sheet |
| `json()` | The screen's JSON, as the phone gets it, for anything else |

A failure says what the screen has instead, and shows the screen.

## Testing a form

Send what the phone would send, as JSON, and follow the session to the screen the redirect leads to:

```rust
#[laravel::test]
async fn a_note_is_added_from_the_sheet(app: Application) -> laravel::Result<()> {
    let added = app.post("/navigation/notes").json(json!({ "title": "Call Ada" })).await;
    added.assert_redirect_to("/navigation");

    app.get("/navigation").with_cookies_from(&added).await.assert_screen(|screen| {
        screen.message("Added “Call Ada”").sees("Call Ada");
    });

    app.post("/navigation/notes").json(json!({ "title": "" })).await.assert_status(422);
    Ok(())
}
```

A `422` is what the phone gets when validation fails, and shows under the fields. Send JSON rather than `.form(..)`, which is what a web page sends: Laravel answers a form that fails with a redirect.

## Keys

Rows that are keyed can be checked in order, through `json()`:

```rust
app.get("/gestures").await.assert_screen(|screen| {
    let keys: Vec<&str> = screen.json()["body"][1]["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["row-1", "row-2", "row-3"]);
});
```

## The phone's features

Tests run with no phone, so every native call returns `Error::Unavailable`. A handler that calls one should get on without it, as on a server:

```rust
match laranative::system::keep_awake(on).await {
    Ok(()) => {}
    Err(laranative::Error::Unavailable) => session.flash("status", "That needs the phone."),
    Err(error) => session.flash("status", error.to_string()),
}
```

and its test checks what it does then. What the phone does itself, such as the camera, is for a walk-through on a phone.

## Accounts and synced tables

The server's routes are routes like any other: sign in with a JSON post, and sync with the token it gives. (`Value` is `serde_json::Value`.)

```rust
let signed_in = app
    .post("/api/laranative/tokens")
    .json(json!({ "email": "ada@example.com", "password": "password", "device": "Pixel 9" }))
    .await;
signed_in.assert_ok();
let answer: Value = serde_json::from_str(&signed_in.text()).unwrap();
let token = answer["token"].as_str().expect("a token").to_owned();

app.post("/api/sync/tasks")
    .header("authorization", format!("Bearer {token}"))
    .json(json!({ "cursor": 0, "rows": [] }))
    .await
    .assert_ok();
```

Notebook's tests run on SQLite, and on MySQL or Postgres with `LARANATIVE_TEST_DATABASE=mysql://…` (or `postgres://…`).

## In Laravel Go

Laravel Go's tests check a screen's response with its own client:

```go title="tests/feature/welcome_test.go"
func TestTheWelcomeScreenIsNative(t *testing.T) {
	client := tests.New(t)

	client.Get("/").AssertOK().
		AssertHeader("Content-Type", view.ContentType).
		AssertSee("Your Laravel app, on your phone")
}
```

Go has no screen assertions of its own yet.

## Walk-throughs on a phone

To tap through the app on a phone or emulator, [Maestro](https://maestro.mobile.dev) works well: Gallery and Quest have flows in `.maestro/`, the same for Android and iOS. Each field carries its name as its test ID, so a flow finds it as `id: 'title'`, whatever its label says:

```sh
maestro test .maestro/inputs.yaml
```

Maestro can't drive a real iPhone; it drives the iPhone simulator.
