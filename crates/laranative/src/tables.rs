//! Tables kept in step with the app's server: the data several phones share, such as a team's
//! jobs, kept centrally in the server's MySQL or Postgres, and on each phone in its SQLite, where
//! it's there offline too. The server's table is the data; each phone has the rows that are its
//! user's.
//!
//! A synced table has, on the phone and the server alike:
//!
//! - `uuid`, a string, unique: a row's identity everywhere. Make it with `laravel::str::uuid()` as
//!   the row's made, on the phone or the server. (Its `id` is each database's own, and doesn't
//!   travel: rows refer to each other by their `uuid`s.)
//! - `updated_at`, set as the row changes, as a model's timestamps are, and indexed: the newer
//!   edit of a row wins, and the phone finds what it changed with the index.
//! - `deleted_at`, nullable: a row's deleted by setting it, so the delete reaches the other
//!   phones. Leave such rows out of what screens show.
//!
//! and on the server, the column that says whose a row is (such as `user_id`), and `synced_at`, a
//! big integer, indexed: when the server took the row, which [`version`] gives for rows the server
//! changes itself.
//!
//! On the phone:
//!
//! ```ignore
//! let account = laranative::account::current().await?.ok_or(..)?;
//! laranative::tables::sync("jobs", &account.remote("/api/sync/jobs")).await?;
//! ```
//!
//! On the server, a route of the app's own, behind its check of who's asking, says whose rows a
//! phone gets, and which columns it may write:
//!
//! ```ignore
//! pub async fn sync(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Json<tables::Exchange>> {
//!     let jobs = tables::table("jobs").owned_by("user_id", user.id).columns(["title", "notes", "done"]);
//!     Ok(Json(jobs.sync(&request).await?))
//! }
//! ```
//!
//! A table [`keep`] keeps in step is the signed-in [account](crate::account)'s. Signing out, or in
//! as someone else or to another server, forgets it: its watching stops, a sync in flight keeps
//! nothing, and its rows and where it's up to go, so nothing of one account's reaches the next.
//! First, what's waiting to go (edits made offline) has a last try at the server, as the account
//! that made it; what still can't go is dropped with the rest. [`is_waiting`] says, before signing
//! out, whether there's any. [`forget`] does the same for one table.
//!
//! The server takes a phone's row in one statement, only over an older edit of the same owner's
//! row, so two phones' edits at once leave the newer. It answers a page of rows at a time (500,
//! unless [`Table::page_size`] says otherwise), each starting where the last ended, and the phone
//! asks again until it has them all; an interrupted sync starts again where it stopped.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use laravel::db::{Condition, FromRow, Value as Cell, Values, any, col};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::Remote;

/// Rows of a synced table came from the server and were kept on the phone: its `table`. A
/// screen that shows them reloads on it with
/// [`Screen::reload_on`](crate::view::Screen::reload_on).
pub const CHANGED: &str = "LaraNative\\Tables\\Changed";

/// The phone's record of each table's sync: where it's up to with the server, and when it last
/// sent its changes.
const STATE: &str = "laranative_tables";

/// A server's answer says it's up to this long ago, rather than now: a write that took the server
/// a moment to commit, as the phone was being answered, comes with the next sync.
const SETTLE_MS: i64 = 5_000;

/// How far ahead of the server's clock a row's change may be, once moved to it: a little, for the
/// time the request took. Nothing changed later than now, so a phone can't send a row from the
/// future, which would win against everyone's edits from then on.
const AHEAD_MS: i64 = 60_000;

/// The columns every synced table has, which travel whatever the server allows.
const OWN: [&str; 4] = ["uuid", "updated_at", "deleted_at", "created_at"];

/// How many rows the server sends a phone at a time, unless [`Table::page_size`] says otherwise.
const PAGE: usize = 500;

/// The most rows a phone may send in a single exchange.
const MAX_INCOMING_ROWS: usize = 1_000;

/// The most rows an unpaged exchange (an older client omitting `after`) returns at once.
const MAX_UNPAGED_ROWS: usize = 10_000;

/// One step of a table's sync, each way: from the phone, where it's up to and the rows it changed;
/// from the server, where the phone's up to now and the rows that changed since. A row is its
/// columns, by name.
///
/// `after` and `more` are the exchange's second version, for answers in pages. A phone of the
/// first sends neither, and gets every row at once, as before; a server of the first ignores
/// `after`, and answers with every row, which the phone takes as the last page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Exchange {
    /// Where the phone's up to: the server's `synced_at`, as its last answer said.
    #[serde(default)]
    pub cursor: i64,
    /// From the phone, where it's up to among the rows since `cursor`, as the server's last page
    /// said, or empty, to start at `cursor`: a phone that sends it gets its answer a page at a
    /// time. From the server, with `more`, where the next page starts. It's the server's to read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default)]
    pub rows: Vec<Map<String, Value>>,
    /// The sender's time as it sent this, in milliseconds since 1970: each side reads the other's
    /// times on its own clock, so a phone whose clock is wrong still has its edits ordered by when
    /// they were made.
    #[serde(default)]
    pub clock: i64,
    /// From the server: there are more rows, from `after`, which the phone asks for next.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

/// Where a page of a sync ends, as the server writes it into `after`: the last row's `synced_at`
/// and `uuid` (no two rows have both the same, so none is skipped or sent twice), and the cursor
/// the first page settled on, which the phone's up to once it has every page.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Position {
    settled: i64,
    synced_at: i64,
    uuid: String,
}

impl Position {
    /// `settled:synced_at:uuid`, as [`Display`](std::fmt::Display) writes it.
    fn read(text: &str) -> Option<Self> {
        let mut parts = text.splitn(3, ':');
        Some(Self {
            settled: parts.next()?.parse().ok()?,
            synced_at: parts.next()?.parse().ok()?,
            uuid: parts.next()?.to_owned(),
        })
    }
}

