# Forms

A screen's inputs make a form: a submit sends their values to a route as JSON, and the route validates and redirects as it would on the web. This page covers sending a form, every kind of input, validation errors, prompts, confirmations, and messages with Undo.

## Sending a form

A screen with a field, and a button that submits it:

```rust
Screen::new("New task")
    .child(section([field("title").label("Title").placeholder("What to do")]))
    .child(button("Add", submit("/tasks")).full_width())
```

```html
<screen title="New task">
    <section>
        <field name="title" label="Title" placeholder="What to do"/>
    </section>
    <button full-width submit="/tasks">Add</button>
</screen>
```

The route validates what it's sent, as any Laravel route does, and redirects:

```rust title="src/http/handlers/tasks.rs"
#[laravel::input]
#[validate(anyone)]
pub struct NewTask {
    #[validate(required, max_length(200))]
    title: String,
}

pub async fn store(session: Session, Valid(form): Valid<NewTask>) -> laravel::Result<Redirect> {
    let task = create!(Task {
        uuid: laravel::str::uuid().to_string(),
        title: form.title,
        done: false,
    })
    .await?;
    session.flash("status", format!("Added “{}”", task.title));
    Ok(Redirect::to("/tasks"))
}
```

`#[validate(anyone)]` says who may submit the form: anyone who can reach the route. Laravel has every form say, and `authenticated` is the other usual answer. Its middleware has trimmed the text already.

A submit sends every input on the screen, each as its name, with `POST` unless it says another method. The phone's requests are the app's own, so they pass Laravel's CSRF check with nothing to add.

| Input | Sends |
| --- | --- |
| A field | Its text |
| Rich text | Its delta, as JSON text |
| A switch, a checkbox | `true` or `false` |
| A picker, segments, radio buttons | The chosen value |
| Chips | A list of the values that are on; with `single`, one value |
| A slider, a stepper | A number |
| A date | ISO 8601 text, in the phone's own time: `2026-12-08`, `14:30` or `2026-12-08T14:30` |
| Named tabs, a named pager | The tab showing, or the page's number from 0 |

An input with nothing chosen sends `""`, which Laravel's `ConvertEmptyStringsToNull` middleware makes `null`, as it does a blank field's, so read it as an `Option`. Laravel Rust reads dates as `jiff::civil::Date`, `Time` and `DateTime`.

## Text fields

```rust
field("email").label("Email").email().placeholder("ada@example.com")
```

```html
<field name="email" label="Email" email placeholder="ada@example.com"/>
```

A field has a `label`, a `value` to start with, a `placeholder` while it's empty, and an `error`. Its kind sets the keyboard:

| Builder | Template | For |
| --- | --- | --- |
| `.email()` | `email` | An email address, with the keyboard for one |
| `.number()` | `number` | A number, with the number pad |
| `.phone()` | `phone` | A phone number, with the dial pad |
| `.url()` | `url` | A web address, with no capitals or corrections as it's typed |
| `.password()` | `password` | A sign-in password: hidden, and the phone's password manager may fill and save it |
| `.secret()` | `secret` | A secret that isn't a sign-in password, such as an API token: hidden, not marked for the password manager, and emptied once its form is sent |
| `.multiline()` | `multiline` | Several lines |

iOS may still offer to save any hidden field as a password.

Each field carries its name as its test ID (Android's resource ID, iOS's accessibility identifier), so a walk-through on the phone finds it by its name, whatever its label says.

## Rich text

```rust
rich_text("story").placeholder("What happened?")
```

```html
<richtext name="story" placeholder="What happened?"/>
```

Rich text the person writes and formats, with a toolbar: bold, italic, underline, strikethrough, headings and lists. Its value is a delta, in Quill's format:

```json
[{ "insert": "Milk", "attributes": { "bold": true } }, { "insert": "\n", "attributes": { "list": "bullet" } }]
```

A submit sends it as the delta's JSON text, which a JSON body's string trimming leaves alone. With an action, it saves by itself as the person types, a moment after they stop, quietly, one save at a time:

```rust
rich_text("body")
    .value(note.rich_text("body"))
    .placeholder("Start writing…")
    .save(submit(format!("/notes/{id}")).method("PUT"))
```

