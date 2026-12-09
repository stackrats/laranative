# Shared documents

Notes that several people edit, on several phones, offline or not, need more than a table: two edits made at once must both survive. This page covers `laranative::sync`, which keeps documents that merge by themselves, with your server in between.

`sync` is Laravel Rust's alone for now.

## How it works

`sync` keeps documents as Yjs does, through Yrs, its Rust port. A document is the edits made to it, kept in the app's database as they come:

- **Edits merge.** Two phones that edit the same note at once, or one offline for a week, end up with both edits, the same on each phone, whichever reaches the server first.
- **Offline first.** An edit is kept on the phone before anything is sent, and `sync::is_waiting` says whether some haven't reached the server yet.
- **Others' edits** arriving dispatch `sync::CHANGED`, so a screen with `reload_on(sync::CHANGED)` shows them, keeping what's being typed.
- **The server** keeps each document's edits, and merges them into one once there are 16. It sends each phone only what it hasn't got, and nothing of its own back.

## Adding it

```sh
laranative plugin add sync
```

It's Rust, in the app itself, on the phone and the server alike: the `sync` feature of the app's `laranative` crate, which `plugin add` turns on in its `Cargo.toml`.

## On the phone

```rust
use laranative::sync::{self, Remote};

// What's typed, kept as the least edit that makes it...
let mut note = sync::open("notes/plan").await?;
note.edit_rich_text("body", &delta).await?;

// ...sent to the server, with what others wrote coming back.
let remote = Remote::new("https://notebook.example.com/api/sync/notes/plan").bearer(key);
sync::sync("notes/plan", &remote).await?;

// While it's open, every few seconds:
sync::watch("notes/plan", remote, Duration::from_secs(120));
```

| Function | What it does |
| --- | --- |
| `sync::open(name)` | The document, made if it's new |
| `note.text(field)`, `note.rich_text(field)` | What a field says: as plain text, or as rich text's delta |
| `note.edit_text(field, text)`, `note.edit_rich_text(field, &delta)` | Changes a field to say this, kept as the least edit that makes it. `true` if it changed |
| `sync::sync(name, &remote)` | Sends what's waiting, and keeps what others wrote |
| `sync::watch(name, remote, duration)` | Syncs every few seconds for a while, as `tables::watch` does |
| `sync::is_waiting(name)` | Whether it has edits the server hasn't had yet |
| `sync::documents(prefix)` | The documents whose names start with `prefix`, such as `notes/` |

## The editor

The rich text editor is native too, with bold, italic, headings and lists, and saves as the person types:

```rust title="src/http/handlers/notes.rs"
pub async fn show(Params(Id { id }): Params<Id>) -> laravel::Result<Screen> {
    let name = format!("notes/{id}");
    let note = sync::open(&name).await?;

    Ok(Screen::new("Plan")
        .reload_on(sync::CHANGED)
        .child(
            rich_text("body")
                .value(note.rich_text("body"))
                .placeholder("Start writing…")
                .save(submit(format!("/notes/{id}")).method("PUT")),
        ))
}
```

The save's route takes the delta, which the editor sends as JSON text, and keeps it:

```rust title="src/http/handlers/notes.rs"
#[laravel::input]
#[validate(anyone)]
pub struct Save {
    #[validate(required, max_length(2_000_000))]
    body: String,
}

pub async fn save(Params(Id { id }): Params<Id>, Valid(form): Valid<Save>) -> laravel::Result<Response> {
    let Some(delta) = serde_json::from_str::<Value>(&form.body).ok().filter(Value::is_array) else {
        return Ok(laravel::abort(422).into_response());
    };
    let mut note = sync::open(format!("notes/{id}")).await?;
    note.edit_rich_text("body", &delta).await?;
    Ok(Redirect::to(format!("/notes/{id}")).into_response())
}
```

Rich text goes to the route as JSON text because a JSON body's strings are trimmed by Laravel's `TrimStrings`, which would take the newlines that end its lines.

## On the server

One route answers every phone, behind your own check of who may edit what: what the phone sent, validated, and what it lacks in return.

```rust title="src/http/handlers/api.rs"
#[laravel::input]
#[validate(anyone)]
pub struct Exchange {
    #[validate(required, max_length(100_000))]
    state_vector: String,
    #[validate(max_length(20_000_000))]
    update: Option<String>,
}

pub async fn sync(Params(Id { id }): Params<Id>, Valid(request): Valid<Exchange>) -> laravel::Result<Response> {
    let request = sync::Exchange { state_vector: request.state_vector, update: request.update };
    Ok(Json(sync::exchange(&format!("notes/{id}"), request).await?).into_response())
}
```

Documents are kept in a table of LaraNative's own, `laranative_sync`, on the phone and the server, made the first time it's needed. For MySQL, make it in a migration with `laranative::sync::migrate(tx)`.

Notebook, in LaraNative's `examples/`, has it all: shared notes, the editor, the server's route behind a key, and commands to play another phone from your computer.
