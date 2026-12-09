//! The home page, and joining a quest: by scanning its start line's code, typing its code, or
//! following its link.

use laranative::NativeEvent;
use laranative::view::{Node, Screen, button, field, item, section, submit, text, visit};
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::time::ToSpan;

use super::{buzz, tell};
use crate::http::screens::{self, ACCENT};
use crate::models::{Quest, Run};
use crate::sync::{self, Origin};
use crate::{organiser, play, results, sample};

/// A quest on the home screen: what it is, and how far the team that last played it got.
async fn quest_item(quest: Quest) -> laravel::Result<Node> {
    let checkpoints = quest.checkpoints().await?.len();
    let run = Run::last_of(quest.id).await?;
    let found = match &run {
        Some(run) => run.finds().await?.len(),
        None => 0,
    };
    // Where it came from: `quest.example.com`, or nothing for one made here...
    let from = quest
        .origin
        .as_deref()
        .and_then(|origin| url::Url::parse(origin).ok()?.host_str().map(str::to_owned));
    let mut about = vec![format!("{checkpoints} checkpoints")];
    if let Some(minutes) = quest.minutes {
        about.push(format!("{minutes} minutes"));
    }
    if let Some(from) = from {
        about.push(format!("from {from}"));
    }
    let subtitle = match &run {
        Some(run) if !run.is_finished() => format!("{} · playing · {found} of {checkpoints} found", run.team),
        Some(run) => format!("{} · {found} of {checkpoints} found", run.team),
        None => about.join(" · "),
    };
    Ok(item(quest.title.clone())
        .subtitle(subtitle)
        .detail(quest.code.clone())
        .icon("map")
        .on(visit(format!("/quests/{}", quest.id)))
        .into())
}

/// The cache key for the quest whose reminder was tapped, to open next: the tap that starts the
/// app comes before its first page.
const OPEN_NEXT: &str = "quest.open-next";

/// A time-limit reminder was tapped: open its quest.
pub async fn open_when_tapped(event: &NativeEvent) -> laravel::Result<()> {
    let Some(tap) = laranative::notifications::tapped(event) else {
        return Ok(());
    };
    if let Some(id) = tap.data["quest"].as_i64() {
        laravel::cache::put(OPEN_NEXT, id, 10.minutes()).await?;
    }
    Ok(())
}

pub async fn index(session: Session) -> laravel::Result<Response> {
    if let Some(id) = laravel::cache::pull::<i64>(OPEN_NEXT).await? {
        return Ok(Redirect::to(format!("/quests/{id}")).into_response());
    }
    // A deployed website's front page, in a browser: joining by code, and organiser mode...
    if !play::is_allowed() {
        return Ok(inertia::render("Home", props! { code => session.get::<String>("code") }).into_response());
    }

    sample::quest().await?;
    let mut quests = Vec::new();
    for quest in Quest::query().latest(Quest::id).get().await? {
        quests.push(quest_item(quest).await?);
    }
    // The server the last quest came from, to join another there...
    let server = Quest::query()
        .filter(Quest::origin.is_not_null())
        .latest(Quest::id)
        .first()
        .await?
        .and_then(|quest| quest.origin);

    let mut code = field("code").label("Or type its code").placeholder("PARK42");
    if let Some(typed) = session.get::<String>("code") {
        code = code.value(typed);
    }
    let mut address = field("server")
        .label("Its server")
        .placeholder("https://quest.example.com");
    if let Some(server) = server {
        address = address.value(server);
    }
    Ok(Screen::new("Quest")
        .accent(ACCENT)
        .refreshable()
        .message(screens::status(&session))
        .action("settings", "Settings", visit("/settings"))
        .child(text("Join a quest").headline())
        .child(
            text("Scan the code at the start line, or type it in. Then find the checkpoints with your team before time runs out.")
                .muted(),
        )
        .child(button("Scan to join a quest", submit("/join/scan")).icon("qr").full_width())
        .child(section([code, address]))
        .child(button("Join", submit("/join")).tonal().full_width())
        .child(section(quests).title("Your quests"))
        .child(section([item("Organiser mode").icon("lock").on(visit("/organiser"))]))
        .into_response())
}

#[laravel::input]
#[validate(anyone)]
pub struct Join {
    #[validate(required, max_length(12))]
    code: String,
    #[validate(max_length(200))]
    server: Option<String>,
}

/// Join a quest by its code: one here already, or one on the server given.
pub async fn join(session: Session, Valid(form): Valid<Join>) -> laravel::Result<Redirect> {
    let Some(code) = sync::code(&form.code) else {
        session.flash("status", "A quest's code is 4 to 12 letters and numbers.");
        return Ok(Redirect::to("/"));
    };
    // A website's front page: the quest's join page...
    if !play::is_allowed() {
        return Ok(Redirect::to(format!("/join/{code}")));
    }
    if let Some(quest) = Quest::by_code(&code).await? {
        return Ok(Redirect::to(format!("/quests/{}", quest.id)));
    }
    let server = form.server.filter(|server| !server.trim().is_empty());
    let Some(origin) = server.as_deref().and_then(Origin::parse) else {
        session.flash("code", code);
        session.flash(
            "status",
            if server.is_some() {
                "That server address won't do: it starts https://"
            } else {
                "Which server is the quest on? Add its address, or scan the quest's code."
            },
        );
        return Ok(Redirect::to("/"));
    };
    Ok(download(&session, &origin, &code).await)
}

