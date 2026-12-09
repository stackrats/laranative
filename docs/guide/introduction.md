# Introduction

LaraNative makes native mobile apps from Laravel Rust or Laravel Go. This page says what that means, and what a LaraNative app is made of.

## Laravel, inside the phone app

Your Laravel app runs inside the phone app, with its own SQLite database. There's no server in between: a tap never leaves the phone. Migrations run as the app starts, a session keeps the person signed in, and queued jobs run in the app's own process.

The same app still deploys to a server, as any Laravel app does. That's where data that several phones share lives: see [Accounts](accounts.md) and [Syncing tables](tables.md).

## Routes answer with native screens

A route answers with a screen, as it would with a page. The phone draws it with its own toolkit: Jetpack Compose (Material 3) on Android, and SwiftUI on iOS. It looks and scrolls like the phone's own apps, with no WebView involved.

```rust title="src/http/handlers/places.rs"
use laranative::view::{Screen, item, section, submit, text, visit};

pub async fn index() -> Screen {
    Screen::new("Places")
        .action("add", "Drop a waypoint", submit("/waypoints"))
        .refreshable()
        .child(text("Where you've been.").muted())
        .child(section([
            item("The waterfall").subtitle("1.2 km north").on(visit("/waypoints/1")),
            item("The lookout").subtitle("3 km east").on(visit("/waypoints/2")),
        ]).title("Nearby"))
}
```

The same screen can be a template in `resources/views`, as a page's view is:

```html title="resources/views/places.html"
<screen title="Places" refreshable>
    <action icon="add" label="Drop a waypoint" submit="/waypoints"/>
    <text muted>Where you've been.</text>
    <section title="Nearby">
        <item subtitle="1.2 km north" visit="/waypoints/1">The waterfall</item>
        <item subtitle="3 km east" visit="/waypoints/2">The lookout</item>
    </section>
</screen>
```

Rust builders, Go builders and templates all make the same screen. [Native screens](native-screens.md) says more.

Screens have what a phone's own apps have: a tab bar whose tabs keep their screens, sheets, search, lists that load as they scroll, grids, swipe actions and menus, pull to refresh, forms with every kind of field, prompts, Undo, Markdown, maps and video.

## A tap is a request

Tapping "The waterfall" visits `/waypoints/1`, one of your routes, and its screen slides in. A button that submits sends the screen's fields to a route, and the redirect that follows decides what shows next, as a form on the web does. Validation errors show under their fields.

So the rest of Laravel works as it always does: middleware, validation, sessions, flashed messages and policies.

## The phone's features

Your Laravel code calls the phone's features, and gets a typed answer:

```rust
laranative::dialog::toast("Saved").await?;
let position = laranative::geolocation::current_position().await?;
if laranative::biometrics::prompt("Open organiser mode").authenticate().await? {
    // It's the owner.
}
```

Alerts, device information, sharing, files, the clipboard, contacts and the calendar are in every app. The camera and microphone are built in and need permissions you enable. Add plugins for scanning, biometrics, location, notifications and push as you need them. [Native features](native-features.md)

## Web pages, when you want them

Some things suit the web: a chart, or a page you already have. An app can have Vue or React pages too, through Inertia, shown in the phone's WebView. Screens and pages link to each other, with one session between them. [Web pages](web-pages.md)

## Laravel Rust and Laravel Go

LaraNative works with Laravel Rust and Laravel Go. The Rust crate is `laranative`, and the Go module is `laranative.com/go`. They have the same features under the same names, and make the same screens. A few things are Rust's alone for now: [LaraNative for Go](go.md) says which.

## Sample apps

LaraNative's repository has these in `examples/`. Each is a good place to copy from.

- **Quest**: a checkpoint quest for teams, on native screens, with nearly every feature: the camera, the scanner, biometrics, a ticking clock, an offline outbox. Its website, for organisers, is Vue.
- **Notebook**: shared rich text notes and a synced task list, which keep working offline.
- **Gallery**: every part a native screen can have, each screen showing what it sends.
- **Notes**: the smallest app with web pages. A Vue page that saves notes, with a toast and an alert.
- **Hello Go**: a Laravel Go app from `laravel new --go`, with a native call, and the server's side of signing phones in and syncing a table.

LaraNative is in beta, and independent of Laravel. “Laravel” is a trademark of Laravel Holdings Inc.
