//! Documents several people edit, on their phones and offline too, which merge: CRDTs, from
//! [Yrs](https://docs.rs/yrs), the Rust port of Yjs, in Yjs's own format.
//!
//! A document is the updates made to it, kept in the app's database as they come: on the phone,
//! its own edits (waiting to go, until the server has them) and what the server sent; on the
//! server, what every phone sent. Updates merge in any order, so two phones that sync at once
//! can't lose each other's edits, and the server merges and answers without opening a document.
//!
//! On the phone:
//!
//! ```ignore
//! let mut note = sync::open("notes/12").await?;
//! note.edit_rich_text("body", &delta).await?;           // what the editor sent: kept, to go
//! let remote = sync::Remote::new(format!("{server}/sync/notes/12")).bearer(token);
//! sync::sync("notes/12", &remote).await?;              // what's waiting goes; others' edits come
//! ```
//!
//! On the server, in a route of the app's own, after its own check of who may edit what:
//!
//! ```ignore
//! pub async fn sync(note: Note, user: User, Json(request): Json<sync::Exchange>) -> laravel::Result<Json<sync::Exchange>> {
//!     laravel::authorize!(user, "edit", note);
//!     Ok(Json(sync::exchange(&format!("notes/{}", note.id), request).await?))
//! }
//! ```
//!
//! Rich text is Yjs's: text with formatting attributes, read and written as a delta, Quill's
//! format, which [`view::rich_text`](crate::view::rich_text) edits: `[{"insert": "Hello",
//! "attributes": {"bold": true}}, {"insert": " world\n"}]`. Inline marks are `bold`, `italic`,
//! `underline` and `strike`; a line's own, on its `"\n"`, `header` (1 to 3) and `list`
//! (`"bullet"` or `"ordered"`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::model::{create, model};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use yrs::types::text::YChange;
use yrs::updates::decoder::Decode;
use yrs::{Any, Doc, GetString, Number, OffsetKind, Options, Out, ReadTxn, Text, Transact, Update};

/// A synced document changed on the phone with others' edits: its `document`. A screen that shows
/// one reloads on it with [`Screen::reload_on`](crate::view::Screen::reload_on).
pub const CHANGED: &str = "LaraNative\\Sync\\Changed";

/// Where documents' updates are kept, on the phone and the server.
const TABLE: &str = "laranative_sync";

/// An update that changes nothing, as Yjs encodes it.
const EMPTY: &[u8] = &[0, 0];

#[model(table = "laranative_sync")]
struct Row {
    id: i64,
    document: String,
    data: Vec<u8>,
    /// On the phone, an edit of its own the server doesn't have yet.
    pending: bool,
}

/// What can go wrong with a document's updates.
fn corrupt(error: impl std::fmt::Display) -> laravel::Error {
    laravel::Error::msg(format!("a synced document's update couldn't be read: {error}"))
}

/// Make the table documents are kept in, from one of the app's migrations, as MySQL needs on the
/// server (it can't make a table in the middle of a request's transaction). Without it, the table's
/// made the first time it's needed, which suits SQLite and Postgres.
///
/// # Errors
///
/// Returns an error when the table can't be made.
pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    if tx.schema().has_table(TABLE).await? {
        return Ok(());
    }
    tx.schema()
        .create(TABLE, |table| {
            table.id();
            table.string("document");
            table.binary("data");
            table.boolean("pending");
            table.index("document");
        })
        .await
}

/// The table, made the first time it's needed if no migration's made it: on the phone and the
/// server alike.
async fn ensure_table() -> laravel::Result<()> {
    laravel::db::transaction(async |tx| migrate(tx).await).await
}

async fn rows(name: &str) -> laravel::Result<Vec<Row>> {
    ensure_table().await?;
    Row::query().filter(Row::document.eq(name)).order_by(Row::id).get().await
}

