# Your first app

Create an app, see it on your phone, and give it a screen of your own. It takes a few minutes, once [the tools are installed](installation.md).

## Create it

```sh
laranative new my-app --identifier com.example.myapp
cd my-app
```

`laranative new` downloads the official Laravel Rust skeleton and installs LaraNative into it. The app runs on SQLite, with a fresh `APP_KEY`, so it needs no database server. Its first route, `/`, answers with a native screen.

| Option | What it does |
| --- | --- |
| `--identifier com.example.myapp` | The app's ID. The stores make it permanent, so choose your own before publishing: without it, the app is `com.example.myapp` |
| `--starter` | The starter kit: Tasks and Account tabs, signing in to your server and syncing with it. [The starter kit](#the-starter-kit) |
| `--name "My App"` | The name under its icon. Without it, the folder's name |
| `--go` | A Laravel Go app, made with Laravel's CLI. [LaraNative for Go](go.md) |
| `--vue`, `--react` | Web pages too, through Inertia. [Web pages](web-pages.md) |

Already have a Laravel Rust or Laravel Go app? Run `laranative install --identifier com.example.myapp` in its folder instead.

### The starter kit

```sh
laranative new my-app --starter --identifier com.example.myapp
```

The starter kit is an app that's ready to build on, with a tab bar and two tabs:

- **Tasks**: the phone's tasks, in its own SQLite, offline too. Tap + to add one, tap one to tick it done, and swipe it away to delete it. Once the phone's signed in, they're kept in step with your server, on every phone the person signs in on. [Syncing tables](tables.md)
- **Account**: signing in to your server with an email and password, then who's signed in and a Sign out button. [Accounts](accounts.md)

Your server is the same app, deployed: `src/routes/api.rs` has the routes phones sign in to and sync with. The phone signs in to `NATIVE_SERVER_URL` from `.env`, built into the phone app ([Your own settings](settings.md#your-own-settings-on-the-phone)). It starts as `APP_URL`, the server on your computer, which the Android emulator reaches at `10.0.2.2`. To try it:

```sh
cargo run -- migrate:fresh --seed      # the server's database, with test@example.com, password `password`
cargo run                              # the server
laranative run android --native-only   # the phone app, in another terminal: sign in on its Account tab
```

On a physical phone, set `NATIVE_SERVER_URL` to the HTTPS address of your test server. The starter's sign-in and sync requests use this address independently of the encrypted preview connection. Use test accounts and test data for local development.

`laranative new my-app --go --starter` makes the same app in Laravel Go, with its screens as Go templates. Its server needs a Postgres or MySQL database, which you give it as you run it, so the app on your phone keeps its own SQLite:

```sh
DATABASE_URL=postgres://postgres@127.0.0.1/laravel go run . migrate:fresh --seed
DATABASE_URL=postgres://postgres@127.0.0.1/laravel go run . serve
```

Run the Go starter's tests with `go test ./...` and set `DATABASE_URL` to a disposable Postgres database.

## See it on your phone

```sh
laranative dev
```

The dev console opens in your browser. On your Android phone:

1. Install [LaraNative Dev from Google Play](https://play.google.com/store/apps/details?id=com.laranative.dev). For CLI 0.4.2, check that the phone has [LaraNative Dev 0.1.5 or later](installation.md#laranative-dev-for-your-phone).
2. In LaraNative Dev, tap **Scan QR code** and scan **Connect** in the console.
3. Check the address on the phone. Tap **Connect** only if you started that server yourself.

Your app opens on the phone. Keep the phone on the same Wi-Fi as your computer, or [plug it in](dev-mode.md#over-usb). [Dev mode](dev-mode.md) has the details.

## Change the first screen

The first screen is `src/http/handlers/welcome.rs`:

```rust title="src/http/handlers/welcome.rs"
use laranative::view::{Screen, button, item, open, section, text};

pub async fn show() -> Screen {
    Screen::new("Welcome")
        .child(text("Your Laravel app, on your phone").headline())
        .child(
            text(format!(
                "Laravel Rust {}, running inside the app with its own SQLite database. This screen is \
                 src/http/handlers/welcome.rs: change it and save.",
                laravel::VERSION
            ))
            .muted(),
        )
        .child(
            section([
                item("Native screens")
                    .subtitle("Routes answer with screens that Compose and SwiftUI draw")
                    .icon("phone"),
                item("The phone's features")
                    .subtitle("laranative plugin add camera")
                    .icon("camera"),
            ])
            .title("What's here"),
        )
        .child(
            button(
                "LaraNative's guide",
                open("https://laranative.com/docs"),
            )
            .full_width(),
        )
}
```

Change the headline and save. `laranative dev` rebuilds the app and restarts it, and the screen on the phone loads again.

## Add a screen

A list of places, written as a template. First the handler, which renders the view `places` with the data it needs:

```rust title="src/http/handlers/places.rs"
use laranative::view::{Screen, screen};
use laravel::view::data;

pub async fn index() -> laravel::Result<Screen> {
    let places = vec!["The waterfall", "The lookout", "The old mill"];

    screen("places", data! { places })
}
```

Add it to `src/http/handlers/mod.rs` with `pub mod places;`, and give it a route:

```rust title="src/routes/web.rs"
use crate::http::handlers::places;

// ...in `routes`:
route.get("/places", places::index);
```

The template is a view, as a page's is:

```html title="resources/views/places.html"
<screen title="Places">
    <section title="Nearby">
        {% for place in places %}
        <item icon="place" visit="/places/{{ loop.index }}">{{ place }}</item>
        {% endfor %}
    </section>
</screen>
```

Then link to it from the welcome screen, with an item that visits it:

```rust
item("Places").icon("map").on(visit("/places")),
```

(`visit` joins the `use laranative::view::{…}` line.) Save, tap **Places** on the phone, and the new screen slides in. [Templates](templates.md) and [Components](components.md) say what else a screen can hold.

## Test it

Tests check a screen as Laravel's check a page:

```rust title="tests/places.rs"
use laranative::testing::AssertScreen;
use laravel::testing::prelude::*;

#[laravel::test]
async fn places_are_listed(app: Application) -> laravel::Result<()> {
    app.get("/places").await.assert_screen(|screen| {
        screen.title("Places").count("item", 3).taps("The lookout", "/places/2");
    });
    Ok(())
}
```

`cargo test` runs it, with no phone. [Testing](testing.md)

## Run it as an app of its own

```sh
laranative run android --native-only
```

This builds the app for the connected phone or emulator, installs it and opens it, with no WebView at all: just its native screens. With `--watch`, it keeps running and sends each change as you save. On a Mac with Xcode, `laranative run ios --native-only` runs it on the iPhone simulator. [Building for Android and iOS](building.md)