/// Scan a quest's join code, at its start line, and join it.
pub async fn scan(session: Session) -> laravel::Result<Redirect> {
    let scanned = match laranative::scanner::scan().await {
        Ok(Some(scanned)) => scanned,
        Ok(None) => return Ok(Redirect::to("/")),
        Err(error) => {
            tell(&session, Err::<(), _>(error), "");
            return Ok(Redirect::to("/"));
        }
    };
    let Some((origin, code)) = sync::join_link(&scanned.content) else {
        buzz(laranative::haptics::Feedback::Error).await;
        let checkpoint = scanned.content.starts_with("QUEST ");
        session.flash(
            "status",
            if checkpoint {
                "That's a checkpoint's code: open its quest and scan it there."
            } else {
                "That isn't a quest's code."
            },
        );
        return Ok(Redirect::to("/"));
    };
    Ok(download(&session, &origin, &code).await)
}

async fn download(session: &Session, origin: &Origin, code: &str) -> Redirect {
    match sync::download(origin, code).await {
        Ok(quest) => {
            buzz(laranative::haptics::Feedback::Success).await;
            Redirect::to(format!("/quests/{}", quest.id))
        }
        Err(error) => {
            buzz(laranative::haptics::Feedback::Error).await;
            session.flash("code", code.to_owned());
            session.flash("status", error.to_string());
            Redirect::to("/")
        }
    }
}

#[laravel::query]
pub struct JoinLink {
    server: Option<String>,
}

#[derive(serde::Deserialize)]
pub struct Code {
    code: String,
}

/// A quest's join link: `https://quest.example.com/join/PARK42`. On the website, the quest's page,
/// for joining it in the app; in the app, which a link opens straight to this path, the quest.
pub async fn link(
    Params(Code { code }): Params<Code>,
    Query(link): Query<JoinLink>,
    session: Session,
) -> laravel::Result<Response> {
    let Some(code) = sync::code(&code) else {
        return Ok(laravel::abort(404).into_response());
    };
    if laranative::is_available() {
        if let Some(quest) = Quest::by_code(&code).await? {
            return Ok(Redirect::to(format!("/quests/{}", quest.id)).into_response());
        }
        let Some(origin) = link.server.as_deref().and_then(Origin::parse) else {
            session.flash("code", code);
            session.flash("status", "Scan the quest's code at its start line to join it.");
            return Ok(Redirect::to("/").into_response());
        };
        return Ok(download(&session, &origin, &code).await.into_response());
    }

    let Some(quest) = Quest::by_code(&code).await?.filter(Quest::is_local) else {
        return Ok(laravel::abort(404).into_response());
    };
    let url = laravel::config().app.url.clone();
    let join_url = format!("{url}/join/{code}");
    let board = results::leaderboard(&code)
        .await?
        .into_iter()
        .take(10)
        .collect::<Vec<_>>();
    Ok(inertia::render(
        "Join",
        props! {
            quest => quest.download().await?,
            joinUrl => join_url,
            // The app's own link, for a phone that has it: it joins from this server...
            appUrl => format!("quest://join/{code}?server={}", encode(&url)),
            leaderboard => board,
            organiser => organiser::is_unlocked(&session),
        },
    )
    .into_response())
}

/// `text`, for a URL's query.
pub fn encode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

/// A quest's join link as a QR code, for its start line.
pub async fn qr(Params(Code { code }): Params<Code>) -> laravel::Result<Response> {
    let Some(quest) = Quest::by_code(&code).await?.filter(Quest::is_local) else {
        return Ok(laravel::abort(404).into_response());
    };
    Ok(svg(&format!("{}/join/{}", laravel::config().app.url, quest.code)))
}

/// `text` as a QR code's PNG: for native screens, which draw PNG and JPEG but not SVG.
pub fn png(text: &str) -> Response {
    use laravel::http::header;

    /// Pixels a side for each of the code's squares, and the squares of white around it.
    const SCALE: usize = 8;
    const QUIET: usize = 4;

    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        return laravel::abort(422).into_response();
    };
    let modules = code.width();
    let size = (modules + 2 * QUIET) * SCALE;
    let mut pixels = vec![255u8; size * size];
    for (index, color) in code.to_colors().into_iter().enumerate() {
        if color != qrcode::Color::Dark {
            continue;
        }
        let (x, y) = ((index % modules + QUIET) * SCALE, (index / modules + QUIET) * SCALE);
        for line in y..y + SCALE {
            pixels[line * size + x..line * size + x + SCALE].fill(0);
        }
    }
    let mut bytes = Vec::new();
    let side = u32::try_from(size).unwrap_or_default();
    let mut encoder = png::Encoder::new(&mut bytes, side, side);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let written = encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&pixels));
    if written.is_err() {
        return laravel::abort(500).into_response();
    }
    bytes.with_headers([
        (header::CONTENT_TYPE, "image/png"),
        (header::CACHE_CONTROL, "private, max-age=3600"),
    ])
}

/// `text` as a QR code's SVG.
pub fn svg(text: &str) -> Response {
    use laravel::http::header;

    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        return laravel::abort(422).into_response();
    };
    let svg = code
        .render::<qrcode::render::svg::Color<'_>>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .build();
    svg.with_headers([
        (header::CONTENT_TYPE, "image/svg+xml"),
        (header::CACHE_CONTROL, "private, max-age=3600"),
    ])
}