impl std::fmt::Display for Position {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.settled, self.synced_at, self.uuid)
    }
}

/// What a sync did: how many rows went, and how many came and were kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Synced {
    pub sent: usize,
    pub received: usize,
}

/// A row, read as each column's value.
struct Row(Map<String, Value>);

impl FromRow for Row {
    fn from_row(row: &laravel::db::Row) -> laravel::Result<Self> {
        let names: Vec<String> = row.column_names().into_iter().map(str::to_owned).collect();
        Ok(Self(names.into_iter().enumerate().map(|(index, name)| (name, cell(row, index))).collect()))
    }
}

/// A column's value, whatever its type: a number, text, a date and time as text, or null.
fn cell(row: &laravel::db::Row, index: usize) -> Value {
    if let Ok(number) = row.try_get::<Option<i64>>(index) {
        return number.map_or(Value::Null, Value::from);
    }
    if let Ok(number) = row.try_get::<Option<f64>>(index) {
        return number.map_or(Value::Null, Value::from);
    }
    if let Ok(text) = row.try_get::<Option<String>>(index) {
        return text.map_or(Value::Null, Value::from);
    }
    if let Ok(yes) = row.try_get::<Option<bool>>(index) {
        return yes.map_or(Value::Null, Value::from);
    }
    if let Ok(at) = row.try_get::<Option<laravel::time::Timestamp>>(index) {
        return at.map_or(Value::Null, |at| Value::from(at.to_string()));
    }
    if let Ok(at) = row.try_get::<Option<laravel::time::civil::DateTime>>(index) {
        return at.map_or(Value::Null, |at| Value::from(at.to_string()));
    }
    if let Ok(day) = row.try_get::<Option<laravel::time::civil::Date>>(index) {
        return day.map_or(Value::Null, |day| Value::from(day.to_string()));
    }
    Value::Null
}

/// The columns that are times, which every database is written in the same way.
const TIMES: [&str; 3] = ["updated_at", "created_at", "deleted_at"];

/// A time, as MySQL, Postgres and SQLite all take it: `2025-12-08 12:00:00.25`, in UTC.
fn written_time(value: &Value) -> Option<Value> {
    let at = laravel::time::Timestamp::from_millisecond(instant(Some(value))?).ok()?;
    let civil = laravel::time::tz::TimeZone::UTC.to_datetime(at);
    Some(Value::from(civil.strftime("%Y-%m-%d %H:%M:%S%.f").to_string()))
}

/// `row`, with its times moved by `by` milliseconds: from the other side's clock to this side's.
fn shifted(mut row: Map<String, Value>, by: i64) -> Map<String, Value> {
    for column in TIMES {
        let moved = row
            .get(column)
            .and_then(|value| instant(Some(value)))
            .and_then(|at| at.checked_add(by))
            .and_then(|at| written_time(&Value::from(at)));
        if let Some(moved) = moved {
            row.insert(column.to_owned(), moved);
        }
    }
    row
}

/// How far ahead the other side's clock is of this one's, from `clock`, its time as it sent its
/// side of the exchange (none, from an older sender).
fn skew(clock: i64) -> i64 {
    if clock > 0 { clock.saturating_sub(version()) } else { 0 }
}

/// A row's columns, to write, each as its column takes it: times as date-times (in UTC), which
/// Postgres needs and the others take; and, where the table's columns' types are known (on the
/// server), dates as dates.
fn values(row: &Map<String, Value>, types: &HashMap<String, String>) -> Values {
    row.iter().fold(Values::new(), |values, (column, value)| {
        let kind = types.get(column).map(String::as_str).unwrap_or("");
        let cell = if TIMES.contains(&column.as_str()) || kind.starts_with("timestamp") || kind == "datetime" {
            match value {
                Value::Null => Cell::DateTime(None),
                value => date_time(value).map_or_else(|| plain(value), |at| Cell::DateTime(Some(at))),
            }
        } else if kind == "date" {
            match value {
                Value::Null => Cell::Date(None),
                Value::String(text) => text.parse().map_or_else(|_| plain(value), |day| Cell::Date(Some(day))),
                value => plain(value),
            }
        } else {
            plain(value)
        };
        values.set(column, cell)
    })
}

/// `value`, as a column of its own JSON type takes it.
fn plain(value: &Value) -> Cell<'static> {
    match value {
        Value::Null => Cell::Text(None),
        Value::Bool(yes) => Cell::Boolean(Some(*yes)),
        Value::Number(number) => match number.as_i64() {
            Some(whole) => Cell::BigInteger(Some(whole)),
            None => Cell::Double(number.as_f64()),
        },
        Value::String(text) => Cell::Text(Some(text.clone().into())),
        other => Cell::Text(Some(other.to_string().into())),
    }
}

/// `value`, a time, as a date and time in UTC.
fn date_time(value: &Value) -> Option<laravel::time::civil::DateTime> {
    let at = laravel::time::Timestamp::from_millisecond(instant(Some(value))?).ok()?;
    Some(laravel::time::tz::TimeZone::UTC.to_datetime(at))
}

/// When `value`, a row's `updated_at`, was: in milliseconds since 1970. Text as databases keep a
/// date and time (in UTC, without an offset), or with an offset, or a number of seconds or
/// milliseconds.
fn instant(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => {
            number.as_i64().and_then(|at| if at < 100_000_000_000 { at.checked_mul(1000) } else { Some(at) })
        }
        Value::String(text) => {
            let text = text.trim();
            if let Ok(at) = text.parse::<laravel::time::Timestamp>() {
                return Some(at.as_millisecond());
            }
            let at: laravel::time::civil::DateTime = text.replacen(' ', "T", 1).parse().ok()?;
            Some(laravel::time::tz::TimeZone::UTC.to_timestamp(at).ok()?.as_millisecond())
        }
        _ => None,
    }
}