```html
<richtext name="body" placeholder="Start writing…" submit="/notes/{{ id }}" method="put"/>
```

When the screen loads again, it keeps what's been typed since the last save. [Shared documents](shared-documents.md) keeps rich text that several people edit at once.

## Switches and choices

```rust
toggle("digest", "Weekly digest", true).subtitle("Every Monday")
checkbox("terms", "I agree to the terms", false)
```

```html
<toggle name="digest" checked subtitle="Every Monday">Weekly digest</toggle>
<checkbox name="terms">I agree to the terms</checkbox>
```

Pickers, segments, radio buttons and chips each offer choices: a value to send, and what it says.

```rust
select("size", [choice("s", "Small"), choice("m", "Medium"), choice("l", "Large")]).label("Size").value("m")
segmented("range", [choice("day", "Day"), choice("week", "Week"), choice("month", "Month")]).value("week")
radio("plan", [
    choice("free", "Free").subtitle("Three notes"),
    choice("pro", "Pro").subtitle("As many as you like"),
]).value("free")
chips("tags", [choice("work", "Work"), choice("home", "Home"), choice("travel", "Travel").icon("star")]).selected(["home"])
```

```html
<select name="size" label="Size" value="m">
    <choice value="s">Small</choice>
    <choice value="m">Medium</choice>
    <choice value="l">Large</choice>
</select>
<segmented name="range" value="week">
    <choice value="day">Day</choice>
    <choice value="week">Week</choice>
    <choice value="month">Month</choice>
</segmented>
<radio name="plan" value="free">
    <choice value="free" subtitle="Three notes">Free</choice>
    <choice value="pro" subtitle="As many as you like">Pro</choice>
</radio>
<chips name="tags" selected="home">
    <choice value="work">Work</choice>
    <choice value="home">Home</choice>
    <choice value="travel" icon="star">Travel</choice>
</chips>
```

| Input | What it is |
| --- | --- |
| `select` | One of a list, shown as a menu. Takes a `label`, a `placeholder` while nothing's chosen, and an `error` |
| `segmented` | A few choices side by side, one on: iOS's segmented control, Android's segmented buttons. The first is on unless `value` says |
| `radio` | One of a list, each a row with room for a subtitle: radio buttons on Android, a checkmark on iOS. Takes an `error` |
| `chips` | Chips to filter by, any number on. `selected` takes several values, comma-separated in a template. With `single`, one at most |

A choice can have an `icon`, and a `subtitle` where there's room (a radio button's).

## Numbers and dates

```rust
slider("distance", 0.0, 50.0).value(25.0).step(1.0).label("Distance").unit(" km")
stepper("guests", "Guests", 2).range(1, 8)
date("day").label("Day").value("2026-12-08")
date("at").label("At").time().value("14:30")
date("starts").label("Starts").date_time().min("2026-01-01T00:00")
```

```html
<slider name="distance" min="0" max="50" value="25" step="1" label="Distance" unit=" km"/>
<stepper name="guests" value="2" min="1" max="8">Guests</stepper>
<date name="day" label="Day" value="2026-12-08"/>
<date name="at" label="At" time value="14:30"/>
<date name="starts" label="Starts" date-time min="2026-01-01T00:00"/>
```

- A slider starts at its `min` unless `value` says. `step` keeps it to multiples, such as whole numbers with 1. Its `label` shows above it with the number it's at, and `unit` is written straight after the number, so ` km`, with its space, reads `5 km`.
- A stepper is a whole number, with − and + buttons, kept within `min` and `max` (given together) and moving by `step`.
- A date uses the phone's own pickers, for a date, a time (`time`) or both (`date-time`), between `min` and `max`, written as it sends them. It takes an `error`.

## Acting as they change

An input with an action runs it as soon as it changes, a slider's once it's let go, rather than waiting for a button. The action sends the screen's values, this input's among them:

```rust
toggle("awake", "Keep the screen on", awake).on(submit("/phone/awake"))
```

```html
<toggle name="awake" checked="{{ awake }}" submit="/phone/awake">Keep the screen on</toggle>
```