fn merge<'a>(updates: impl IntoIterator<Item = &'a [u8]>) -> laravel::Result<Vec<u8>> {
    let updates: Vec<&[u8]> = updates.into_iter().filter(|update| *update != EMPTY).collect();
    match updates.len() {
        0 => Ok(EMPTY.to_vec()),
        1 => Ok(updates[0].to_vec()),
        _ => yrs::merge_updates_v1(updates).map_err(corrupt),
    }
}

/// A document, as this app has it.
pub struct Document {
    name: String,
    doc: Doc,
}

/// Open the document `name`, such as `notes/12`, as this app has it: its own edits and what the
/// server sent, or nothing yet.
///
/// # Errors
///
/// Returns an error when the database can't be read, or an update in it is corrupt.
pub async fn open(name: impl Into<String>) -> laravel::Result<Document> {
    let name = name.into();
    let rows = rows(&name).await?;
    let doc = new_doc();
    let state = merge(rows.iter().map(|row| row.data.as_slice()))?;
    if state != EMPTY {
        let update = Update::decode_v1(&state).map_err(corrupt)?;
        doc.transact_mut().apply_update(update).map_err(corrupt)?;
    }
    Ok(Document { name, doc })
}

/// A document whose text is counted as Yjs counts it, in UTF-16, so any Yjs client reads it alike.
fn new_doc() -> Doc {
    Doc::with_options(Options { offset_kind: OffsetKind::Utf16, ..Options::default() })
}

impl Document {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The text `field`, without its formatting.
    pub fn text(&self, field: &str) -> String {
        let text = self.doc.get_or_insert_text(field);
        text.get_string(&self.doc.transact())
    }

    /// The rich text `field`, as a delta: what [`view::rich_text`](crate::view::rich_text) edits.
    pub fn rich_text(&self, field: &str) -> Value {
        let text = self.doc.get_or_insert_text(field);
        let txn = self.doc.transact();
        let mut delta: Vec<Value> = Vec::new();
        for chunk in text.diff(&txn, YChange::identity) {
            let Out::Any(Any::String(insert)) = chunk.insert else { continue };
            let attributes = chunk.attributes.map(|attributes| attributes_json(&attributes)).unwrap_or_default();
            // Next to text with the same formatting, one insert, as Quill writes it: Yjs keeps the
            // text as it was typed, in pieces...
            if let Some(last) = delta.last_mut()
                && last.get("attributes").and_then(Value::as_object).cloned().unwrap_or_default() == attributes
                && let Some(Value::String(previous)) = last.get_mut("insert")
            {
                previous.push_str(&insert);
                continue;
            }
            let mut op = json!({ "insert": insert.as_ref() });
            if !attributes.is_empty() {
                op["attributes"] = Value::Object(attributes);
            }
            delta.push(op);
        }
        Value::Array(delta)
    }

    /// Change the text `field` to `text`, as the least edit that makes it so: kept on this phone,
    /// to go to the server. Whether it changed anything.
    ///
    /// # Errors
    ///
    /// Returns an error when the edit can't be kept.
    pub async fn edit_text(&mut self, field: &str, text: &str) -> laravel::Result<bool> {
        let delta = json!([{ "insert": text }]);
        self.edit_rich_text(field, &delta).await
    }

    /// Change the rich text `field` to `delta`, such as an editor sent (as a delta, or as its JSON
    /// text, as [`view::rich_text`](crate::view::rich_text) sends it), as the least edit that makes it so, so others' edits elsewhere in it, made at the same time, stay: kept on this
    /// phone, to go to the server. Whether it changed anything.
    ///
    /// # Errors
    ///
    /// Returns an error when the edit can't be kept.
    pub async fn edit_rich_text(&mut self, field: &str, delta: &Value) -> laravel::Result<bool> {
        // The editor sends its delta as JSON text, which no middleware trims inside...
        let parsed;
        let delta = match delta {
            Value::String(text) => {
                parsed = serde_json::from_str::<Value>(text)
                    .map_err(|error| laravel::Error::msg(format!("rich text isn't a delta: {error}")))?;
                &parsed
            }
            delta => delta,
        };
        let update = {
            let text = self.doc.get_or_insert_text(field);
            let before = self.doc.transact().state_vector();
            let old = characters(&self.rich_text(field));
            let new = characters(delta);
            {
                let mut txn = self.doc.transact_mut();
                apply(&text, &mut txn, &old, &new);
            }
            self.doc.transact().encode_state_as_update_v1(&before)
        };
        if update == EMPTY {
            return Ok(false);
        }
        ensure_table().await?;
        create!(Row { document: self.name.clone(), data: update, pending: true }).await?;
        Ok(true)
    }
}