/// The server's time now, in milliseconds since 1970: what a row the server changes itself sets
/// its `synced_at` to, so the phones get it.
pub fn version() -> i64 {
    laravel::time::Timestamp::now().as_millisecond()
}

/// A table's name, as SQL takes it unquoted: letters, digits and underscores.
fn checked(table: &str) -> laravel::Result<()> {
    if table.is_empty() || !table.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {
        return Err(laravel::Error::msg(format!("`{table}` isn't a table's name")));
    }
    Ok(())
}

/// The app's database's kind.
fn driver() -> Option<laravel::db::Driver> {
    laravel::db::default_connection().ok().map(|connection| connection.driver())
}

/// The rows whose `updated_at` is before `at` (or the same, with `ties`), or that have none. SQLite
/// keeps times as text, and not always written the same way (`2025-12-08 09:00:00`,
/// `2025-12-08T09:00:00+00:00`): there, they're compared as times.
fn older_than(at: &Cell<'static>, ties: bool) -> Condition {
    let at = at.clone();
    match (driver() == Some(laravel::db::Driver::Sqlite), ties) {
        (true, false) => laravel::db::raw!(
            "(updated_at is null or julianday(updated_at) is null or julianday(updated_at) < julianday({at}))"
        )
        .into(),
        (true, true) => laravel::db::raw!(
            "(updated_at is null or julianday(updated_at) is null or julianday(updated_at) <= julianday({at}))"
        )
        .into(),
        (false, false) => any([col("updated_at").is_null(), col("updated_at").lt(at)]),
        (false, true) => any([col("updated_at").is_null(), col("updated_at").le(at)]),
    }
}

