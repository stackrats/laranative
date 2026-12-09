# Notebook

Shared notes, built with Laravel Rust and LaraNative: rich text that several people write on
several phones, at the same time or offline, and that comes together by itself. Every screen is
native, the editor too, drawn by Jetpack Compose on Android and SwiftUI on iOS.

- **Write** with bold, italic, underline and strikethrough, headings, and bulleted and numbered
  lists. A note saves as you type.
- **Together**: open the same note on two phones and each sees the other's typing within a few
  seconds. Edits made at the same moment both stay, as they do in Google Docs.
- **Offline**: a note saves on the phone, and says so. It syncs once the server's in reach again,
  and the other phones' edits made meanwhile merge with it.
- **No server needed**: without one, the notes stay on the phone.

## Try it

Run `laranative dev` here and connect LaraNative Dev, as for any app. [First-time
setup](../../README.md#get-started)

To sync, the same app is the server. On the computer, give it a key and serve it where phones can
reach it:

```sh
echo NOTEBOOK_KEY=pick-a-long-secret >> .env
cargo run -- serve --host 0.0.0.0 --port 8011
```

Then, on each phone, open **Settings** and enter the server (`http://<computer's address>:8011`)
and the key.

To be another phone from the computer, use a second copy of the app, with a database of its own:
`note:append <id> "A line" --server http://127.0.0.1:8011 --key …` syncs the note, adds the
line, and syncs again. On the server, `note:list` and `note:read <id>` show what it has.

## How it works

Each note is a document kept as [Yjs](https://yjs.dev) keeps one, through
[Yrs](https://github.com/y-crdt/y-crdt): its rich text, as a delta, and the history of edits that
made it. LaraNative's `sync` feature does the rest:

| Where | What | LaraNative |
| --- | --- | --- |
| Phone | The editor, which sends its delta as the person types | `view::rich_text`, `.save(…)` |
| Phone | The least edit that turns the note into what was typed, kept on the phone | `sync::open`, `edit_rich_text` |
| Phone | Sending what the server hasn't got, and taking what this phone hasn't | `sync::sync`, `sync::watch` |
| Phone | The open note reloading as others' edits arrive | `sync::CHANGED`, `reload_on` |
| Server | One route for every phone, behind the notebook's key | `sync::exchange` |

Edits are kept, never overwritten, so they merge in any order, on any phone, with the same result.
The server keeps each note's edits merged into one, now and then, so they don't pile up.

The app runs inside each phone, with its own SQLite database. `laranative run android
--native-only` builds it with no WebView at all.
