//! Organiser mode: making quests, their answer keys and the codes to print, and resetting a
//! quest's progress. It opens with a face or fingerprint in the app, and with the organiser key on
//! the website (see `crate::organiser`).

use laranative::view::{Screen, button, card, empty, field, image, item, section, submit, text, toggle, visit};
use laravel::inertia::{self, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::routing::Params;
use laravel::session::Session;
use serde::Serialize;

use super::buzz;
use super::home::{png, svg};
use crate::http::screens::{self, ACCENT};
use crate::models::{Checkpoint, Find, Kind, Quest, QuestResult, Run};
use crate::organiser::{self, Unlock};
use crate::{answers, media};

#[derive(Serialize)]
struct Made {
    id: i64,
    code: String,
    title: String,
    local: bool,
    checkpoints: usize,
    runs: u64,
    results: u64,
}

pub async fn show(session: Session) -> laravel::Result<Response> {
    let unlocked = organiser::is_unlocked(&session);
    let mut quests = Vec::new();
    if unlocked {
        for quest in Quest::query().latest(Quest::id).get().await? {
            quests.push(Made {
                checkpoints: quest.checkpoints().await?.len(),
                runs: Run::query().filter(Run::quest_id.eq(quest.id)).count().await?,
                results: QuestResult::query()
                    .filter(QuestResult::quest_code.eq(&quest.code))
                    .count()
                    .await?,
                local: quest.is_local(),
                id: quest.id,
                code: quest.code,
                title: quest.title,
            });
        }
    }
    // The website, in a browser: a page...
    if !crate::play::is_allowed() {
        return Ok(inertia::render(
            "Organiser",
            props! { unlocked => unlocked, needsKey => organiser::needs_key(), quests => quests },
        )
        .into_response());
    }

    // ...and the phone: a native screen, which a face or fingerprint opens.
    let screen = Screen::new("Organiser mode")
        .accent(ACCENT)
        .message(screens::status(&session))
        .child(text("Make quests, print their codes, see the answers, and reset a quest to play it again.").muted());
    if !unlocked {
        let mut screen = screen;
        if organiser::needs_key() {
            screen = screen.child(section([field("key").label("Organiser key").secret()]));
        }
        let unlock = if laranative::is_available() {
            "Unlock with your face or fingerprint"
        } else {
            "Open organiser mode"
        };
        return Ok(screen
            .child(
                button(unlock, submit("/organiser/unlock"))
                    .icon("fingerprint")
                    .full_width(),
            )
            .into_response());
    }
    let quests: Vec<_> = quests
        .into_iter()
        .map(|quest| {
            let mut about = format!("{} checkpoints · {} played here", quest.checkpoints, quest.runs);
            if quest.local {
                about.push_str(&format!(" · {} on the leaderboard", quest.results));
            }
            item(quest.title)
                .subtitle(about)
                .detail(quest.code)
                .on(visit(format!("/organiser/quests/{}", quest.id)))
        })
        .collect();
    Ok(screen
        .action("lock", "Lock organiser mode", submit("/organiser/lock"))
        .child(
            button("Make a quest", visit("/organiser/quests/new"))
                .icon("add")
                .full_width(),
        )
        .child(section(quests).title("Quests"))
        .into_response())
}

#[laravel::input]
#[validate(anyone)]
pub struct Key {
    #[validate(max_length(200))]
    key: Option<String>,
}

pub async fn unlock(session: Session, Valid(form): Valid<Key>) -> laravel::Result<Redirect> {
    match organiser::unlock(&session, form.key.as_deref()).await {
        Ok(Unlock::Opened) => buzz(laranative::haptics::Feedback::Success).await,
        Ok(Unlock::Refused) => {
            buzz(laranative::haptics::Feedback::Error).await;
            session.flash("status", "Organiser mode stays closed.");
        }
        Ok(Unlock::NoKey) => session.flash(
            "status",
            "Organiser mode needs a key: set QUEST_ORGANISER_KEY in the server's .env.",
        ),
        Err(error) => session.flash("status", error.to_string()),
    }
    Ok(Redirect::to("/organiser"))
}

pub async fn lock(session: Session) -> laravel::Result<Redirect> {
    organiser::lock(&session);
    Ok(Redirect::to("/"))
}

/// Make a quest: on the website, a form with all its checkpoints; on the phone, the quest first,
/// then its checkpoints one at a time.
pub async fn create() -> laravel::Result<Response> {
    if !crate::play::is_allowed() {
        return Ok(inertia::render("CreateQuest", props! {}).into_response());
    }
    Ok(Screen::new("Make a quest")
        .accent(ACCENT)
        .child(section([
            field("title").label("Title").placeholder("Round the Block"),
            field("intro").label("What to tell the teams").multiline(),
            field("minutes").label("Minutes to play").number().value("30"),
        ]))
        .child(
            text("Then add its checkpoints: codes to scan, riddles, photos and songs.")
                .caption()
                .muted(),
        )
        .child(button("Make the quest", submit("/organiser/quests/new")).full_width())
        .into_response())
}

#[laravel::input]
#[validate(anyone)]
pub struct QuestDetails {
    #[validate(required, max_length(80))]
    title: String,
    #[validate(max_length(1000))]
    intro: Option<String>,
    /// As the phone's number field sends it: empty for no time limit.
    #[validate(max_length(3))]
    minutes: Option<String>,
}

/// Make a quest on the phone, with no checkpoints yet: its screen adds them.
pub async fn start(session: Session, Valid(form): Valid<QuestDetails>) -> laravel::Result<Redirect> {
    let minutes = match form
        .minutes
        .as_deref()
        .map(str::trim)
        .filter(|minutes| !minutes.is_empty())
    {
        None => None,
        Some(minutes) => match minutes.parse::<i64>() {
            Ok(minutes @ 1..=600) => Some(minutes),
            _ => {
                session.flash("status", "Minutes to play: from 1 to 600, or none for no time limit.");
                return Ok(Redirect::to("/organiser/quests/new"));
            }
        },
    };
    let mut code = answers::new_code();
    while Quest::by_code(&code).await?.is_some() {
        code = answers::new_code();
    }
    let quest = create!(Quest {
        code,
        title: form.title.trim().to_owned(),
        intro: form.intro.unwrap_or_default().trim().to_owned(),
        minutes,
    })
    .await?;
    session.flash("status", "Now add its checkpoints");
    Ok(Redirect::to(format!("/organiser/quests/{}", quest.id)))
}

#[derive(serde::Deserialize)]
pub struct KindName {
    kind: String,
}

/// A checkpoint of `kind` to add to the quest: what it's called, its clue, its answer for a
/// riddle, its points, and whether it's where the organiser's standing.
pub async fn new_checkpoint(quest: Quest, Params(KindName { kind }): Params<KindName>) -> laravel::Result<Response> {
    let Some(kind) = Kind::parse(&kind).filter(|_| quest.is_local()) else {
        return Ok(laravel::abort(404).into_response());
    };
    let mut fields = vec![
        field("title")
            .label("What it's called")
            .placeholder("The old oak")
            .into(),
        field("clue").label("The clue").multiline().into(),
    ];
    if kind == Kind::Answer {
        fields.push(field("answer").label("The answer").into());
    }
    fields.push(field("points").label("Points").number().value("10").into());
    let note = match kind {
        Kind::Scan => "It gets a code of its own, to print and hide there.",
        Kind::Answer => "Teams type the answer: capitals and punctuation don't count.",
        Kind::Photo => "Teams take a photo of what the clue asks for.",
        Kind::Voice => "Teams record their answer: sing it, say it, shout it.",
    };
    Ok(Screen::new(screens::label(kind))
        .accent(ACCENT)
        .child(section::<laranative::view::Node>(fields))
        .child(text(note).caption().muted())
        .child(section([
            toggle("here", "It's here, where I'm standing", false).subtitle("Teams see how far it is, and which way")
        ]))
        .child(
            button(
                "Add the checkpoint",
                submit(format!(
                    "/organiser/quests/{}/checkpoints/new/{}",
                    quest.id,
                    kind.name()
                )),
            )
            .full_width(),
        )
        .into_response())
}

#[laravel::input]
#[validate(anyone)]
pub struct CheckpointDetails {
    #[validate(required, max_length(80))]
    title: String,
    #[validate(required, max_length(500))]
    clue: String,
    #[validate(max_length(200))]
    answer: Option<String>,
    #[validate(max_length(3))]
    points: Option<String>,
    here: Option<bool>,
}

/// Add a checkpoint to the quest, last.
pub async fn add_checkpoint(
    quest: Quest,
    Params(KindName { kind }): Params<KindName>,
    session: Session,
    Valid(form): Valid<CheckpointDetails>,
) -> laravel::Result<Redirect> {
    let Some(kind) = Kind::parse(&kind).filter(|_| quest.is_local()) else {
        return Ok(Redirect::to("/organiser"));
    };
    let again = Redirect::to(format!(
        "/organiser/quests/{}/checkpoints/new/{}",
        quest.id,
        kind.name()
    ));
    let answer = match kind {
        Kind::Scan => Some(answers::qr_content(&quest.code)),
        Kind::Answer => match form
            .answer
            .as_deref()
            .map(str::trim)
            .filter(|answer| !answer.is_empty())
        {
            Some(answer) => Some(answer.to_owned()),
            None => {
                session.flash("status", "A riddle needs its answer.");
                return Ok(again);
            }
        },
        Kind::Photo | Kind::Voice => None,
    };
    let points = match form
        .points
        .as_deref()
        .map(str::trim)
        .filter(|points| !points.is_empty())
    {
        None => 10,
        Some(points) => match points.parse::<i64>() {
            Ok(points @ 1..=100) => points,
            _ => {
                session.flash("status", "Points: from 1 to 100.");
                return Ok(again);
            }
        },
    };
    // Where it is, if it's where the organiser's standing: the phone asks first, if it must...
    let mut position = None;
    if form.here == Some(true) {
        match laranative::geolocation::current_position().await {
            Ok(here) => position = Some((here.latitude, here.longitude)),
            Err(error) => {
                session.flash("status", format!("Its place couldn't be found: {error}"));
                return Ok(again);
            }
        }
    }
    let count = i64::try_from(quest.checkpoints().await?.len()).unwrap_or_default();
    create!(Checkpoint {
        quest_id: quest.id,
        position: count + 1,
        title: form.title.trim().to_owned(),
        clue: form.clue.trim().to_owned(),
        kind: kind.name().to_owned(),
        answer_hash: answer.as_deref().map(|answer| answers::hash(&quest.code, answer)),
        answer,
        latitude: position.map(|(latitude, _)| latitude),
        longitude: position.map(|(_, longitude)| longitude),
        points,
    })
    .await?;
    session.flash("status", format!("{} is checkpoint {}", form.title.trim(), count + 1));
    Ok(Redirect::to(format!("/organiser/quests/{}", quest.id)))
}

#[laravel::input]
#[validate(anyone)]
pub struct NewQuest {
    #[validate(required, max_length(80))]
    title: String,
    #[validate(max_length(1000))]
    intro: Option<String>,
    #[validate(min_value(1), max_value(600))]
    minutes: Option<i64>,
    #[validate(required, max_items(30))]
    checkpoints: Vec<NewCheckpoint>,
}

#[laravel::input]
pub struct NewCheckpoint {
    #[validate(required, max_length(80))]
    title: String,
    #[validate(required, max_length(500))]
    clue: String,
    #[validate(required, one_of(["scan", "photo", "answer", "voice"]))]
    kind: String,
    #[validate(required_if(kind, "answer"), max_length(200))]
    answer: Option<String>,
    #[validate(min_value(1), max_value(100))]
    points: Option<i64>,
    #[validate(between(-90.0, 90.0))]
    latitude: Option<f64>,
    #[validate(between(-180.0, 180.0))]
    longitude: Option<f64>,
}

/// Make a quest. A scan checkpoint gets a code of its own to print; an answer checkpoint's answer
/// is kept here, and only its hash goes to phones.
pub async fn store(session: Session, Valid(form): Valid<NewQuest>) -> laravel::Result<Redirect> {
    let quest = laravel::db::transaction(async |_| {
        // A code no other quest here has...
        let mut code = answers::new_code();
        while Quest::by_code(&code).await?.is_some() {
            code = answers::new_code();
        }
        let quest = create!(Quest {
            code: code.clone(),
            title: form.title.trim().to_owned(),
            intro: form.intro.clone().unwrap_or_default().trim().to_owned(),
            minutes: form.minutes,
        })
        .await?;
        for (position, checkpoint) in form.checkpoints.iter().enumerate() {
            let kind = Kind::parse(&checkpoint.kind).unwrap_or(Kind::Photo);
            let answer = match kind {
                Kind::Scan => Some(answers::qr_content(&code)),
                Kind::Answer => checkpoint.answer.as_deref().map(|answer| answer.trim().to_owned()),
                Kind::Photo | Kind::Voice => None,
            };
            create!(Checkpoint {
                quest_id: quest.id,
                position: i64::try_from(position).unwrap_or_default() + 1,
                title: checkpoint.title.trim().to_owned(),
                clue: checkpoint.clue.trim().to_owned(),
                kind: kind.name().to_owned(),
                answer_hash: answer.as_deref().map(|answer| answers::hash(&code, answer)),
                answer,
                latitude: checkpoint
                    .latitude
                    .zip(checkpoint.longitude)
                    .map(|(latitude, _)| latitude),
                longitude: checkpoint
                    .latitude
                    .zip(checkpoint.longitude)
                    .map(|(_, longitude)| longitude),
                points: checkpoint.points.unwrap_or(10),
            })
            .await?;
        }
        Ok(quest)
    })
    .await?;
    session.flash(
        "status",
        format!("{} is ready: its code is {}", quest.title, quest.code),
    );
    Ok(Redirect::to(format!("/organiser/quests/{}", quest.id)))
}

/// A quest's answer key, and the codes to print: its join code, and one for each scan
/// checkpoint. A quest from another server has no answers here, only their hashes. On the phone,
/// a native screen, which adds checkpoints too.
pub async fn key(quest: Quest, session: Session) -> laravel::Result<Response> {
    let checkpoints = quest.checkpoints().await?;
    if !crate::play::is_allowed() {
        return answer_key_page(quest, &checkpoints);
    }

    let local = quest.is_local();
    let runs = Run::query().filter(Run::quest_id.eq(quest.id)).count().await?;
    let mut about = vec![format!("Code {}", quest.code)];
    if let Some(minutes) = quest.minutes {
        about.push(format!("{minutes} minutes"));
    }
    let mut screen = Screen::new(quest.title.clone())
        .accent(ACCENT)
        .refreshable()
        .message(screens::status(&session))
        .child(text(about.join(" · ")).muted());

    // Its checkpoints, with their answers, and the codes to hide at the scan ones...
    if checkpoints.is_empty() {
        screen = screen.child(
            empty("No checkpoints yet")
                .icon("place")
                .message("Add the first one below."),
        );
    } else {
        let mut list = Vec::new();
        for checkpoint in &checkpoints {
            let kind = checkpoint.challenge();
            let answer = match (kind, &checkpoint.answer) {
                (Kind::Answer, Some(answer)) if local => format!("{} · “{answer}”", screens::label(kind)),
                _ => screens::label(kind).to_owned(),
            };
            list.push(
                item(format!("{}. {}", checkpoint.position, checkpoint.title))
                    .subtitle(answer)
                    .detail(format!("{} points", checkpoint.points))
                    .icon(screens::icon(kind)),
            );
        }
        screen = screen.child(section(list).title("Checkpoints"));
        if !local {
            screen = screen.child(
                text("Its answers are on its server: phones only get their hashes.")
                    .caption()
                    .muted(),
            );
        }
        let codes: Vec<_> = checkpoints
            .iter()
            .filter(|checkpoint| local && checkpoint.challenge() == Kind::Scan && checkpoint.answer.is_some())
            .map(|checkpoint| {
                card([
                    text(format!("{}. {}", checkpoint.position, checkpoint.title))
                        .bold()
                        .into(),
                    laranative::view::Node::from(
                        image(format!(
                            "/organiser/quests/{}/checkpoints/{}/qr.png",
                            quest.id, checkpoint.id
                        ))
                        .height(220.0)
                        .contain()
                        .alt(format!("The code for {}", checkpoint.title)),
                    ),
                ])
            })
            .collect();
        if !codes.is_empty() {
            screen = screen.child(text("Codes to hide").headline()).children(codes);
        }
    }

    if local {
        let base = format!("/organiser/quests/{}/checkpoints/new", quest.id);
        screen = screen.child(
            section([Kind::Scan, Kind::Answer, Kind::Photo, Kind::Voice].map(|kind| {
                item(screens::label(kind))
                    .icon(screens::icon(kind))
                    .on(visit(format!("{base}/{}", kind.name())))
            }))
            .title("Add a checkpoint"),
        );
    }
    if runs > 0 {
        screen = screen.child(
            button(
                "Play it again",
                submit(format!("/organiser/quests/{}/reset", quest.id))
                    .confirm("Play it again? Its runs on this phone are forgotten.", "Reset"),
            )
            .icon("refresh")
            .outlined()
            .full_width(),
        );
    }
    Ok(screen
        .child(
            button(
                "Delete the quest",
                submit(format!("/organiser/quests/{}", quest.id))
                    .method("DELETE")
                    .confirm_destructive(
                        format!("Delete {}?", quest.title),
                        "Its checkpoints, its runs and its leaderboard go too.",
                        "Delete",
                    ),
            )
            .icon("delete")
            .plain()
            .danger()
            .full_width(),
        )
        .into_response())
}

/// The answer key as the website's page.
fn answer_key_page(quest: Quest, checkpoints: &[Checkpoint]) -> laravel::Result<Response> {
    let key: Vec<_> = checkpoints
        .iter()
        .map(|checkpoint| {
            serde_json::json!({
                "id": checkpoint.id,
                "position": checkpoint.position,
                "title": checkpoint.title,
                "clue": checkpoint.clue,
                "kind": checkpoint.kind,
                "points": checkpoint.points,
                "answer": (checkpoint.challenge() == Kind::Answer).then_some(&checkpoint.answer),
                "qr": (checkpoint.challenge() == Kind::Scan && checkpoint.answer.is_some())
                    .then(|| format!("/organiser/quests/{}/checkpoints/{}/qr", quest.id, checkpoint.id)),
            })
        })
        .collect();
    let joinable = quest.is_local();
    let join_url = joinable.then(|| format!("{}/join/{}", laravel::config().app.url, quest.code));
    Ok(inertia::render(
        "AnswerKey",
        props! {
            quest => quest.clone(),
            checkpoints => key,
            joinUrl => join_url,
            joinQr => joinable.then(|| format!("/join/{}/qr", quest.code)),
        },
    )
    .into_response())
}

#[derive(serde::Deserialize)]
pub struct CheckpointId {
    checkpoint: i64,
}

/// A scan checkpoint's code, to print and hide there.
pub async fn qr(quest: Quest, Params(CheckpointId { checkpoint }): Params<CheckpointId>) -> laravel::Result<Response> {
    Ok(match code(&quest, checkpoint).await? {
        Some(content) => svg(&content),
        None => laravel::abort(404).into_response(),
    })
}

/// A scan checkpoint's code as PNG, for the phone's answer key.
pub async fn qr_png(
    quest: Quest,
    Params(CheckpointId { checkpoint }): Params<CheckpointId>,
) -> laravel::Result<Response> {
    Ok(match code(&quest, checkpoint).await? {
        Some(content) => png(&content),
        None => laravel::abort(404).into_response(),
    })
}

/// What the scan checkpoint `id` in `quest` says, if it's one.
async fn code(quest: &Quest, id: i64) -> laravel::Result<Option<String>> {
    Ok(Checkpoint::find(id)
        .await?
        .filter(|checkpoint| checkpoint.quest_id == quest.id && checkpoint.challenge() == Kind::Scan)
        .and_then(|checkpoint| checkpoint.answer))
}

/// Delete a quest, its runs and their files, and its leaderboard.
pub async fn destroy(quest: Quest, session: Session) -> laravel::Result<Redirect> {
    let runs = Run::query().filter(Run::quest_id.eq(quest.id)).get().await?;
    laravel::db::transaction(async |_| {
        for run in &runs {
            Find::query().filter(Find::run_id.eq(run.id)).delete().await?;
        }
        Run::query().filter(Run::quest_id.eq(quest.id)).delete().await?;
        Checkpoint::query()
            .filter(Checkpoint::quest_id.eq(quest.id))
            .delete()
            .await?;
        QuestResult::query()
            .filter(QuestResult::quest_code.eq(&quest.code))
            .delete()
            .await?;
        Quest::query().filter(Quest::id.eq(quest.id)).delete().await?;
        Ok(())
    })
    .await?;
    for run in &runs {
        crate::play::cancel_reminders(run).await;
        media::forget(run.id).await;
    }
    session.flash("status", format!("{} is deleted", quest.title));
    Ok(Redirect::to("/organiser"))
}