/// Write `row`, known as `uuid`, over the row with its `uuid` where that's an older edit than `at`
/// (its `updated_at`; or as old, with `ties`) and `owner`'s, in one statement, so two writes at once
/// can't leave the older behind; or as a new row, where there's none with its `uuid`. Whether it
/// was written: someone else's row, or a newer edit, stays as it is.
async fn write_newer(
    table: &str,
    uuid: &str,
    owner: Option<(&str, Cell<'static>)>,
    at: &Cell<'static>,
    ties: bool,
    row: Values,
) -> laravel::Result<bool> {
    let with_uuid = || laravel::db::table(table).filter(col("uuid").eq(uuid));
    for _ in 0..2 {
        let mut older = with_uuid().filter(older_than(at, ties));
        if let Some((column, owner)) = &owner {
            older = older.filter(col(*column).eq(owner.clone()));
        }
        if older.update(row.clone()).await? > 0 {
            return Ok(true);
        }
        // Nothing older of the owner's: the uuid's someone else's row, or a newer edit's...
        if with_uuid().exists().await? {
            return Ok(false);
        }
        // ...or new, unless another write made it just now, when the update decides once more.
        if insert_new(table, row.clone()).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Insert `row`, unless another write has just made a row with its `uuid`: on Postgres, where a
/// failed insert ends the transaction it's in, that's skipped rather than failed. Whether it was.
async fn insert_new(table: &str, row: Values) -> laravel::Result<bool> {
    if driver() == Some(laravel::db::Driver::Postgres) {
        return Ok(laravel::db::table(table).insert_or_ignore(row).await? > 0);
    }
    match laravel::db::table(table).insert(row).await {
        Ok(_) => Ok(true),
        Err(error) if laravel::db::is_unique_violation(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

// ---------------------------------------------------------------------------------------------
// On the phone
// ---------------------------------------------------------------------------------------------

/// Make the phone's record of its syncs (each table's cursor, when it last sent its changes, the
/// route it's kept in step with, and whose account it's kept for), from one of the app's
/// migrations. Without it, it's made the first time it's needed. One made by an earlier version
/// gets the columns it lacks.
///
/// A synced table's own migration indexes its `updated_at` too, which the phone finds its changes
/// with: `table.timestamps(); table.index("updated_at");`.
///
/// # Errors
///
/// Returns an error when the table can't be made.
pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    if !tx.schema().has_table(STATE).await? {
        return tx
            .schema()
            .create(STATE, |table| {
                table.string("name").unique();
                table.big_integer("cursor").default(0);
                table.big_integer("pushed").default(0);
                table.string("path").nullable();
                table.string("after").nullable();
                table.string("account").nullable();
            })
            .await;
    }
    // Made by an earlier version: where a sync's up to among its pages, and whose a table is...
    for column in ["after", "account"] {
        if !tx.schema().has_column(STATE, column).await? {
            tx.schema()
                .alter(STATE, |table| {
                    table.string(column).nullable();
                })
                .await?;
        }
    }
    Ok(())
}

/// The phone's record of its syncs, made the first time it's needed if no migration's made it.
async fn ensure_state() -> laravel::Result<()> {
    laravel::db::transaction(async |tx| migrate(tx).await).await
}

/// Where the phone's up to with a table.
#[derive(Debug, Default)]
struct State {
    /// The server's cursor, as its last answer said.
    cursor: i64,
    /// When the phone last sent its changes, on its clock.
    pushed: i64,
    /// Where a sync that stopped part way through was up to, among its pages.
    after: Option<String>,
}

/// Where the phone's up to with `table`.
async fn state(table: &str) -> laravel::Result<State> {
    ensure_state().await?;
    let row: Option<Row> = laravel::db::table(STATE).filter(col("name").eq(table)).first().await?;
    let Some(Row(row)) = row else { return Ok(State::default()) };
    let number = |key: &str| row.get(key).and_then(Value::as_i64).unwrap_or(0);
    let after = row.get("after").and_then(Value::as_str).filter(|after| !after.is_empty()).map(str::to_owned);
    Ok(State { cursor: number("cursor"), pushed: number("pushed"), after })
}

/// Midnight, in UTC, two days before `at`: written no later than any time at `at` or after, in any
/// of the ways SQLite keeps times, and in any time zone, so the index on `updated_at` finds them.
fn earliest(at: i64) -> Option<laravel::time::civil::DateTime> {
    let before = laravel::time::Timestamp::from_millisecond(at.checked_sub(2 * 86_400_000)?).ok()?;
    let day = laravel::time::tz::TimeZone::UTC.to_datetime(before).date();
    Some(day.to_datetime(laravel::time::civil::Time::midnight()))
}

/// The rows of `table` changed on the phone since `since`: those the index on `updated_at` finds
/// from a little before, and of those, the ones changed since.
async fn changed_since(table: &str, since: i64) -> laravel::Result<Vec<Map<String, Value>>> {
    let mut recent = laravel::db::table(table);
    if since > 0
        && let Some(from) = earliest(since)
    {
        recent = recent.filter(col("updated_at").ge(Cell::DateTime(Some(from))));
    }
    let rows: Vec<Row> = recent.get().await?;
    Ok(rows
        .into_iter()
        .map(|row| row.0)
        .filter(|row| instant(row.get("updated_at")).is_some_and(|at| at > since))
        .map(|mut row| {
            // Its `id` is this database's own...
            row.remove("id");
            row
        })
        .collect())
}

/// On the phone: whether `table` has changes the server hasn't had yet, such as made offline.
///
/// # Errors
///
/// Returns an error when the database can't be read.
pub async fn is_waiting(table: &str) -> laravel::Result<bool> {
    checked(table)?;
    let state = state(table).await?;
    Ok(!changed_since(table, state.pushed).await?.is_empty())
}

/// How many times each table's been forgotten: a sync that started before it was keeps nothing.
static FORGOTTEN: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Default::default);

/// The phone's writes of what syncs bring, and forgetting tables, one at a time: a table's
/// forgotten before a sync's page is kept, or after, never part way through.
static WRITES: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

/// One sync of each table at a time, so each starts where the last left off.
static SYNCING: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Default::default);

/// How many times `table`'s been forgotten.
fn generation(table: &str) -> u64 {
    FORGOTTEN.lock().unwrap_or_else(PoisonError::into_inner).get(table).copied().unwrap_or(0)
}

/// How many times each table's been forgotten.
fn generations() -> HashMap<String, u64> {
    FORGOTTEN.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// On the phone: send `table`'s changes since the last sync to the server, and keep what changed
/// there since, unless the phone's row is newer. The server answers a page at a time, and each
/// page is asked for until there are no more. [`CHANGED`] says when rows came.
///
/// # Errors
///
/// Returns an error when the server can't be reached or refuses, or the database can't be read
/// or written: what's waiting stays, for the next try, which starts where this one stopped. And
/// when the table's [forgotten](forget) as it syncs, such as as its account signs out: what came
/// isn't kept.
pub async fn sync(table: &str, remote: &Remote) -> laravel::Result<Synced> {
    checked(table)?;
    sync_since(table, remote, generation(table)).await
}

/// [`sync`], keeping nothing if `table`'s been forgotten since `generation`.
async fn sync_since(table: &str, remote: &Remote, generation: u64) -> laravel::Result<Synced> {
    checked(table)?;
    let lock = Arc::clone(SYNCING.lock().unwrap_or_else(PoisonError::into_inner).entry(table.to_owned()).or_default());
    let _syncing = lock.lock().await;

    let state = state(table).await?;
    let started = version();
    let mut rows = changed_since(table, state.pushed).await?;
    let sent = rows.len();
    let mut after = state.after.unwrap_or_default();
    let mut received = 0;
    let mut first = true;
    loop {
        // The phone's changes go with the first page...
        let request = Exchange {
            cursor: state.cursor,
            after: Some(after.clone()),
            rows: std::mem::take(&mut rows),
            clock: version(),
            more: false,
        };
        let response = remote.post().json(&request).await?;
        if !response.successful() {
            return Err(laravel::Error::msg(format!("the sync server answered HTTP {}", response.status())));
        }
        let answer: Exchange = response.json()?;
        let next = answer.after.as_ref().filter(|next| answer.more && !next.is_empty() && **next != after).cloned();
        if answer.more && next.is_none() {
            return Err(laravel::Error::msg("the sync server said there's more, but not from where"));
        }

        // ...and what comes is kept, unless the table's been forgotten since the sync started (its
        // account signed out, say): then it's no longer this account's to keep.
        let writing = WRITES.lock().await;
        if self::generation(table) != generation {
            return Err(laravel::Error::msg(format!("`{table}` was forgotten as it synced, so what came isn't kept")));
        }
        received += keep_rows(table, answer.rows, skew(answer.clock)).await?;
        let mut progress = Values::new();
        if first {
            progress = progress.set("pushed", started);
        }
        progress = match &next {
            // Part way through: an interrupted sync starts again from here...
            Some(next) => progress.set("after", next.as_str()),
            None => progress.set("cursor", answer.cursor).set("after", Cell::Text(None)),
        };
        laravel::db::table(STATE).update_or_insert(Values::new().set("name", table), progress).await?;
        drop(writing);

        first = false;
        match next {
            Some(next) => after = next,
            None => break,
        }
    }

    if received > 0 {
        // The app's listeners hear it, and then the screens that reload on it do...
        crate::view::notify(CHANGED, json!({ "table": table })).await?;
    }
    Ok(Synced { sent, received })
}

/// Keep `rows`, which came from the server, whose clock is `server_ahead` of the phone's: each
/// unless the phone changed it since (its edit goes next time). How many were kept.
async fn keep_rows(table: &str, rows: Vec<Map<String, Value>>, server_ahead: i64) -> laravel::Result<usize> {
    let mut kept = 0;
    for row in rows {
        // On this phone's clock...
        let mut row = shifted(row, server_ahead.saturating_neg());
        let Some(uuid) = row.get("uuid").and_then(Value::as_str).filter(|uuid| !uuid.is_empty()).map(str::to_owned)
        else {
            continue;
        };
        row.remove("id");
        let at = instant(row.get("updated_at")).and_then(|at| date_time(&Value::from(at)));
        let written = match at {
            // ...over an older edit, or the same, in one statement, so an edit saved meanwhile stays.
            Some(at) => {
                write_newer(table, &uuid, None, &Cell::DateTime(Some(at)), true, values(&row, &HashMap::new())).await?
            }
            // A row without a time is kept only as a new one.
            None => {
                let new = !laravel::db::table(table).filter(col("uuid").eq(uuid.as_str())).exists().await?;
                if new {
                    laravel::db::table(table).insert(values(&row, &HashMap::new())).await?;
                }
                new
            }
        };
        kept += usize::from(written);
    }
    Ok(kept)
}

/// On the phone: keep `table` in step with the signed-in [account](crate::account)'s server, at
/// its route `path` (such as `/api/sync/tasks`): it syncs whenever [`changed`] says it's changed,
/// as the phone comes back online, and, with the `background` plugin, in the background once it's
/// online, even with the app closed. Call it after signing in: the table is that account's from
/// then on, and signing out [forgets](forget) it.
///
/// # Errors
///
/// Returns an error when the database can't be written.
pub async fn keep(table: &str, path: &str) -> laravel::Result<()> {
    checked(table)?;
    ensure_state().await?;
    let mut kept = Values::new().set("path", path);
    if let Ok(Some(account)) = crate::account::current().await {
        kept = kept.set("account", account.identity());
    }
    laravel::db::table(STATE).update_or_insert(Values::new().set("name", table), kept).await?;
    Ok(())
}

/// A table [`keep`] keeps in step: its name, its route, and whose account it's kept for (none, if
/// it was kept before anyone signed in).
struct Kept {
    name: String,
    path: String,
    account: Option<String>,
}

impl Kept {
    /// Whether it may sync as `account`: it's theirs, or no one's yet.
    fn is_for(&self, account: &crate::account::Account) -> bool {
        self.account.as_deref().is_none_or(|owner| owner == account.identity())
    }
}

/// On the phone: the tables [`keep`] keeps in step.
async fn kept() -> laravel::Result<Vec<Kept>> {
    ensure_state().await?;
    let rows: Vec<Row> = laravel::db::table(STATE).filter(col("path").is_not_null()).get().await?;
    let text = |row: &Map<String, Value>, key: &str| row.get(key).and_then(Value::as_str).map(str::to_owned);
    Ok(rows
        .into_iter()
        .filter_map(|Row(row)| {
            Some(Kept {
                name: text(&row, "name")?,
                path: text(&row, "path")?,
                account: text(&row, "account").filter(|account| !account.is_empty()),
            })
        })
        .collect())
}

/// On the phone: sync every table [`keep`] keeps in step, as the signed-in account (none, signed
/// out), each only if it's that account's. One that can't reach the server, with changes waiting,
/// asks for time once the phone's online (`background::when_online`), so they go even if the
/// app's closed by then.
///
/// # Errors
///
/// Returns an error when the database can't be read, or there's no secure storage (outside a
/// native app). A table that can't sync isn't one: it waits.
pub async fn sync_kept() -> laravel::Result<()> {
    // Each table's generation, before whose it is is read...
    let generations = generations();
    let tables = kept().await?;
    if tables.is_empty() {
        return Ok(());
    }
    let Some(account) = crate::account::current().await? else { return Ok(()) };
    for table in tables.into_iter().filter(|table| table.is_for(&account)) {
        let generation = generations.get(&table.name).copied().unwrap_or(0);
        if sync_since(&table.name, &account.remote(&table.path), generation).await.is_err()
            && is_waiting(&table.name).await.unwrap_or(false)
        {
            let _ = crate::background::when_online().await;
        }
    }
    Ok(())
}

/// On the phone: `table` changed here, as a row was saved: it syncs now, if the phone's online, and
/// otherwise once it is. For a table [`keep`] keeps in step.
pub fn changed(table: &str) {
    let table = table.to_owned();
    let generation = generation(&table);
    laravel::task::spawn(async move {
        let Ok(tables) = kept().await else { return };
        let Some(kept) = tables.into_iter().find(|kept| kept.name == table) else { return };
        let Ok(Some(account)) = crate::account::current().await else { return };
        if !kept.is_for(&account) {
            return;
        }
        if sync_since(&table, &account.remote(&kept.path), generation).await.is_err()
            && is_waiting(&table).await.unwrap_or(false)
        {
            let _ = crate::background::when_online().await;
        }
    });
}

/// The phone came back online, or the phone gave the app time in the background: the tables kept
/// in step sync.
#[laravel::event::listener]
async fn sync_kept_tables(event: laravel::event::Event<crate::NativeEvent>) -> laravel::Result<()> {
    if crate::network::came_online(&event) || crate::background::is_run(&event) {
        sync_kept().await?;
    }
    Ok(())
}

/// On the phone: forget `table`, as signing out does for each table kept or watched: its watching
/// stops, a sync in flight keeps nothing of what it brings, and its rows go, with where it's up to
/// with the server and what was waiting to go. It's no longer kept in step: [`keep`] it again to.
///
/// # Errors
///
/// Returns an error when the database can't be written.
pub async fn forget(table: &str) -> laravel::Result<()> {
    checked(table)?;
    WATCHED.lock().unwrap_or_else(PoisonError::into_inner).remove(table);
    ensure_state().await?;
    let _writing = WRITES.lock().await;
    // Where it's up to goes first: rows left by a failure are fetched again, rather than missed...
    laravel::db::table(STATE).filter(col("name").eq(table)).delete().await?;
    laravel::db::table(table).delete().await?;
    // ...and a sync that started before this keeps nothing. (Counted once forgotten, so a sync
    // that starts after finds the table no longer kept.)
    *FORGOTTEN.lock().unwrap_or_else(PoisonError::into_inner).entry(table.to_owned()).or_default() += 1;
    Ok(())
}

/// Forget each of `tables`, every one tried: the first failure.
async fn forget_each(tables: Vec<String>) -> laravel::Result<()> {
    let mut failed = None;
    for table in tables {
        if let Err(error) = forget(&table).await {
            failed.get_or_insert(error);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// Signing out: every table kept in step or watched is forgotten.
pub(crate) async fn forget_all() -> laravel::Result<()> {
    let mut tables: Vec<String> = kept().await?.into_iter().map(|kept| kept.name).collect();
    tables.extend(WATCHED.lock().unwrap_or_else(PoisonError::into_inner).keys().cloned());
    tables.sort();
    tables.dedup();
    forget_each(tables).await
}

/// Signing in as `identity`, with no one else signed in: the tables kept for anyone else (whose
/// account's gone from the phone, say) are forgotten.
pub(crate) async fn forget_others(identity: &str) -> laravel::Result<()> {
    let tables = kept().await?;
    forget_each(
        tables
            .into_iter()
            .filter(|kept| kept.account.as_deref().is_some_and(|owner| owner != identity))
            .map(|kept| kept.name)
            .collect(),
    )
    .await
}

/// `account` is signing out: the tables kept for it with changes waiting try a last sync, so edits
/// made offline reach the server if the phone's online. What can't go is forgotten with the rest.
pub(crate) async fn last_try(account: &crate::account::Account) {
    let Ok(tables) = kept().await else { return };
    for table in tables.into_iter().filter(|table| table.is_for(account)) {
        if is_waiting(&table.name).await.unwrap_or(false) {
            let _ = sync(&table.name, &account.remote(&table.path)).await;
        }
    }
}

/// A table [`watch`] keeps in step: until when, where it syncs, and which of the loops it's run by.
struct Watch {
    until: std::time::Instant,
    remote: Remote,
    run: u64,
}

/// The tables [`watch`] keeps in step.
static WATCHED: LazyLock<Mutex<HashMap<String, Watch>>> = LazyLock::new(Default::default);

/// The watching loops started, each its own number.
static RUNS: AtomicU64 = AtomicU64::new(0);

/// How often a watched table syncs.
const WATCH_EVERY: Duration = Duration::from_secs(15);

/// On the phone: keep `table` in step with the server for `duration` from now, syncing it every few
/// seconds, so others' changes arrive while it's on screen. Each call keeps it going for `duration`
/// from then. Without a server to reach, it just keeps trying. Signing out, and [`forget`], stop it.
pub fn watch(table: &str, remote: Remote, duration: Duration) {
    let Some(until) = std::time::Instant::now()
        .checked_add(duration)
        .or_else(|| std::time::Instant::now().checked_add(Duration::from_secs(86_400 * 365)))
    else {
        return;
    };
    let run = {
        let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(watch) = watched.get_mut(table) {
            watch.until = until;
            watch.remote = remote;
            return;
        }
        let run = RUNS.fetch_add(1, Ordering::Relaxed);
        watched.insert(table.to_owned(), Watch { until, remote, run });
        run
    };
    let table = table.to_owned();
    laravel::task::spawn(async move {
        loop {
            // Still this loop's to watch, and where it syncs, with its generation, read together, so
            // a table forgotten from now on keeps nothing...
            let (remote, generation) = {
                let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
                match watched.get(&table) {
                    Some(watch) if watch.run == run && watch.until > std::time::Instant::now() => {
                        (watch.remote.clone(), generation(&table))
                    }
                    Some(watch) if watch.run == run => {
                        watched.remove(&table);
                        return;
                    }
                    _ => return,
                }
            };
            // Offline, or the server's away: the next try sends it, or the phone, once it's online...
            if sync_since(&table, &remote, generation).await.is_err() && is_waiting(&table).await.unwrap_or(false) {
                let _ = crate::background::when_online().await;
            }
            tokio::time::sleep(WATCH_EVERY).await;
        }
    });
}

// ---------------------------------------------------------------------------------------------
// On the server
// ---------------------------------------------------------------------------------------------

/// A synced table, on the server, which [`table`] makes: whose rows a phone gets, which columns it
/// may write, and how many rows it gets at a time.
#[derive(Debug, Clone)]
#[must_use]
pub struct Table {
    name: String,
    owner: Option<(String, Value)>,
    columns: Vec<String>,
    page: usize,
}

/// The server's synced table `name`.
pub fn table(name: impl Into<String>) -> Table {
    Table { name: name.into(), owner: None, columns: Vec::new(), page: PAGE }
}

impl Table {
    /// Only the rows whose `column` is `owner` (the signed-in user's ID, say), which the rows the
    /// phone sends become.
    pub fn owned_by(mut self, column: impl Into<String>, owner: impl Into<Value>) -> Self {
        self.owner = Some((column.into(), owner.into()));
        self
    }

    /// The columns phones may write, and get, beside `uuid`, `updated_at`, `deleted_at` and
    /// `created_at`: anything else a phone sends is left out, as a model's fillable columns are.
    pub fn columns<C: Into<String>>(mut self, columns: impl IntoIterator<Item = C>) -> Self {
        self.columns = columns.into_iter().map(Into::into).collect();
        self
    }

    /// How many rows a phone gets at a time (500, unless this says otherwise; at least 1). A phone
    /// asks for the next page until it has them all; an earlier version's phone, which can't, gets
    /// them all at once.
    pub fn page_size(mut self, rows: usize) -> Self {
        self.page = rows.max(1);
        self
    }

    /// `row`, with only the columns that travel.
    fn allowed(&self, row: &Map<String, Value>) -> Map<String, Value> {
        row.iter()
            .filter(|(column, _)| {
                OWN.contains(&column.as_str()) || self.columns.iter().any(|allowed| allowed == *column)
            })
            .map(|(column, value)| (column.clone(), value.clone()))
            .collect()
    }

    /// [`exchange`](Self::exchange) the phone's request: its JSON, an [`Exchange`].
    ///
    /// # Errors
    ///
    /// Returns an error (a 422) when the request isn't an exchange, or the database can't be read
    /// or written.
    pub async fn sync(&self, request: &laravel::http::Request) -> laravel::Result<Exchange> {
        let body: Map<String, Value> = request.json()?;
        let exchange = serde_json::from_value(Value::Object(body))
            .map_err(|error| laravel::abort_with(422, format!("That isn't a sync: {error}")))?;
        self.exchange(exchange).await
    }

    /// Take a phone's changes, where they're newer than the server's and the phone's to make, and
    /// answer with what changed since it last synced: a page of it, for a phone that sends `after`.
    ///
    /// # Errors
    ///
    /// Returns an error when the database can't be read or written, and a 422 when `after` isn't
    /// where a page ended.
    pub async fn exchange(&self, request: Exchange) -> laravel::Result<Exchange> {
        checked(&self.name)?;
        if request.rows.len() > MAX_INCOMING_ROWS {
            return Err(laravel::abort_with(
                413,
                format!("A sync request may send at most {MAX_INCOMING_ROWS} rows at a time."),
            ));
        }
        let now = version();
        let phone_ahead = skew(request.clock);
        let types = if request.rows.is_empty() { HashMap::new() } else { column_types(&self.name).await };
        for row in request.rows {
            // The phone's times, on the server's clock...
            let mut row = shifted(row, phone_ahead.saturating_neg());
            let Some(uuid) = row.get("uuid").and_then(Value::as_str).filter(|uuid| !uuid.is_empty()).map(str::to_owned)
            else {
                continue;
            };
            let Some(mut changed) = instant(row.get("updated_at")) else { continue };
            if changed > now.saturating_add(AHEAD_MS) {
                changed = now;
                if let Some(at) = written_time(&Value::from(now)) {
                    row.insert("updated_at".to_owned(), at);
                }
            }
            let Some(at) = date_time(&Value::from(changed)) else { continue };
            let mut kept = typed(self.allowed(&row), &types);
            if let Some((column, owner)) = &self.owner {
                kept.insert(column.clone(), owner.clone());
            }
            kept.insert("synced_at".to_owned(), Value::from(now));
            // Only over this owner's row, where it's an older edit, in one statement, so two phones'
            // edits at once leave the newer; or as a new row. Someone else's row stays as it is.
            let owner = self.owner.as_ref().map(|(column, owner)| (column.as_str(), owner_cell(owner)));
            write_newer(&self.name, &uuid, owner, &Cell::DateTime(Some(at)), false, values(&kept, &types)).await?;
        }

        // What changed since the phone's cursor, or since the page it last had: in the order of
        // `synced_at` and then `uuid`, which no two rows share both of...
        let from = match request.after.as_deref().filter(|after| !after.is_empty()) {
            Some(after) => Position::read(after)
                .ok_or_else(|| laravel::abort_with(422, "That isn't a sync: `after` isn't where a page ended."))?,
            // A row a write takes the server a moment to commit, as this is answered, comes next
            // time: the cursor's a few seconds back from now, once the phone has every page.
            None => Position {
                settled: request.cursor.max(now.saturating_sub(SETTLE_MS)),
                synced_at: request.cursor,
                uuid: String::new(),
            },
        };
        let mut changed = laravel::db::table(self.name.as_str()).filter(col("synced_at").ge(from.synced_at));
        if !from.uuid.is_empty() {
            changed = changed.filter(any([col("synced_at").gt(from.synced_at), col("uuid").gt(from.uuid.as_str())]));
        }
        if let Some((column, owner)) = &self.owner {
            changed = changed.filter(col(column.as_str()).eq(owner_cell(owner)));
        }
        changed = changed.order_by(col("synced_at")).order_by(col("uuid"));
        // A phone that sends `after` gets a page; one of an earlier version, up to a safe cap.
        let paged = request.after.is_some();
        let limit = if paged {
            u64::try_from(self.page).unwrap_or(u64::MAX).saturating_add(1)
        } else {
            u64::try_from(MAX_UNPAGED_ROWS).unwrap_or(10_000)
        };
        changed = changed.limit(limit);
        let mut rows: Vec<Row> = changed.get().await?;
        let more = paged && rows.len() > self.page;
        rows.truncate(if more { self.page } else { rows.len() });
        let after = rows.last().filter(|_| more).map(|Row(last)| {
            Position {
                settled: from.settled,
                synced_at: last.get("synced_at").and_then(Value::as_i64).unwrap_or(from.synced_at),
                uuid: last.get("uuid").and_then(Value::as_str).unwrap_or_default().to_owned(),
            }
            .to_string()
        });
        Ok(Exchange {
            cursor: if more { request.cursor } else { request.cursor.max(from.settled) },
            after,
            rows: rows.iter().map(|row| self.allowed(&row.0)).collect(),
            clock: version(),
            more,
        })
    }
}

/// The server's table's columns' types, by name, lower case, as `information_schema` has them
/// (MySQL, Postgres): none on SQLite, which takes any.
async fn column_types(table: &str) -> HashMap<String, String> {
    let columns: laravel::Result<Vec<(String, String)>> = laravel::db::table("information_schema.columns")
        .select(("column_name", "data_type"))
        .filter(col("table_name").eq(table))
        .get()
        .await;
    columns
        .map(|columns| columns.into_iter().map(|(name, kind)| (name, kind.to_lowercase())).collect())
        .unwrap_or_default()
}

/// `row`, with each value as its column takes it: a phone's SQLite keeps booleans as 0 and 1,
/// which Postgres's booleans don't take; and the other way round.
fn typed(mut row: Map<String, Value>, types: &HashMap<String, String>) -> Map<String, Value> {
    for (column, value) in &mut row {
        match (types.get(column).map(String::as_str), &*value) {
            (Some("boolean" | "bool"), Value::Number(number)) => *value = Value::Bool(number.as_f64() != Some(0.0)),
            (Some("boolean" | "bool"), Value::String(text)) => {
                *value = Value::Bool(matches!(text.as_str(), "1" | "true"))
            }
            (Some(kind), Value::Bool(yes)) if kind.contains("int") => *value = Value::from(i64::from(*yes)),
            _ => {}
        }
    }
    row
}

fn owner_cell(owner: &Value) -> Cell<'static> {
    match owner {
        Value::Number(number) => {
            number.as_i64().map_or_else(|| Cell::Double(number.as_f64()), |whole| Cell::BigInteger(Some(whole)))
        }
        Value::String(text) => Cell::Text(Some(text.clone().into())),
        other => Cell::Text(Some(other.to_string().into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rows_time_reads_as_each_database_keeps_it() {
        let at = |value: Value| instant(Some(&value));
        let noon = 1_765_195_200_000;
        assert_eq!(at(json!("2025-12-08 12:00:00")), Some(noon));
        assert_eq!(at(json!("2025-12-08T12:00:00")), Some(noon));
        assert_eq!(at(json!("2025-12-08T12:00:00Z")), Some(noon));
        assert_eq!(at(json!("2025-12-09T01:00:00+13:00")), Some(noon));
        assert_eq!(at(json!("2025-12-08 12:00:00.250")), Some(noon + 250));
        assert_eq!(at(json!(1_765_195_200)), Some(noon));
        assert_eq!(at(json!(noon)), Some(noon));
        assert_eq!(at(json!("whenever")), None);
        assert_eq!(at(Value::Null), None);
    }

    #[test]
    fn times_are_written_as_every_database_takes_them() {
        assert_eq!(written_time(&json!("2025-12-08T12:00:00Z")), Some(json!("2025-12-08 12:00:00")));
        assert_eq!(written_time(&json!("2025-12-09T01:00:00.25+13:00")), Some(json!("2025-12-08 12:00:00.25")));
        assert_eq!(written_time(&json!("never")), None);
    }

    #[test]
    fn times_move_to_this_sides_clock_and_booleans_to_the_columns_type() {
        let row = json!({ "uuid": "a", "updated_at": "2025-12-08 12:00:00", "title": "x" });
        let moved = shifted(row.as_object().unwrap().clone(), -60_000);
        assert_eq!(moved["updated_at"], json!("2025-12-08 11:59:00"));
        assert_eq!(moved["title"], json!("x"));

        let types: HashMap<String, String> = [("done", "boolean"), ("count", "integer"), ("small", "tinyint")]
            .map(|(c, t)| (c.to_owned(), t.to_owned()))
            .into();
        let row = json!({ "done": 1, "count": true, "small": false, "title": 1 });
        assert_eq!(
            Value::Object(typed(row.as_object().unwrap().clone(), &types)),
            json!({ "done": true, "count": 1, "small": 0, "title": 1 })
        );
    }

    #[test]
    fn a_server_takes_only_the_columns_it_allows() {
        let jobs = table("jobs").owned_by("user_id", 7).columns(["title"]);
        let row = json!({ "uuid": "a", "updated_at": "2025-12-08 12:00:00", "title": "Fix the gate", "user_id": 9, "admin": true });
        let allowed = jobs.allowed(row.as_object().unwrap());
        assert_eq!(
            Value::Object(allowed),
            json!({ "uuid": "a", "updated_at": "2025-12-08 12:00:00", "title": "Fix the gate" })
        );
    }

    #[test]
    fn a_page_ends_where_the_next_starts() {
        let at = Position { settled: 1_765_000_000_000, synced_at: 1_765_000_001_234, uuid: "a:b-c".into() };
        assert_eq!(at.to_string(), "1765000000000:1765000001234:a:b-c");
        assert_eq!(Position::read(&at.to_string()), Some(at));
        assert_eq!(Position::read("nowhere"), None);
        assert_eq!(Position::read("1:two:x"), None);

        // The phone's changes are looked for from midnight two days before it last sent them...
        let noon = 1_765_195_200_000;
        assert_eq!(earliest(noon).map(|at| at.to_string()).as_deref(), Some("2025-12-06T00:00:00"));
    }

    #[test]
    fn the_exchange_reads_as_both_versions_write_it() {
        // An earlier phone's: no `after`, so every row at once...
        let earlier: Exchange = serde_json::from_value(json!({ "cursor": 5, "rows": [] })).unwrap();
        assert_eq!((earlier.after, earlier.more), (None, false));
        // ...and this one's, which an earlier server reads as before, ignoring `after`.
        let now = Exchange { after: Some(String::new()), ..Exchange::default() };
        assert_eq!(serde_json::to_value(&now).unwrap(), json!({ "cursor": 0, "after": "", "rows": [], "clock": 0 }));
        let page = Exchange { after: Some("1:2:a".into()), more: true, ..Exchange::default() };
        assert_eq!(serde_json::to_value(&page).unwrap()["more"], json!(true));
    }

    #[test]
    fn a_tables_name_is_letters_digits_and_underscores() {
        assert!(checked("jobs").is_ok() && checked("jobs; drop").is_err() && checked("").is_err());
    }

    #[test]
    fn extreme_timestamps_do_not_overflow() {
        assert_eq!(instant(Some(&json!(i64::MIN))), None);
        assert_eq!(instant(Some(&json!(i64::MAX))), Some(i64::MAX));
        let row = json!({ "uuid": "a", "updated_at": i64::MAX });
        let moved = shifted(row.as_object().unwrap().clone(), i64::MAX);
        assert_eq!(moved["updated_at"], json!(i64::MAX));
    }
}
