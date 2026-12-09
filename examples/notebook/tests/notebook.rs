//! The notebook: notes on the phone, edited as rich text and kept as synced documents; the
//! server's API; and a phone syncing with a server where another phone's edits wait.

use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use yrs::updates::decoder::Decode;
use yrs::{GetString, OffsetKind, Options, ReadTxn, Text, Transact};

/// The screen a response is.
fn screen(response: &laravel::testing::TestResponse) -> Value {
    response.assert_header("content-type", laranative::view::CONTENT_TYPE);
    serde_json::from_str(&response.text()).expect("a screen is JSON")
}

/// The first node of `kind` in `node`.
fn first<'a>(node: &'a Value, kind: &str) -> Option<&'a Value> {
    match node {
        Value::Object(object) if object.get("type").and_then(Value::as_str) == Some(kind) => Some(node),
        Value::Object(object) => object.values().find_map(|value| first(value, kind)),
        Value::Array(values) => values.iter().find_map(|value| first(value, kind)),
        _ => None,
    }
}

/// The note a redirect went to.
fn note_id(response: &laravel::testing::TestResponse) -> String {
    let location = response.header("location").expect("a redirect").to_owned();
    location.trim_start_matches("/notes/").to_owned()
}

#[laravel::test]
async fn notes_are_written_as_rich_text_and_kept_on_the_phone(app: Application) -> laravel::Result<()> {
    app.get("/")
        .await
        .assert_ok()
        .assert_see("No notes yet")
        .assert_see("Add your notebook's server");

    // A new note starts with a heading for its title...
    let made = app.post("/notes").json(json!({})).await;
    made.assert_redirect();
    let id = note_id(&made);
    let note = screen(&app.get(format!("/notes/{id}")).await);
    let editor = first(&note, "richtext").expect("an editor");
    assert_eq!(
        editor["value"],
        json!([{ "insert": "\n", "attributes": { "header": 1 } }])
    );
    assert_eq!(editor["save"]["url"], format!("/notes/{id}"));
    assert_eq!(editor["save"]["method"], "PUT");
    assert!(
        note["reload_on"]
            .as_array()
            .unwrap()
            .contains(&json!(laranative::sync::CHANGED))
    );

    // ...and what the editor sends is what it says, its formatting and all.
    let body = json!([
        { "insert": "Shopping" },
        { "insert": "\n", "attributes": { "header": 1 } },
        { "insert": "Milk", "attributes": { "bold": true } },
        { "insert": "\n", "attributes": { "list": "bullet" } },
    ]);
    app.put(format!("/notes/{id}"))
        .json(json!({ "body": body.to_string() }))
        .await
        .assert_redirect_to(format!("/notes/{id}"));
    let note = screen(&app.get(format!("/notes/{id}")).await);
    assert_eq!(first(&note, "richtext").unwrap()["value"], body);
    assert_eq!(note["title"], "Shopping");
    app.get("/")
        .await
        .assert_see("Shopping")
        .assert_dont_see("No notes yet");

    // Not a note's id...
    app.get("/notes/..%2F..").await.assert_not_found();
    Ok(())
}

fn server() -> Application {
    app::testing::configure().with_env("NOTEBOOK_KEY", "test-key").create()
}

/// A Yjs document, as another phone would edit, counted as Yjs counts.
fn yjs() -> yrs::Doc {
    yrs::Doc::with_options(Options {
        offset_kind: OffsetKind::Utf16,
        ..Options::default()
    })
}

#[laravel::test(app = server)]
async fn the_server_syncs_phones_that_have_its_key(app: Application) -> laravel::Result<()> {
    app.get("/api/notes").await.assert_status(401);
    app.get("/api/notes")
        .header("authorization", "Bearer wrong")
        .await
        .assert_status(401);

    // One phone sends its note...
    let one = yjs();
    one.get_or_insert_text("body")
        .insert(&mut one.transact_mut(), 0, "From phone one\n");
    let update = one.transact().encode_state_as_update_v1(&yrs::StateVector::default());
    let sent = app
        .post("/api/sync/notes/n1")
        .header("authorization", "Bearer test-key")
        .json(json!({
            "state_vector": BASE64.encode(yrs::StateVector::default().encode_v1()),
            "update": BASE64.encode(update),
        }))
        .await;
    sent.assert_ok();
    let answer: Value = serde_json::from_str(&sent.text()).unwrap();
    assert!(answer.get("update").is_none(), "phone one has everything: {answer}");

    // ...and another, with nothing yet, gets it.
    let fresh = app
        .post("/api/sync/notes/n1")
        .header("authorization", "Bearer test-key")
        .json(json!({ "state_vector": BASE64.encode(yrs::StateVector::default().encode_v1()) }))
        .await;
    let answer: Value = serde_json::from_str(&fresh.text()).unwrap();
    let two = yjs();
    let update = BASE64.decode(answer["update"].as_str().unwrap()).unwrap();
    two.transact_mut()
        .apply_update(yrs::Update::decode_v1(&update).unwrap())
        .unwrap();
    assert_eq!(
        two.get_or_insert_text("body").get_string(&two.transact()),
        "From phone one\n"
    );

    app.get("/api/notes")
        .header("authorization", "Bearer test-key")
        .await
        .assert_json(json!(["n1"]));
    Ok(())
}

