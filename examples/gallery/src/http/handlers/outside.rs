//! What the phone does in a pocket: follows its owner, lights the way, reminds them, and tells the
//! app when they're back.

use std::sync::{Mutex, MutexGuard, PoisonError};

use laranative::view::{Screen, screen};
use laranative::{NativeEvent, geolocation, notifications, system};
use laravel::cache;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::time::ToSpan;
use laravel::view::data;
use serde::{Deserialize, Serialize};

use super::gallery::{switched, told};

/// The reminder's notification: showing another with its id takes its place.
const REMINDER: i32 = 1;

/// Where the listener keeps what the phone told it, for the screen: it has no session of its own.
const PLACE: &str = "outside.place";
const AWAY: &str = "outside.away";

/// What the owner switched on. The phone turns it all off when the app closes, so the app forgets
/// it then too, as a session wouldn't.
#[derive(Clone, Copy)]
struct On {
    follow: bool,
    torch: bool,
    private: bool,
}

fn on() -> MutexGuard<'static, On> {
    static ON: Mutex<On> = Mutex::new(On {
        follow: false,
        torch: false,
        private: false,
    });
    ON.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Serialize, Deserialize)]
struct Place {
    at: String,
    accuracy: i64,
    moves: u32,
}

pub async fn index() -> laravel::Result<Screen> {
    let On { follow, torch, private } = *on();
    let reminders = match notifications::pending().await {
        Ok(pending) if pending.is_empty() => "No reminder is set.".to_owned(),
        Ok(pending) => format!("Reminders set: {}. They come with Gallery closed too.", pending.len()),
        Err(laranative::Error::Unavailable) => "Open Gallery in the app for reminders.".to_owned(),
        Err(error) => error.to_string(),
    };
    screen(
        "gallery.outside",
        data! {
            follow,
            torch,
            private,
            place => cache::get::<Place>(PLACE).await?,
            away => cache::get::<String>(AWAY).await?,
            reminders,
            changes => [geolocation::MOVED, system::RESUMED],
        },
    )
}

/// Keep what the phone told the app by itself, for the screen, which loads again on it.
pub async fn note(event: &NativeEvent) -> laravel::Result<()> {
    if let Some(position) = geolocation::moved(event) {
        let before: Option<Place> = cache::get(PLACE).await?;
        let place = Place {
            at: format!("{:.4}, {:.4}", position.latitude, position.longitude),
            #[allow(clippy::cast_possible_truncation)]
            accuracy: position.accuracy.round() as i64,
            moves: before.map_or(0, |place| place.moves) + 1,
        };
        cache::put(PLACE, place, 1.day()).await?;
    }
    if let Some(away) = system::resumed(event) {
        cache::put(AWAY, format!("For {} seconds", away.as_secs()), 1.day()).await?;
    }
    Ok(())
}

pub async fn follow(session: Session, request: Request) -> laravel::Result<Redirect> {
    let wanted = switched(&request, "follow")?;
    let followed = if wanted {
        cache::forget(PLACE).await?;
        geolocation::watch().start().await
    } else {
        geolocation::stop_watching().await
    };
    on().follow = wanted && followed.is_ok();
    told(&session, followed, "");
    Ok(Redirect::to("/outside"))
}

pub async fn torch(session: Session, request: Request) -> laravel::Result<Redirect> {
    let wanted = switched(&request, "torch")?;
    let lit = laranative::device::flashlight(wanted).await;
    on().torch = wanted && lit.is_ok();
    told(&session, lit, "");
    Ok(Redirect::to("/outside"))
}

pub async fn keep_private(session: Session, request: Request) -> laravel::Result<Redirect> {
    let wanted = switched(&request, "private")?;
    let kept = system::privacy_screen(wanted).await;
    on().private = wanted && kept.is_ok();
    told(&session, kept, "");
    Ok(Redirect::to("/outside"))
}

/// Make a PDF, and show it.
pub async fn leaflet(session: Session) -> laravel::Result<Redirect> {
    let path = laravel::config().app.base_path.join("storage/app/leaflet.pdf");
    if let Some(folder) = path.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    tokio::fs::write(&path, pdf(&["Out and about", "Made by Gallery, on the phone."])).await?;
    told(&session, laranative::file::open(&path.to_string_lossy()).await, "");
    Ok(Redirect::to("/outside"))
}

/// A page with these lines on it, as a PDF.
fn pdf(lines: &[&str]) -> String {
    let text: String = lines.iter().map(|line| format!("({line}) Tj T* ")).collect();
    let text = format!("BT /F1 24 Tf 36 TL 72 720 Td {text}ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_owned(),
        format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let mut file = "%PDF-1.4\n".to_owned();
    // Where each object starts, which the table at the end says...
    let mut table = "0000000000 65535 f \n".to_owned();
    for (index, object) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", file.len()));
        file.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let (start, size) = (file.len(), objects.len() + 1);
    file.push_str(&format!(
        "xref\n0 {size}\n{table}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    ));
    file
}

#[laravel::input]
#[validate(anyone)]
pub struct Reminder {
    #[validate(required)]
    often: String,
    #[validate(required)]
    at: String,
}

pub async fn remind(session: Session, Valid(form): Valid<Reminder>) -> Redirect {
    let time = form
        .at
        .split_once(':')
        .and_then(|(hour, minute)| Some((hour.parse().ok()?, minute.parse().ok()?)));
    let Some((hour, minute)) = time else {
        session.flash("status", "Say when, such as 20:30");
        return Redirect::to("/outside");
    };
    let reminder = notifications::notification(REMINDER, "Time to go out").body("Gallery said it would remind you.");
    let (reminder, when) = if form.often == "monday" {
        (
            reminder.weekly(notifications::Weekday::Monday, hour, minute),
            "every Monday",
        )
    } else {
        (reminder.daily(hour, minute), "every day")
    };
    told(
        &session,
        reminder.show().await,
        &format!("You'll hear {when} at {}", form.at),
    );
    Redirect::to("/outside")
}

pub async fn forget(session: Session) -> Redirect {
    told(&session, notifications::cancel(&[REMINDER]).await, "No more reminders");
    Redirect::to("/outside")
}
