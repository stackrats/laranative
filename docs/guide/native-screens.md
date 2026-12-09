# Native screens

A route can answer with a native screen, which the phone draws with Jetpack Compose on Android and SwiftUI on iOS. This page covers the two ways to write one, how a tap travels, and what a screen itself can have.

## Builders and templates

A screen is a Rust builder, a Go builder, or a template. All three make the same JSON, which is what the phone draws, and the files in LaraNative's `conformance/` folder hold them to it.

### Builders

Return a `Screen` from a handler, as you'd return a page:

```rust title="src/http/handlers/settings.rs"
use laranative::view::{Screen, button, field, section, submit, text};
use laravel::session::Session;

pub async fn show(session: Session) -> Screen {
    Screen::new("Settings")
        .message(session.get::<String>("status").unwrap_or_default())
        .child(section([
            field("server").label("Server").placeholder("https://notebook.example.com").url(),
            field("key").label("Notebook key").secret(),
        ]).title("Sync"))
        .child(text("Leave the server empty to keep notes on this phone.").caption().muted())
        .child(button("Save", submit("/settings")).full_width())
}
```

```go title="handlers/settings/settings.go"
package settings

import (
	"go.laravel.com/web"
	"laranative.com/go/view"
)

func Show(r *web.Request) *web.Response {
	return view.NewScreen("Settings").
		Child(view.Section(
			view.Field("server").Label("Server").Placeholder("https://notebook.example.com").URL(),
			view.Field("key").Label("Notebook key").Secret(),
		).Title("Sync")).
		Child(view.Text("Leave the server empty to keep notes on this phone.").Caption().Muted()).
		Child(view.Button("Save", view.Submit("/settings")).FullWidth()).
		Response()
}
```

### Templates

Or render a template from `resources/views`, with `laranative::view::screen`:

```rust title="src/http/handlers/settings.rs"
use laranative::view::{Screen, screen};

pub async fn show() -> laravel::Result<Screen> {
    screen("settings", ())
}
```

```html title="resources/views/settings.html"
<screen title="Settings" message="{{ session('status') }}">
    <section title="Sync">
        <field name="server" label="Server" placeholder="https://notebook.example.com" url/>
        <field name="key" label="Notebook key" secret/>
    </section>
    <text caption muted>Leave the server empty to keep notes on this phone.</text>
    <button full-width submit="/settings">Save</button>
</screen>
```

Each element is a builder, named as it is, and each attribute one of its methods. [Templates](templates.md) has the rules, and the template language.

### Which to use

Use whichever reads better. A template suits a screen that's mostly layout, and shares a layout with others; a builder suits one that's built up in code, a row at a time. One app can have both. In Laravel Go, a template is a Go template, `html/template`'s: [LaraNative for Go](go.md#templates).

## How a tap travels

1. A tap's action names one of the app's routes, such as `visit("/places/1")` or `submit("/places")`.
2. The phone sends it to the Laravel app, inside the phone, through the same browser the WebView uses, with the same cookies. Nothing leaves the phone.
3. The route answers as it would on the web: with a screen, a redirect, a page, or validation errors.
4. A screen shows. A redirect is followed, and decides what shows. A page opens in the WebView. Validation errors show under their fields.

A `visit` slides its screen in over this one. A `submit` sends the screen's fields and switches as JSON. A redirect to a screen that's already open goes back to it, and a redirect elsewhere shows in place of the form. [Navigation](navigation.md) has the rest, such as sheets and tabs, and [Forms](forms.md) what a submit sends.

Because a tap is a request, the session is the app's: signing in on a page signs in the screens too.

## The screen

| Builder | Template | What it does |
| --- | --- | --- |
| `Screen::new("Places")` | `<screen title="Places">` | The title, in the top bar |
| `.child(node)`, `.children(nodes)` | Elements inside `<screen>` | The body, which scrolls |
| `.action("add", "Drop a waypoint", submit("/waypoints"))` | `<action icon="add" label="Drop a waypoint" submit="/waypoints"/>` | A button in the top bar. The label is what screen readers say |
| `.floating("add", "New note", visit("/notes/new"))` | `<floating icon="add" label="New note" visit="/notes/new"/>` | The screen's main action, floating over its corner |
| `.refreshable()` | `refreshable` | Pulling the screen down loads it again |
| `.message("Saved")` | `message="{{ session('status') }}"` | A short note as the screen appears, such as a flashed status. Nothing for an empty one |
| `.message_action("Undo", submit("/notes/1/restore"))` | `<message-action label="Undo" submit="/notes/1/restore"/>` | A button on the message |
| `.reload_on(laranative::camera::PHOTO_TAKEN)` | `<reload-on event="LaraNative\Camera\PhotoTaken"/>` | Load again once the app's listeners have handled a native event, keeping what's been typed |
| `.search(search("q"))` | `<search name="q"/>` | A search field under the title: [Lists and search](lists.md#search) |
| `.tab_bar([...])` | `<tab-bar>` | The app's tab bar: [Navigation](navigation.md#tabs) |
| `.dark()`, `.light()` | `dark`, `light` | Always dark, or always light, whatever the phone's theme |
| `.accent("#0d9488")` | `accent="#0d9488"` | The colour of buttons, switches and links. Without one, Android uses the phone's own colours and iOS its blue |
| `.background("#111110")` | `background="#111110"` | The background, with groups and cards a shade lighter (or darker, on a light one) |

Colours are written `#rrggbb`.

## Keys and animation

Give a part a key, such as its record's id, and when the screen loads again the phone sees which keyed parts are the same, which are new and which have gone. It animates them: rows slide in and out, and move to their new places, rather than the screen being drawn anew.

```rust
keyed(format!("task-{}", task.id), item(task.title.clone()))
```

```html
<item key="task-{{ task.id }}">{{ task.title }}</item>
```

Keys are unique among their siblings. A keyed text that's `animated` counts a number to its new value, or cross-fades other text:

```rust
keyed("score", text(score.to_string()).title().animated())
```

```html
<text key="score" title animated>{{ score }}</text>
```

## Images

Images from the app's own routes and `public/` travel with the screen, as the app has no server for the phone to load them from. Images from websites load from the network.

## Mistakes are named

An element or attribute that isn't one, a button with no action, or a tag left open: the screen fails with a 500 that names the line, such as `` line 2: <item> has no `subtitel` ``. Nothing is quietly left out.

Markup from somewhere other than a view becomes a screen with `Screen::from_markup`, which returns the same error, with its `line()`.

## In a browser

Opened in a browser, such as on your computer while developing, a screen shows as a plain page. Handy for checking a route without the phone.