/// One character of rich text, with its formatting.
#[derive(Debug, Clone, PartialEq)]
struct Character {
    text: char,
    attributes: Map<String, Value>,
}

/// A delta's characters, each with its formatting: only what's set (not `false` or `null`).
fn characters(delta: &Value) -> Vec<Character> {
    let mut characters = Vec::new();
    for op in delta.as_array().into_iter().flatten() {
        let Some(insert) = op.get("insert").and_then(Value::as_str) else { continue };
        let attributes: Map<String, Value> = op
            .get("attributes")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(_, value)| !value.is_null() && **value != Value::Bool(false))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        characters.extend(insert.chars().map(|text| Character { text, attributes: attributes.clone() }));
    }
    characters
}

/// Make `text`, which reads as `old`, read as `new`: deleting and inserting only what differs,
/// character by character, and formatting what's the same text with other formatting. From the
/// end back, so each edit leaves the places of those before it where they were.
fn apply(text: &yrs::TextRef, txn: &mut yrs::TransactionMut, old: &[Character], new: &[Character]) {
    // Where each old character starts, counted as Yjs counts, in UTF-16...
    let mut offsets = Vec::with_capacity(old.len() + 1);
    let mut offset = 0u32;
    for character in old {
        offsets.push(offset);
        offset += u32::try_from(character.text.len_utf16()).unwrap_or(1);
    }
    offsets.push(offset);
    let span = |from: usize, to: usize| (offsets[from], offsets[to] - offsets[from]);

    let old_text: Vec<char> = old.iter().map(|character| character.text).collect();
    let new_text: Vec<char> = new.iter().map(|character| character.text).collect();
    let ops = similar::capture_diff_slices(similar::Algorithm::Myers, &old_text, &new_text);
    for op in ops.iter().rev() {
        match *op {
            similar::DiffOp::Equal { old_index, new_index, len } => {
                // The same text: its formatting, wherever that changed, run by run...
                let mut at = len;
                while at > 0 {
                    let end = at;
                    let changed = old[old_index + at - 1].attributes != new[new_index + at - 1].attributes;
                    let wanted = &new[new_index + at - 1].attributes;
                    while at > 0
                        && (old[old_index + at - 1].attributes != new[new_index + at - 1].attributes) == changed
                        && &new[new_index + at - 1].attributes == wanted
                    {
                        at -= 1;
                    }
                    if changed {
                        let (index, length) = span(old_index + at, old_index + end);
                        text.format(txn, index, length, format_attributes(&old[old_index + at].attributes, wanted));
                    }
                }
            }
            similar::DiffOp::Delete { old_index, old_len, .. } => {
                let (index, length) = span(old_index, old_index + old_len);
                text.remove_range(txn, index, length);
            }
            similar::DiffOp::Insert { old_index, new_index, new_len } => {
                insert(text, txn, offsets[old_index], &new[new_index..new_index + new_len]);
            }
            similar::DiffOp::Replace { old_index, old_len, new_index, new_len } => {
                let (index, length) = span(old_index, old_index + old_len);
                text.remove_range(txn, index, length);
                insert(text, txn, index, &new[new_index..new_index + new_len]);
            }
        }
    }
}

