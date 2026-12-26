//! Every building block of a native screen, a screen for each kind: what a route can answer with,
//! drawn by Jetpack Compose on Android and SwiftUI on iOS. Each screen is a template in
//! `resources/views/gallery`, as a page's view would be. Each "Send" sends its screen's values to
//! `/echo`, which shows them, as the app gets them.

use laranative::view::{Screen, screen};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::view::data;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub async fn index() -> laravel::Result<Screen> {
    screen("gallery.index", ())
}

pub async fn text() -> laravel::Result<Screen> {
    screen("gallery.text", ())
}

pub async fn inputs() -> laravel::Result<Screen> {
    screen("gallery.inputs", ())
}

pub async fn choices() -> laravel::Result<Screen> {
    screen("gallery.choices", ())
}

pub async fn feedback(session: Session) -> laravel::Result<Screen> {
    let step: u32 = session.get("step").unwrap_or(0);
    let steps = step.min(10);
    screen(
        "gallery.feedback",
        data! { step, steps, done => f64::from(steps) / 10.0 },
    )
}

pub async fn step(session: Session) -> Redirect {
    let step: u32 = session.get("step").unwrap_or(0);
    session.put("step", step + 1);
    Redirect::to("/feedback")
}

pub async fn reset(session: Session) -> Redirect {
    session.forget("step");
    Redirect::to("/feedback")
}

pub async fn panes() -> laravel::Result<Screen> {
    screen("gallery.panes", ())
}

/// A row on the gestures screen.
#[derive(Clone, Serialize, Deserialize)]
struct Row {
    id: u32,
    title: String,
    pinned: bool,
}

fn rows(session: &Session) -> Vec<Row> {
    session.get("rows").unwrap_or_else(|| {
        ["Swipe me left", "Press and hold me", "Delete me"]
            .iter()
            .enumerate()
            .map(|(index, title)| Row {
                id: u32::try_from(index).unwrap_or(0) + 1,
                title: (*title).to_owned(),
                pinned: false,
            })
            .collect()
    })
}

pub async fn gestures(session: Session) -> laravel::Result<Screen> {
    let mut rows = rows(&session);
    // Pinned first: a pinned row moves up, and the phone animates it there...
    rows.sort_by_key(|row| !row.pinned);
    screen("gallery.gestures", data! { rows })
}

pub async fn add(session: Session) -> Redirect {
    let mut rows = rows(&session);
    let id = rows.iter().map(|row| row.id).max().unwrap_or(0) + 1;
    rows.push(Row {
        id,
        title: format!("Row {id}"),
        pinned: false,
    });
    session.put("rows", rows);
    Redirect::to("/gestures")
}

#[derive(Deserialize)]
pub struct Id {
    id: u32,
}

pub async fn pin(Params(Id { id }): Params<Id>, session: Session) -> Redirect {
    let mut rows = rows(&session);
    for row in rows.iter_mut().filter(|row| row.id == id) {
        row.pinned = !row.pinned;
    }
    session.put("rows", rows);
    Redirect::to("/gestures")
}

pub async fn delete(Params(Id { id }): Params<Id>, session: Session) -> Redirect {
    let mut rows = rows(&session);
    // Kept, for Undo to bring back...
    if let Some(deleted) = rows.iter().find(|row| row.id == id).cloned() {
        session.flash("status", format!("Deleted “{}”", deleted.title));
        session.flash("undo", true);
        session.put("deleted", deleted);
    }
    rows.retain(|row| row.id != id);
    session.put("rows", rows);
    Redirect::to("/gestures")
}

/// Undo: the row last deleted, back where it was.
pub async fn restore(session: Session) -> Redirect {
    let mut rows = rows(&session);
    if let Some(deleted) = session.pull::<Row>("deleted") {
        session.flash("status", format!("Restored “{}”", deleted.title));
        rows.push(deleted);
        rows.sort_by_key(|row| row.id);
        session.put("rows", rows);
    }
    Redirect::to("/gestures")
}

#[laravel::input]
#[validate(anyone)]
pub struct Rename {
    #[validate(required, max_length(40))]
    title: String,
}

/// Rename a row, with the name its menu's Rename asked for.
pub async fn rename(Params(Id { id }): Params<Id>, session: Session, Valid(form): Valid<Rename>) -> Redirect {
    let mut rows = rows(&session);
    for row in rows.iter_mut().filter(|row| row.id == id) {
        row.title = form.title.trim().to_owned();
    }
    session.put("rows", rows);
    Redirect::to("/gestures")
}

pub async fn reset_rows(session: Session) -> Redirect {
    session.forget("rows");
    Redirect::to("/gestures")
}

#[laravel::query]
pub struct Back {
    back: Option<String>,
}

