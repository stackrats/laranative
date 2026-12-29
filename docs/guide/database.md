# The app's database

Each app has its own SQLite database on the phone, with Laravel's migrations, models and queries. This page covers where it is, what the app sets up for it, and how it relates to your server's database.

## On the phone

The database is `storage/app/database.sqlite`, in the app's own data. The app makes it on its first launch, and keeps it from one launch to the next.

The phone reads no `.env`. The app runs with settings of its own:

| Setting | On the phone |
| --- | --- |
| The database | SQLite, in `storage/app/database.sqlite` |
| Sessions | In the database, lasting 30 days, as a phone app keeps you signed in |
| The cache and the queue | In the database |
| Mail, broadcasting and SMS | Written to the log |
| `APP_KEY` | Made on the first launch, and kept in `storage/app.key` |

The session's cookies are kept with the app too, so a sign-in outlives the app being closed, or stopped by the system.

## Migrations

Migrations run on every launch (`migrate --force`), before the app boots. So a new version of the app brings its database up to date as it first starts, with nothing to run.

Write them as you would for a server:

```sh
cargo run -- make:migration create_tasks_table
```

```rust title="database/migrations/2026_12_09_000000_create_tasks_table.rs"
use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tasks", |table| {
            table.id();
            table.string("uuid").unique();
            table.string("title");
            table.boolean("done");
            table.timestamp("deleted_at").nullable();
            table.timestamps();
        })
        .await
}
```

## Models and queries

Models and queries are Laravel's, on the phone's SQLite:

```rust title="src/models/task.rs"
use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Task {
    pub id: i64,
    pub uuid: String,
    pub title: String,
    pub done: bool,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Task {
    /// The tasks there are: those to do first, then the newest.
    pub async fn listed() -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::deleted_at.is_null())
            .order_by(Self::done)
            .latest(Self::created_at)
            .get()
            .await
    }
}
```

```rust
create!(Task {
    uuid: laravel::str::uuid().to_string(),
    title: form.title.trim().to_owned(),
    done: false,
})
.await?;
```

## While you work on it

Under `laranative dev`, the app runs on your computer, with your project's `.env`, and its database is the one `.env` names. A new app's is SQLite, in `storage/app`, as on the phone.

## Files

The app's storage is on the phone, so Laravel's file functions work there. `public/`, `resources/views/` and `lang/` are carried by the app, and installed into its data only when they change: that's the app's `APP_BASE_PATH`.

Files the owner picks, and photos the camera takes, are copied into the app's storage, and are the app's to keep or delete: [Native features](native-features.md#files).

## Your server's database

The same app, deployed, runs on your server with MySQL or Postgres, and the same migrations. The phone never connects to the server's database: it signs in to the server's routes, and keeps tables in step with them. [Accounts](accounts.md) and [Syncing tables](tables.md)

## In Laravel Go

A Laravel Go app's database on the phone is SQLite too, compiled into the app from SQLite's own C code. Its migrations run on every launch, as Laravel Go's `migrate` runs them. Under `laranative dev`, with no `DATABASE_URL` in its `.env`, it keeps its data in SQLite in `storage/app`, as the phone does.
