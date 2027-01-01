# Navigation

Taps move between screens as links do on the web: each action names a route, and what the route answers shows. This page covers the actions, push and replace, back, tabs, sheets, and moving between screens and pages.

## Actions

| Builder | Template | What it does |
| --- | --- | --- |
| `visit("/places/1")` | `visit="/places/1"` | Goes to the route: its screen slides in over this one, or its page opens in the WebView |
| `submit("/places")` | `submit="/places"` | Sends the screen's values to the route as JSON, with `POST`. The redirect that follows decides what shows |
| `back()` | `back` | Back to the screen before |
| `reload()` | `reload` | Loads this screen again |
| `open("https://laranative.com")` | `open="https://laranative.com"` | Opens a website in the phone's browser |

Actions go on buttons, items, cards, images, map pins, menu items, the top bar's buttons, the floating button and a message's button. Inputs take one too, which runs as soon as they change: [Acting as they change](forms.md#acting-as-they-change).

A submit can say its method:

```rust
button("Delete", submit("/notes/1").method("delete")).danger()
```

```html
<button danger submit="/notes/1" method="delete">Delete</button>
```

## Push and replace

Write the route's path, as here, rather than `route!`'s full URL: tests check it as it's written.

A visit opens its screen on top of this one, and back comes back. A submit's redirect goes back to a screen that's already open, or else shows in place of the form. Either can say otherwise:

| Builder | Template | What it does |
| --- | --- | --- |
| `.replace()` | `replace` | Shows what it leads to in place of this screen, rather than on top of it |
| `.push()` | `push` | Opens what it leads to on top of this screen, keeping this one to come back to |
| `.refresh_parent()` | `refresh-parent` | After a redirect, loads the screen below what it leads to again |

```rust
button("Next", visit("/onboarding/2").replace())
```

```html
<button visit="/onboarding/2" replace>Next</button>
```

## Back

The phone's back button and the top bar's arrow go back through the screens, then to the page before them, if the app has pages. A `back()` action does the same from a button.

## Tabs

A tab bar runs along the bottom of the screen: the app's main parts, each a tab with screens of its own, as the phone's own apps have. It's Material's navigation bar on Android, and a `TabView` on iOS.

```rust
Screen::new("Quests").tab_bar([
    tab_item("map", "Quests", "/"),
    tab_item("star", "Leaderboard", "/leaderboard").badge("2"),
    tab_item("settings", "Settings", "/settings"),
])
```

```html
<screen title="Quests">
    <tab-bar>
        <tab-item icon="map" url="/">Quests</tab-item>
        <tab-item icon="star" url="/leaderboard" badge="2">Leaderboard</tab-item>
        <tab-item icon="settings" url="/settings">Settings</tab-item>
    </tab-bar>
</screen>
```

- **Each tab keeps its own screens**, and where they were scrolled to, while another shows.
- **Tapping the tab that's showing** goes back to its first screen. On Android, back on another tab's first screen goes to the first tab.
- **The bar shows on the screens that have it**, so give it to every screen that's part of a tab: a template's layout does that for all of them. A screen without it, such as an editor, covers it.
- **The tab showing** is the one whose URL the screen's path is, or is under. Mark it `selected` where the path doesn't say, such as a quest at `/quests/3` that belongs to the tab at `/`.
- **A badge** is a number or a word on the tab's icon. An empty one isn't there.

To go to a tab from a button, as tapping the tab does, give the action `tab`:

```rust
button("See the leaderboard", visit("/leaderboard").tab())
```

```html
<button visit="/leaderboard" tab>See the leaderboard</button>
```

It goes to the tab whose first screen is at the URL, with its screens as they were left.

## Sheets

A sheet opens a screen over this one: a form to fill in, say. It's a bottom sheet on Android and a sheet on iOS, with a Close button.

```rust
Screen::new("Navigation").floating("add", "New note", visit("/navigation/new").sheet())
```

```html
<floating icon="add" label="New note" visit="/navigation/new" sheet/>
```

- **Screens it leads to open in it**, and back goes back in it first.
- **Swiping it down, or Close, closes it.**
- **A form in it whose redirect leads to a screen under it closes it**, and that screen shows loaded again. A redirect elsewhere closes it, and opens over the screen under it.

So a "New note" sheet needs nothing special. Its form submits, and its route redirects back to the notes:

```html title="resources/views/notes/new.html"
{% extends "layouts.sheet" %}

{% block title %}New note{% endblock %}

{% block body %}
    <section>
        <field name="title" label="Title" placeholder="What to remember"/>
    </section>
    <button full-width submit="/notes">Add</button>
{% endblock %}
```

```rust title="src/http/handlers/notes.rs"
pub async fn store(session: Session, Valid(form): Valid<NewNote>) -> laravel::Result<Redirect> {
    let note = create!(Note { title: form.title }).await?;
    session.flash("status", format!("Added “{}”", note.title));
    Ok(Redirect::to("/notes"))
}
```

The sheet closes, and the notes under it load again with the new one, and the message.

A sheet's screens are best without the tab bar: Gallery's `layouts.sheet` leaves it out ([Layouts](templates.md#layouts)).

## While a screen loads

A sheet, and a tab not yet opened, show at once, with a placeholder until their screen arrives. Nothing to write for it.

## Screens and pages

A visit to a route that answers with a web page opens the page in the WebView. A page's link to a route that answers with a screen shows the screen, Inertia visits included. The session is the same on both. [Web pages](web-pages.md)

## Links in text

A Markdown text's links work as visits: a link to one of the app's paths opens its screen, and a website's opens the browser. [Markdown](components.md#markdown)

## Links from outside

A link to the app's website, or in the app's own scheme, can open the app at its path, as a visit. [Links that open the app](links.md)

## Testing navigation

`taps` checks where a part leads, and `opens_sheet` that it opens a sheet:

```rust
app.get("/navigation").await.assert_screen(|screen| {
    screen
        .taps("About", "/about")
        .opens_sheet("New note", "/navigation/new");
});
```

[Testing](testing.md)