/// What a screen sent, shown back on it: each value as the app gets it.
pub async fn echo(Query(Back { back }): Query<Back>, session: Session, request: Request) -> laravel::Result<Redirect> {
    let values: Map<String, Value> = request.json()?;
    let mut sent: Vec<String> = values.iter().map(|(name, value)| format!("{name}: {value}")).collect();
    sent.sort();
    session.flash("status", format!("Sent {}", sent.join(", ")));
    // Back to a screen of the gallery's own...
    let back = back
        .filter(|back| back.starts_with('/') && !back.starts_with("//"))
        .unwrap_or_else(|| "/".to_owned());
    Ok(Redirect::to(back))
}

/// The notes on the navigation screen, which a sheet adds to.
fn notes(session: &Session) -> Vec<String> {
    session
        .get("notes")
        .unwrap_or_else(|| vec!["Groceries".to_owned(), "Ideas for the weekend".to_owned()])
}

pub async fn navigation(session: Session) -> laravel::Result<Screen> {
    screen("gallery.navigation", data! { notes => notes(&session) })
}

pub async fn pushed() -> laravel::Result<Screen> {
    screen("gallery.pushed", ())
}

pub async fn new_note() -> laravel::Result<Screen> {
    screen("gallery.new-note", ())
}

#[laravel::input]
#[validate(anyone)]
pub struct NewNote {
    #[validate(required, max_length(60))]
    title: String,
}

/// Add a note, from the sheet: back to the notes under it, which closes it.
pub async fn add_note(session: Session, Valid(form): Valid<NewNote>) -> Redirect {
    let mut notes = notes(&session);
    let title = form.title.trim().to_owned();
    session.flash("status", format!("Added “{title}”"));
    notes.push(title);
    session.put("notes", notes);
    Redirect::to("/navigation")
}

pub async fn sheet() -> laravel::Result<Screen> {
    screen("gallery.sheet", ())
}

pub async fn sheet_more() -> laravel::Result<Screen> {
    screen("gallery.sheet-more", ())
}

pub async fn about() -> laravel::Result<Screen> {
    screen("gallery.about", ())
}

#[laravel::query]
pub struct Find {
    q: Option<String>,
    page: Option<usize>,
}

/// How many waypoints a page has.
const PER_PAGE: usize = 15;

/// Waypoints, searched by name, a page at a time: the next page's rows join these as the list
/// is scrolled to its end.
pub async fn lists(Query(Find { q, page }): Query<Find>) -> laravel::Result<Screen> {
    let q = q.unwrap_or_default().trim().to_owned();
    let page = page.unwrap_or(1).max(1);
    let found: Vec<String> = (1..=60)
        .map(|number| format!("Waypoint {number}"))
        .filter(|name| name.to_lowercase().contains(&q.to_lowercase()))
        .collect();
    let rows: Vec<&String> = found.iter().skip((page - 1) * PER_PAGE).take(PER_PAGE).collect();
    let more = if found.len() > page * PER_PAGE {
        let query = if q.is_empty() {
            String::new()
        } else {
            format!("q={}&", encode(&q))
        };
        format!("/lists?{query}page={}", page + 1)
    } else {
        String::new()
    };
    screen(
        "gallery.lists",
        data! { q, rows, more, found => found.len(), photos => vec![1, 2, 3, 4, 5, 6] },
    )
}

/// `text` for a query string.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[derive(Deserialize)]
pub struct Photo {
    photo: u32,
}

pub async fn photo(Params(Photo { photo }): Params<Photo>) -> laravel::Result<Screen> {
    screen("gallery.photo", data! { photo })
}

/// The phone's own pickers and screens, with what was last picked, and whether the phone is
/// saving its battery: the example plugin's (examples/plugins/battery-saver), which the screen
/// asks again as that changes.
pub async fn phone(session: Session) -> laravel::Result<Screen> {
    let battery = match laranative_plugin_battery_saver::is_on().await {
        Ok(true) => "On: the phone is saving its battery".to_owned(),
        Ok(false) => "Off".to_owned(),
        Err(laranative::Error::Unavailable) => "Open Gallery in the app to see".to_owned(),
        Err(error) => error.to_string(),
    };
    screen(
        "gallery.phone",
        data! {
            file => session.get::<String>("file"),
            contact => session.get::<String>("contact"),
            image => session.get::<String>("image"),
            awake => session.get::<bool>("awake").unwrap_or(false),
            upright => session.get::<bool>("upright").unwrap_or(false),
            battery,
            changed => laranative_plugin_battery_saver::CHANGED,
        },
    )
}