```rust title="src/http/handlers/phone.rs"
pub async fn keep_awake(session: Session, request: Request) -> laravel::Result<Redirect> {
    let values: Map<String, Value> = request.json()?;
    let on = values.get("awake").and_then(Value::as_bool).unwrap_or(false);
    let _ = laranative::system::keep_awake(on).await;
    session.put("awake", on);
    Ok(Redirect::to("/phone"))
}
```

## Validation errors

When validation fails, the route answers with the errors, and the phone puts each field's first message under it. The screen stays as it was, with what was typed. There's nothing to write for it.

Fields, rich text, pickers, radio buttons and dates show errors. To set one yourself:

```rust
field("name").label("Name").error("That name's taken")
```

```html
<field name="name" label="Name" error="That name's taken"/>
```

Templates have `old()` and `error()`, as a page's view does, for a screen that a redirect back reaches with errors in the session. Gallery's New note sheet uses them:

```html
<field name="title" label="Title" value="{{ old('title') }}" error="{{ error('title') }}"/>
```

## Prompts

A prompt asks for some words before a submit goes ahead, in an alert with a field: Android's `AlertDialog`, and an alert with a text field on iOS. The answer is sent as its name, with the screen's own values.

```rust
item("Groceries").on(
    submit("/notes/1/rename").prompt(prompt("Rename the note", "title").value("Groceries").button("Rename")),
)
```

```html
<item submit="/notes/1/rename" prompt="Rename the note" prompt-name="title"
      prompt-value="Groceries" prompt-button="Rename">Groceries</item>
```

| Builder | Template | What it does |
| --- | --- | --- |
| `prompt("Rename the note", "title")` | `prompt="Rename the note" prompt-name="title"` | The question, and the name the answer is sent as |
| `.message("Its new name")` | `prompt-message="Its new name"` | More about what's asked, under the question |
| `.placeholder("Title")` | `prompt-placeholder="Title"` | What the field says while it's empty |
| `.value("Groceries")` | `prompt-value="Groceries"` | What's in the field to start with |
| `.button("Rename")` | `prompt-button="Rename"` | The button that goes ahead: the phone's own OK, in its language, unless it says |

A prompt makes a quick way to add something, with no screen of its own. Notebook's floating button adds a task:

```rust
Screen::new("Tasks").floating(
    "add",
    "New task",
    submit("/tasks").prompt(prompt("New task", "title").placeholder("What to do").button("Add")),
)
```

## Confirmations

An action can ask first:

```rust
button("Leave", visit("/elsewhere").confirm("Leave this quest?", "Leave"))
button("Delete", submit("/notes/1").method("delete").confirm_destructive("Delete it?", "It can't be undone.", "Delete"))
```

```html
<button visit="/elsewhere" confirm="Leave this quest?" confirm-button="Leave">Leave</button>
<button submit="/notes/1" method="delete" confirm="Delete it?" confirm-message="It can't be undone."
        confirm-button="Delete" destructive>Delete</button>
```

A destructive question has a red button, and says what's lost: in a template, `destructive` needs a `confirm-message`, and only a destructive question has one. The button is the phone's own OK, in its language, unless `confirm-button` says otherwise.

## Messages, and Undo

A screen's message is a short note as it appears, such as a status the last request flashed. A button on it, such as Undo after a delete, keeps it showing a little longer. It's the snackbar on Android and a toast on iOS.

```rust title="src/http/handlers/rows.rs"
pub async fn destroy(Params(Id { id }): Params<Id>, session: Session) -> Redirect {
    // ...delete the row, keeping it for Undo...
    session.flash("status", format!("Deleted “{}”", deleted.title));
    session.flash("undo", true);
    Redirect::to("/rows")
}
```

```html title="resources/views/rows.html"
<screen title="Rows" message="{{ session('status') }}">
    {% if session('undo') %}
    <message-action label="Undo" submit="/rows/restore"/>
    {% endif %}
    {# ...the rows... #}
</screen>
```

In Rust: `.message(..)` and `.message_action("Undo", submit("/rows/restore"))`. A message's button shows only with a message.

From code that isn't a screen's, such as a listener, `laranative::dialog::toast("Saved")` shows a short message too: [Native features](native-features.md#dialogs).