/// Insert `characters` at `index`, a run of the same formatting at a time.
fn insert(text: &yrs::TextRef, txn: &mut yrs::TransactionMut, mut index: u32, characters: &[Character]) {
    let mut start = 0;
    while start < characters.len() {
        let attributes = &characters[start].attributes;
        let mut end = start;
        while end < characters.len() && &characters[end].attributes == attributes {
            end += 1;
        }
        let chunk: String = characters[start..end].iter().map(|character| character.text).collect();
        // Formatting that's set, and what's set either side of it unset, so the run is only its own...
        let mut wanted = yrs_attributes(attributes);
        for key in FORMATS {
            wanted.entry(Arc::from(*key)).or_insert(Any::Null);
        }
        text.insert_with_attributes(txn, index, &chunk, wanted);
        index += u32::try_from(chunk.encode_utf16().count()).unwrap_or(0);
        start = end;
    }
}

/// The formatting an editor sets.
const FORMATS: &[&str] = &["bold", "italic", "underline", "strike", "link", "header", "list"];

/// What changes formatting `from` into `to`: what's set in `to`, and what's set in `from` alone,
/// unset.
fn format_attributes(from: &Map<String, Value>, to: &Map<String, Value>) -> yrs::types::Attrs {
    let mut attributes = yrs_attributes(to);
    for key in from.keys() {
        if !to.contains_key(key) {
            attributes.insert(Arc::from(key.as_str()), Any::Null);
        }
    }
    attributes
}

fn yrs_attributes(attributes: &Map<String, Value>) -> yrs::types::Attrs {
    attributes.iter().map(|(key, value)| (Arc::from(key.as_str()), any(value))).collect()
}

fn any(value: &Value) -> Any {
    match value {
        Value::Bool(value) => Any::Bool(*value),
        Value::Number(number) => {
            Any::Number(number.as_i64().map_or_else(|| Number::Float(number.as_f64().unwrap_or(0.0)), Number::Int))
        }
        Value::String(text) => Any::String(Arc::from(text.as_str())),
        _ => Any::Null,
    }
}

fn attributes_json(attributes: &HashMap<Arc<str>, Any>) -> Map<String, Value> {
    attributes
        .iter()
        .filter_map(|(key, value)| {
            let value = match value {
                Any::Bool(true) => Value::Bool(true),
                Any::Number(Number::Int(number)) => json!(number),
                // Yjs may keep a number as a float: a heading's level is still a whole one...
                Any::Number(Number::Float(number)) if number.fract() == 0.0 && number.abs() < 1e15 => {
                    json!(*number as i64)
                }
                Any::Number(Number::Float(number)) => json!(number),
                Any::String(text) => Value::String(text.to_string()),
                _ => return None,
            };
            Some((key.to_string(), value))
        })
        .collect()
}

/// One step of a sync, each way: a phone's state and the edits the server lacks, and the server's
/// state and the edits the phone lacks. Updates and states are Yjs's, in base64.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Exchange {
    /// What the sender has: its state vector.
    pub state_vector: String,
    /// What the other lacks, if anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<String>,
}

fn decode(text: &str) -> laravel::Result<Vec<u8>> {
    BASE64.decode(text).map_err(corrupt)
}

fn state_vector(update: &[u8]) -> laravel::Result<Vec<u8>> {
    yrs::encode_state_vector_from_update_v1(update).map_err(corrupt)
}

/// On the server: take a phone's edits to the document `name`, and answer with the edits it
/// lacks. The app's own route calls it, once it's checked who may edit the document.
///
/// # Errors
///
/// Returns an error when the database can't be read or written, or an update is corrupt.
pub async fn exchange(name: &str, request: Exchange) -> laravel::Result<Exchange> {
    if let Some(update) = request.update.as_deref().map(decode).transpose()? {
        // An update that's not Yjs's stays out...
        Update::decode_v1(&update).map_err(corrupt)?;
        if update != EMPTY {
            ensure_table().await?;
            create!(Row { document: name.to_owned(), data: update, pending: false }).await?;
        }
    }
    let rows = rows(name).await?;
    let merged = merge(rows.iter().map(|row| row.data.as_slice()))?;
    compact(name, &rows, &merged).await?;

    // What the phone has: its state, and what it just sent, which it needn't be sent back...
    let mut theirs = yrs::StateVector::decode_v1(&decode(&request.state_vector)?).map_err(corrupt)?;
    if let Some(update) = request.update.as_deref().map(decode).transpose()?.filter(|update| update != EMPTY) {
        theirs.merge(yrs::StateVector::decode_v1(&state_vector(&update)?).map_err(corrupt)?);
    }
    let theirs = yrs::updates::encoder::Encode::encode_v1(&theirs);
    let missing =
        if merged == EMPTY { EMPTY.to_vec() } else { yrs::diff_updates_v1(&merged, &theirs).map_err(corrupt)? };
    Ok(Exchange {
        state_vector: BASE64.encode(if merged == EMPTY { EMPTY.to_vec() } else { state_vector(&merged)? }),
        update: (missing != EMPTY).then(|| BASE64.encode(missing)),
    })
}