/// A sync server, as a fake HTTP client answers: its document's updates, merged, and what each
/// phone lacks. Another phone's edits are made on it directly.
#[derive(Clone)]
struct FakeServer(Arc<Mutex<yrs::Doc>>);

impl FakeServer {
    fn answer(&self, body: &Value) -> Value {
        let doc = self.0.lock().unwrap();
        if let Some(update) = body.get("update").and_then(Value::as_str) {
            let update = BASE64.decode(update).unwrap();
            doc.transact_mut()
                .apply_update(yrs::Update::decode_v1(&update).unwrap())
                .unwrap();
        }
        let theirs = BASE64.decode(body["state_vector"].as_str().unwrap()).unwrap();
        let theirs = yrs::StateVector::decode_v1(&theirs).unwrap();
        let missing = doc.transact().encode_state_as_update_v1(&theirs);
        json!({
            "state_vector": BASE64.encode(doc.transact().state_vector().encode_v1()),
            "update": BASE64.encode(missing),
        })
    }
}

use yrs::updates::encoder::Encode;

#[laravel::test]
async fn a_phone_syncs_its_edits_and_others_arrive(app: Application) -> laravel::Result<()> {
    let server = FakeServer(Arc::new(Mutex::new(yjs())));
    let answering = server.clone();
    let _http = client::fake().with("notebook.test/api/notes", json!(["shared"])).with(
        "notebook.test/api/sync/notes/*",
        move |request: &client::Request| {
            let body: Value = serde_json::from_slice(request.body()).unwrap();
            answering.answer(&body)
        },
    );

    app.post("/settings")
        .json(json!({ "server": "https://notebook.test", "key": "test-key" }))
        .await
        .assert_redirect_to("/");

    // Another phone has written the shared note, on the server...
    {
        let doc = server.0.lock().unwrap();
        doc.get_or_insert_text("body")
            .insert(&mut doc.transact_mut(), 0, "Plan\nBring snacks\n");
    }
    // ...and this one finds it, as it opens the notebook.
    app.get("/").await.assert_see("Plan");
    let note = screen(&app.get("/notes/shared").await);
    assert_eq!(
        first(&note, "richtext").unwrap()["value"],
        json!([{ "insert": "Plan\nBring snacks\n" }])
    );

    // This phone edits it, while the other adds a line at the end...
    app.put("/notes/shared")
        .json(json!({ "body": json!([{ "insert": "Plan", "attributes": { "bold": true } }, { "insert": "\nBring snacks\n" }]).to_string() }))
        .await
        .assert_redirect();
    {
        let doc = server.0.lock().unwrap();
        let text = doc.get_or_insert_text("body");
        let end = text.len(&doc.transact());
        text.insert(&mut doc.transact_mut(), end, "And water\n");
    }
    // ...and once it syncs, both edits are in both places.
    let name = "notes/shared";
    let remote = laranative::sync::Remote::new("https://notebook.test/api/sync/notes/shared").bearer("test-key");
    assert!(laranative::sync::sync(name, &remote).await?, "the other's edit arrived");
    let expected = json!([
        { "insert": "Plan", "attributes": { "bold": true } },
        { "insert": "\nBring snacks\nAnd water\n" },
    ]);
    assert_eq!(laranative::sync::open(name).await?.rich_text("body"), expected);
    assert!(!laranative::sync::is_waiting(name).await?);
    let doc = server.0.lock().unwrap();
    assert_eq!(
        doc.get_or_insert_text("body").get_string(&doc.transact()),
        "Plan\nBring snacks\nAnd water\n"
    );
    Ok(())
}
