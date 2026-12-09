# Syncing tables

`laranative::tables` keeps a table in step between each phone's SQLite and your server's MySQL or Postgres: offline first, each user's rows alone, and the newer edit winning. This page covers the table, the server's route, the phone's side, and how conflicts, clocks and being offline work out.

## What a synced table has

On the phone and the server alike:

| Column | What it is |
| --- | --- |
| `uuid` | A string, unique: the row's identity everywhere. Make it with `laravel::str::uuid()` as the row's made |
| `updated_at` | Set as the row changes, as a model's timestamps are. The newer edit of a row wins |
| `deleted_at` | Nullable. Delete a row by setting it, so the delete reaches the other phones |

And on the server, two more:

| Column | What it is |
| --- | --- |
| The owner's column, such as `user_id` | Whose row it is |
| `synced_at` | A big integer, indexed: when the server took the row |

Each database's `id` stays its own, so rows refer to each other by their `uuid`s. One migration can make the table for both:

```rust title="database/migrations/2026_12_09_000000_create_tasks_table.rs"
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tasks", |table| {
            table.id();
            table.string("uuid").unique();
            table.string("title");
            table.boolean("done");
            table.big_integer("user_id").nullable().index();
            table.big_integer("synced_at").nullable().index();
            table.timestamp("deleted_at").nullable();
            table.timestamps();
        })
        .await
}
```

## On the server

A route of the app's own, behind its guard ([Accounts](accounts.md)), says whose rows a phone gets, and which columns it may write:

```rust title="src/http/handlers/account.rs"
use laranative::tables;
use laravel::auth::Authenticated;

pub async fn sync_tasks(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<tables::Exchange>> {
    let tasks = tables::table("tasks").owned_by("user_id", user.id).columns(["title", "done"]);
    Ok(Json(tasks.sync(&request).await?))
}
```

- **`owned_by`**: the phone gets only the rows whose column is the owner's, and the rows it sends become theirs.
- **`columns`**: the columns phones may write, and get, beside `uuid`, `updated_at`, `deleted_at` and `created_at`. Anything else a phone sends is left out, as a model's fillable columns are.

Rows the server changes itself, such as an admin's edit, set `synced_at` to `tables::version()`, so the phones get them.

The server answers a page at a time, 500 rows unless `.page_size(..)` says otherwise, and the phone asks until it has them all. A sync that's cut off part way carries on from the page it got to.

Give the table an index on `updated_at`: the phone finds its changes with it.

## On the phone

```rust
// Once, after signing in: keep the table in step from now on.
laranative::tables::keep("tasks", "/api/sync/tasks").await?;

// As a row's saved:
laranative::tables::changed("tasks");

// While a screen shows the table, so others' changes arrive:
laranative::tables::watch("tasks", account.remote("/api/sync/tasks"), Duration::from_secs(120));
```

- **`keep`** keeps a table in step with the signed-in account's server, at its route. It syncs whenever `changed` says it's changed, as the phone comes back online, and, with the `background` plugin, in the background once it's online, even with the app closed. LaraNative's own listener does it; there's nothing to add.
- **`changed`** says a row was saved: the table syncs now if the phone's online, and otherwise once it is.
- **`watch`** syncs the table every few seconds for a while, so others' changes arrive while it's on screen. Each call keeps it going from then.
- **`sync(table, &remote)`** syncs once, now, and says how many rows were `sent` and `received`.
- **`is_waiting(table)`** says whether the phone has changes the server hasn't had yet.

A task screen that does all of it:

```rust title="src/http/handlers/tasks.rs"
pub async fn index(session: Session) -> laravel::Result<Screen> {
    if let Some(account) = account::current().await.ok().flatten() {
        tables::watch("tasks", account.remote("/api/sync/tasks"), Duration::from_secs(120));
    }
    let rows: Vec<Node> = Task::listed()
        .await?
        .into_iter()
        .map(|task| keyed(task.uuid.clone(), item(task.title.clone()).on(submit(format!("/tasks/{}/done", task.uuid)))))
        .collect();

    Ok(Screen::new("Tasks")
        .refreshable()
        .reload_on(tables::CHANGED)
        .message(session.get::<String>("status").unwrap_or_default())
        .child(section(rows)))
}

pub async fn done(Params(Uuid { uuid }): Params<Uuid>) -> laravel::Result<Redirect> {
    if let Some(mut task) = Task::by_uuid(&uuid).await? {
        let done = !task.done;
        update!(task { done: done, updated_at: laravel::now() }).await?;
        tables::changed("tasks");
    }
    Ok(Redirect::to("/tasks"))
}
```

Rows that arrive dispatch `tables::CHANGED`, with the table's name, so a screen with `reload_on(tables::CHANGED)` shows them, keeping what's being typed.

The phone's record of each table's sync is a table of LaraNative's own, made the first time it's needed, or by `tables::migrate` in a migration: [The table](accounts.md#the-table).

## Deleting

Delete a synced row by setting its `deleted_at` (and its `updated_at`), so the delete reaches the other phones, and leave such rows out of what screens show:

```rust
update!(task { deleted_at: Some(laravel::now()), updated_at: laravel::now() }).await?;
tables::changed("tasks");
```

## Conflicts

A sync sends the rows the phone changed since it last sent them, and keeps the rows the server changed since it last asked, unless the phone's row is newer. The newer edit wins, row by row.

The server takes a phone's rows only into its owner's rows, only in the columns it allows, and only where they're newer than its own: in one write, so two phones syncing the same row at once can't leave the older edit.

## Clocks

Each side sends its time with the exchange, and reads the other's times on its own clock. So a phone whose clock is wrong, an hour slow say, still has its edits ordered by when they were made.

## Offline

Changes made offline wait on the phone, and `tables::is_waiting` says so. A kept table syncs as the phone comes back online, or, with the `background` plugin, in the background once it's online, even if the app's been closed: [Background work](background.md).

## Signing out

A kept table belongs to the account that kept it. When the phone signs out, or signs in as someone else, its rows and sync state are forgotten, after one last try at sending what's waiting: [Accounts](accounts.md#signing-out-and-signing-in-as-someone-else). `tables::forget("tasks")` does the same for one table, and `keep` starts it again.

## Types

Times are written as date-times in UTC, which Postgres needs. On the server, the table's own column types decide the rest, so Postgres's booleans take a phone's SQLite `0` and `1`.

Syncing has been tried on SQLite, MySQL 8.4 and Postgres 17.

## In Laravel Go

`laranative.com/go/tables` speaks the same exchange: `Keep`, `ChangedHere`, `Watch`, `Sync`, `IsWaiting`, `Version` and `Migrate` on the phone, and `Table("tasks").OwnedBy("user_id", user.ID).Columns("title", "done").Sync(r)` on the server.

In a Laravel Go app, add `tables.Listener()` to the app's listeners, so kept tables sync as the phone comes back online and in the background:

```go title="listeners/listeners.go"
var All = []laravel.Listener{
	tables.Listener(),
}
```