/// A document with many updates kept as one: they merge to the same document.
async fn compact(name: &str, rows: &[Row], merged: &[u8]) -> laravel::Result<()> {
    if rows.len() < 16 || rows.iter().any(|row| row.pending) {
        return Ok(());
    }
    let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
    let (name, merged) = (name.to_owned(), merged.to_vec());
    laravel::db::transaction(async |_| {
        Row::query().filter(Row::id.is_in(ids)).delete().await?;
        create!(Row { document: name, data: merged, pending: false }).await?;
        Ok(())
    })
    .await
}

/// Where a phone syncs a document: the server's route for it, and the token it's asked with.
pub use crate::Remote;

/// On the phone: send the document `name`'s edits the server lacks, and take the edits it lacks
/// from the server, kept here. Whether others' edits came, as [`CHANGED`] says too. Edits made
/// while it runs wait for the next.
///
/// # Errors
///
/// Returns an error when the server can't be reached or refuses, or an update is corrupt: what's
/// waiting stays, for the next try.
pub async fn sync(name: &str, remote: &Remote) -> laravel::Result<bool> {
    let rows = rows(name).await?;
    let merged = merge(rows.iter().map(|row| row.data.as_slice()))?;
    let pending = merge(rows.iter().filter(|row| row.pending).map(|row| row.data.as_slice()))?;
    let request = Exchange {
        state_vector: BASE64.encode(if merged == EMPTY { EMPTY.to_vec() } else { state_vector(&merged)? }),
        update: (pending != EMPTY).then(|| BASE64.encode(&pending)),
    };

    let mut call = laravel::http::client::post(&remote.url).timeout(Duration::from_secs(20)).json(&request);
    if let Some(token) = &remote.bearer {
        call = call.header("authorization", format!("Bearer {token}"));
    }
    let response = call.await?;
    if !response.successful() {
        return Err(laravel::Error::msg(format!("the sync server answered HTTP {}", response.status())));
    }
    let answer: Exchange = response.json()?;
    let theirs = answer.update.as_deref().map(decode).transpose()?.filter(|update| update != EMPTY);
    if let Some(update) = &theirs {
        Update::decode_v1(update).map_err(corrupt)?;
    }

    // What was sent is the server's now, and what came is kept: all as one update, but for edits
    // made since, which still wait...
    let sent: Vec<i64> = rows.iter().map(|row| row.id).collect();
    let kept = merge(rows.iter().map(|row| row.data.as_slice()).chain(theirs.as_deref()))?;
    let document = name.to_owned();
    laravel::db::transaction(async |_| {
        Row::query().filter(Row::id.is_in(sent)).delete().await?;
        if kept != EMPTY {
            create!(Row { document, data: kept, pending: false }).await?;
        }
        Ok(())
    })
    .await?;

    let changed = match &theirs {
        Some(update) => state_vector(&merged)? != state_vector(&merge([merged.as_slice(), update.as_slice()])?)?,
        None => false,
    };
    if changed {
        // The app's listeners hear it, and then the screens that reload on it do...
        crate::view::notify(CHANGED, json!({ "document": name })).await?;
    }
    Ok(changed)
}

/// The documents [`watch`] keeps in step, until when, and where they sync.
static WATCHED: std::sync::LazyLock<std::sync::Mutex<HashMap<String, (std::time::Instant, Remote)>>> =
    std::sync::LazyLock::new(Default::default);

