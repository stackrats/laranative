# Lists and search

Long lists, search, grids, and what a person does with a row: swipe it, press and hold it, pull to refresh. This page covers each, with the empty state for when there's nothing to show.

## Search

A search field sits under the screen's title: Material's search field on Android, and `.searchable` on iOS.

```rust
Screen::new("Lists").search(search("q").placeholder("Find a waypoint").value(q.clone()))
```

```html
<search name="q" placeholder="Find a waypoint" value="{{ q }}"/>
```

A moment after the person stops typing, or when they press the keyboard's search key, the screen loads again with what's typed in its query string, as `?q=`. The rest of the query string is kept, from its first page, and the screen starts at its top. What's typed stays as it is.

So the route reads its query, as a search page would:

```rust title="src/http/handlers/lists.rs"
#[laravel::query]
pub struct Find {
    q: Option<String>,
    page: Option<usize>,
}

pub async fn lists(Query(Find { q, page }): Query<Find>) -> laravel::Result<Screen> {
    let q = q.unwrap_or_default().trim().to_owned();
    // ...find the rows for `q`, and this page of them...
    screen("lists", data! { q, rows, more })
}
```

## More as you scroll

A section's `more` is where its next rows are, such as the next page's URL. As it's scrolled to its end, the phone loads that, and adds the rows of the same section there (the one with the same key, or else in the same place) to these. Everything else stays as it is. The last page has no `more`, so loading stops.

```html title="resources/views/lists.html"
<section key="waypoints" title="{{ found }} waypoints" more="{{ more }}">
    {% for row in rows %}
    <item key="{{ row }}" icon="place">{{ row }}</item>
    {% endfor %}
</section>
```

```rust
section(rows).title(format!("{found} waypoints")).more(more)
```

`more` is the next page's URL, with the search kept in it, or empty on the last page:

```rust
let more = if found.len() > page * PER_PAGE {
    format!("/lists?q={}&page={}", encode(&q), page + 1) // `encode` makes `q` fit a query string
} else {
    String::new()
};
```

Gallery's Lists screen, in `examples/gallery`, has the whole of it.

## Grids

```rust
grid(photos.iter().map(|photo| {
    image(format!("/photos/{photo}.png"))
        .aspect(1.0)
        .corner(8.0)
        .alt(format!("Photo {photo}"))
        .on(visit(format!("/lists/photos/{photo}")))
}))
.columns(3)
.spacing(4.0)
```

```html
<grid columns="3" spacing="4">
    {% for photo in photos %}
    <image src="/photos/{{ photo }}.png" aspect="1" corner="8" alt="Photo {{ photo }}" visit="/lists/photos/{{ photo }}"/>
    {% endfor %}
</grid>
```

A grid lays its parts out a row at a time, two across unless `columns` says, each row drawn as it scrolls in. Images take an action, so a grid of photos opens each one; give each an `alt`, for screen readers.

## Swipe actions

```rust
item(task.title.clone()).swipe([
    menu_item("Delete", submit(format!("/tasks/{}", task.uuid)).method("delete")).icon("delete").danger(),
    menu_item("Done", submit(format!("/tasks/{}/done", task.uuid))).icon("check"),
])
```

```html
<item>
    {{ task.title }}
    <swipe>
        <menu-item icon="delete" danger submit="/tasks/{{ task.uuid }}" method="delete">Delete</menu-item>
        <menu-item icon="check" submit="/tasks/{{ task.uuid }}/done">Done</menu-item>
    </swipe>
</item>
```

Swiping a row from right to left reveals its actions, as Mail's are. A full swipe runs the first; on Android, a full swipe the other way runs the second. The row moves with the finger on the phone, and the app hears only the action chosen.

## Menus

```rust
item(row.title.clone()).menu([
    menu_item("Pin", submit(format!("/rows/{}/pin", row.id))).icon("star"),
    menu_item("Delete", submit(format!("/rows/{}", row.id)).method("delete")).icon("delete").danger(),
])
```

```html
<item>
    {{ row.title }}
    <menu>
        <menu-item icon="star" submit="/rows/{{ row.id }}/pin">Pin</menu-item>
        <menu-item icon="delete" danger submit="/rows/{{ row.id }}" method="delete">Delete</menu-item>
    </menu>
</item>
```

Pressing and holding a row opens its menu: a context menu on iOS, a menu on Android. A menu item can ask for words first, as Gallery's Rename does: [Prompts](forms.md#prompts). For a menu on a button of its own, see [Menus](components.md#menus).

## Pull to refresh

```rust
Screen::new("Tasks").refreshable()
```

```html
<screen title="Tasks" refreshable>
```

Pulling the screen down loads it again. While you work on the app in LaraNative Dev, every screen loads again when it's pulled down, whether it's `refreshable` or not.

## Rows that move

Give rows keys, such as their records' ids, and when the screen loads again, rows that were added slide in, deleted ones slide out, and moved ones move:

```html
{% for row in rows %}
<item key="row-{{ row.id }}" detail="{{ 'Pinned' if row.pinned }}">{{ row.title }}</item>
{% endfor %}
```

[Keys and animation](native-screens.md#keys-and-animation)

## Empty states

```html
{% if not rows %}
<empty icon="search" title="Nothing found" message="Nothing's called “{{ q }}”."/>
{% endif %}
```

```rust
if rows.is_empty() {
    screen.child(empty("Nothing to do").icon("check").message("Tap + to add a task."))
} else {
    screen.child(section(rows))
}
```

## Lists that change by themselves

A screen showing rows that arrive from elsewhere, such as a synced table, loads again when they do, keeping what's been typed:

```rust
Screen::new("Tasks").reload_on(laranative::tables::CHANGED)
```

[Syncing tables](tables.md) and [Events](events.md#screens-that-load-again)