/// Say what came of a call to the phone: `done`, or why it didn't.
pub(super) fn told(session: &Session, result: Result<impl Sized, laranative::Error>, done: &str) {
    match result {
        Ok(_) if done.is_empty() => {}
        Ok(_) => session.flash("status", done),
        Err(laranative::Error::Unavailable) => {
            session.flash("status", "That needs the phone: open Gallery in the app.")
        }
        Err(error) => session.flash("status", error.to_string()),
    }
}

pub async fn pick_file(session: Session) -> Redirect {
    match laranative::file::picker().pick().await {
        Ok(files) => match files.first() {
            Some(file) => {
                session.put(
                    "file",
                    format!("{} · {} · {} bytes", file.name, file.mime_type, file.size),
                );
                session.flash("status", format!("Kept {}", file.name));
                // An image can go to the library...
                if file.mime_type.starts_with("image/") {
                    session.put("image", file.path.clone());
                } else {
                    session.forget("image");
                }
            }
            None => session.flash("status", "No file picked"),
        },
        Err(error) => told(&session, Err::<(), _>(error), ""),
    }
    Redirect::to("/phone")
}

pub async fn pick_contact(session: Session) -> Redirect {
    match laranative::contacts::phone_number().await {
        Ok(Some(picked)) => session.put("contact", format!("{}: {}", picked.name, picked.value)),
        Ok(None) => session.flash("status", "No one picked"),
        Err(error) => told(&session, Err::<(), _>(error), ""),
    }
    Redirect::to("/phone")
}

pub async fn add_to_calendar(session: Session) -> Redirect {
    use laranative::calendar::Outcome;

    let tomorrow = std::time::SystemTime::now() + std::time::Duration::from_secs(24 * 60 * 60);
    let added = laranative::calendar::event("The quest's finale")
        .starts(tomorrow)
        .location("The park")
        .add()
        .await;
    // What became of it: iOS says, and Android only that its calendar opened...
    let said = match &added {
        Ok(Outcome::Saved) => "Saved to your calendar",
        Ok(Outcome::Cancelled) => "Not added to your calendar",
        Ok(Outcome::Opened) => "Your calendar opened, to add it there",
        Err(_) => "",
    };
    told(&session, added, said);
    Redirect::to("/phone")
}

/// A switch on the phone screen, as it was switched: `name` in what it sent.
pub(super) fn switched(request: &Request, name: &str) -> laravel::Result<bool> {
    let values: Map<String, Value> = request.json()?;
    Ok(values.get(name).and_then(Value::as_bool).unwrap_or(false))
}

pub async fn keep_awake(session: Session, request: Request) -> laravel::Result<Redirect> {
    let on = switched(&request, "awake")?;
    told(&session, laranative::system::keep_awake(on).await, "");
    session.put("awake", on);
    Ok(Redirect::to("/phone"))
}

pub async fn hold_upright(session: Session, request: Request) -> laravel::Result<Redirect> {
    use laranative::system::Orientation;

    let upright = switched(&request, "upright")?;
    let orientation = if upright {
        Orientation::Portrait
    } else {
        Orientation::Any
    };
    told(&session, laranative::system::lock_orientation(orientation).await, "");
    session.put("upright", upright);
    Ok(Redirect::to("/phone"))
}

/// A place on the media screen's map.
#[derive(Serialize)]
struct Place {
    name: &'static str,
    note: &'static str,
    latitude: f64,
    longitude: f64,
}

pub async fn media() -> laravel::Result<Screen> {
    let places = [
        Place {
            name: "The Sky Tower",
            note: "328 m up",
            latitude: -36.8485,
            longitude: 174.7622,
        },
        Place {
            name: "Maungawhau",
            note: "Mount Eden's crater",
            latitude: -36.8763,
            longitude: 174.7643,
        },
        Place {
            name: "The Domain",
            note: "The city's oldest park",
            latitude: -36.8606,
            longitude: 174.7778,
        },
    ];
    screen("gallery.media", data! { places })
}

pub async fn save_to_photos(session: Session) -> Redirect {
    if let Some(image) = session.get::<String>("image") {
        told(&session, laranative::photos::save(&image).await, "Saved to Photos");
    }
    Redirect::to("/phone")
}

pub async fn ask_for_rating(session: Session) -> Redirect {
    told(
        &session,
        laranative::review::request().await,
        "Asked: the phone decides whether it shows",
    );
    Redirect::to("/phone")
}

pub async fn look_up_products(session: Session) -> Redirect {
    match laranative::purchases::products(["premium"]).await {
        Ok(products) => session.flash(
            "status",
            format!("The store has {} of Gallery's 1 product", products.len()),
        ),
        Err(error) => told(&session, Err::<(), _>(error), ""),
    }
    Redirect::to("/phone")
}