/// How often a watched document syncs.
const WATCH_EVERY: Duration = Duration::from_secs(3);

/// On the phone: keep the document `name` in step with the server while it's on screen, syncing
/// it every few seconds for `duration` from now, so others' edits arrive as they're made, and
/// [`CHANGED`] reloads the screens that show it. Each call keeps it going for `duration` from then:
/// a screen calls it as it loads, and as it saves. Without a server to reach, it just keeps trying.
pub fn watch(name: &str, remote: Remote, duration: Duration) {
    let Some(until) = std::time::Instant::now()
        .checked_add(duration)
        .or_else(|| std::time::Instant::now().checked_add(Duration::from_secs(86_400 * 365)))
    else {
        return;
    };
    {
        let mut watched = WATCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let running = watched.contains_key(name);
        watched.insert(name.to_owned(), (until, remote));
        if running {
            return;
        }
    }
    let name = name.to_owned();
    laravel::task::spawn(async move {
        loop {
            tokio::time::sleep(WATCH_EVERY).await;
            let remote = {
                let mut watched = WATCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                match watched.get(&name) {
                    Some((until, remote)) if *until > std::time::Instant::now() => remote.clone(),
                    _ => {
                        watched.remove(&name);
                        return;
                    }
                }
            };
            // Offline, or the server's away: the next try, or the outbox, sends it...
            let _ = sync(&name, &remote).await;
        }
    });
}

/// The documents this app has whose names start with `prefix`, such as `notes/`: on the phone,
/// its own and those it's synced; on the server, every phone's.
///
/// # Errors
///
/// Returns an error when the database can't be read.
pub async fn documents(prefix: &str) -> laravel::Result<Vec<String>> {
    ensure_table().await?;
    let mut names: Vec<String> = Row::query()
        .filter(Row::document.starts_with(prefix))
        .get()
        .await?
        .into_iter()
        .map(|row| row.document)
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

/// Whether the document `name` has edits of this phone's waiting to go.
///
/// # Errors
///
/// Returns an error when the database can't be read.
pub async fn is_waiting(name: &str) -> laravel::Result<bool> {
    Ok(rows(name).await?.iter().any(|row| row.pending))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_with(delta: &Value) -> (Doc, yrs::TextRef) {
        let doc = new_doc();
        let text = doc.get_or_insert_text("body");
        {
            let mut txn = doc.transact_mut();
            apply(&text, &mut txn, &[], &characters(delta));
        }
        (doc, text)
    }

    fn delta_of(doc: &Doc) -> Value {
        Document { name: String::new(), doc: doc.clone() }.rich_text("body")
    }

    #[test]
    fn edits_as_an_editor_sends_them_keep_each_runs_formatting_where_it_was_typed() {
        // A heading, a list, and a bold item, as the editor saves them along the way...
        let steps = [
            json!([{ "insert": "\n", "attributes": { "header": 1 } }]),
            json!([{ "insert": "Shopping" }, { "insert": "\n", "attributes": { "header": 1 } }, { "insert": "\n" }]),
            json!([{ "insert": "Shopping" }, { "insert": "\n", "attributes": { "header": 1 } }, { "insert": "\n", "attributes": { "list": "bullet" } }]),
            json!([{ "insert": "Shopping" }, { "insert": "\n", "attributes": { "header": 1 } }, { "insert": "Milk" }, { "insert": "\n\n", "attributes": { "list": "bullet" } }]),
            json!([
                { "insert": "Shopping" },
                { "insert": "\n", "attributes": { "header": 1 } },
                { "insert": "Milk" },
                { "insert": "\n", "attributes": { "list": "bullet" } },
                { "insert": "E", "attributes": { "bold": true } },
                { "insert": "\n", "attributes": { "list": "bullet" } },
            ]),
            json!([
                { "insert": "Shopping" },
                { "insert": "\n", "attributes": { "header": 1 } },
                { "insert": "Milk" },
                { "insert": "\n", "attributes": { "list": "bullet" } },
                { "insert": "Eggs", "attributes": { "bold": true } },
                { "insert": "\n", "attributes": { "list": "bullet" } },
            ]),
        ];
        let note = Document { name: String::new(), doc: new_doc() };
        for step in &steps {
            let text = note.doc.get_or_insert_text("body");
            let old = characters(&note.rich_text("body"));
            {
                let mut txn = note.doc.transact_mut();
                apply(&text, &mut txn, &old, &characters(step));
            }
            assert_eq!(note.rich_text("body"), *step);
        }
    }

    #[test]
    fn rich_text_round_trips_through_a_delta() {
        let delta = json!([
            { "insert": "Shopping" },
            { "insert": "\n", "attributes": { "header": 1 } },
            { "insert": "Milk", "attributes": { "bold": true } },
            { "insert": " and eggs\n", "attributes": { "list": "bullet" } },
        ]);
        let (doc, _) = doc_with(&delta);
        assert_eq!(delta_of(&doc), delta);
    }

    #[test]
    fn an_edit_changes_only_what_differs_so_others_edits_elsewhere_stay() {
        // Two phones start from the same note...
        let (one, one_text) = doc_with(&json!([{ "insert": "The quick fox\nJumps high\n" }]));
        let two = new_doc();
        let two_text = two.get_or_insert_text("body");
        let start = one.transact().encode_state_as_update_v1(&yrs::StateVector::default());
        two.transact_mut().apply_update(Update::decode_v1(&start).unwrap()).unwrap();

        // ...one makes "quick" bold and adds "brown"; the other changes the second line...
        let before_one = one.transact().state_vector();
        {
            let old = characters(&delta_of(&one));
            let new = characters(&json!([
                { "insert": "The " },
                { "insert": "quick", "attributes": { "bold": true } },
                { "insert": " brown fox\nJumps high\n" },
            ]));
            apply(&one_text, &mut one.transact_mut(), &old, &new);
        }
        let before_two = two.transact().state_vector();
        {
            let old = characters(&delta_of(&two));
            let new = characters(&json!([{ "insert": "The quick fox\nJumps very high\n" }]));
            apply(&two_text, &mut two.transact_mut(), &old, &new);
        }

        // ...and once each has the other's edit, both read the same, with both edits.
        let from_one = one.transact().encode_state_as_update_v1(&before_one);
        let from_two = two.transact().encode_state_as_update_v1(&before_two);
        one.transact_mut().apply_update(Update::decode_v1(&from_two).unwrap()).unwrap();
        two.transact_mut().apply_update(Update::decode_v1(&from_one).unwrap()).unwrap();
        let expected = json!([
            { "insert": "The " },
            { "insert": "quick", "attributes": { "bold": true } },
            { "insert": " brown fox\nJumps very high\n" },
        ]);
        assert_eq!(delta_of(&one), expected);
        assert_eq!(delta_of(&two), expected);
    }

    #[test]
    fn formatting_is_unset_as_well_as_set() {
        let (doc, text) =
            doc_with(&json!([{ "insert": "Bold", "attributes": { "bold": true } }, { "insert": " plain\n" }]));
        let old = characters(&delta_of(&doc));
        let new =
            characters(&json!([{ "insert": "Bold plain", "attributes": { "italic": true } }, { "insert": "\n" }]));
        apply(&text, &mut doc.transact_mut(), &old, &new);
        assert_eq!(
            delta_of(&doc),
            json!([{ "insert": "Bold plain", "attributes": { "italic": true } }, { "insert": "\n" }])
        );
    }

    #[test]
    fn text_is_counted_as_yjs_counts_it() {
        let (doc, text) = doc_with(&json!([{ "insert": "Kia ora 👋 koutou\n" }]));
        let old = characters(&delta_of(&doc));
        let new = characters(&json!([{ "insert": "Kia ora 👋 katoa\n" }]));
        apply(&text, &mut doc.transact_mut(), &old, &new);
        assert_eq!(text.get_string(&doc.transact()), "Kia ora 👋 katoa\n");
    }
}
