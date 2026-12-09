//! A checkpoint: its clue, and finding it. A code to scan, a riddle to answer, a photo to take or
//! a song to sing.
//!
//! The camera and microphone answer later, as native events: `crate::listeners` keeps what they
//! bring, and the screen loads again when the event arrives.

use laranative::NativeEvent;
use laranative::view::{
    Node, Screen, Tone, badge, button, card, column, field, icon, image, row, section, submit, text,
};
use laravel::prelude::*;
use laravel::session::Session;

use super::quests::{here, playing};
use super::{buzz, capture_id, captured, tell};
use crate::http::screens::{self, ACCENT};
use crate::media;
use crate::models::{Checkpoint, Kind, Quest, Run};
use crate::play::{self, Evidence, Outcome};

/// A checkpoint: its clue, how far and which way it is, and what finding it takes. A native
/// screen, which the camera's photo or the microphone's recording loads again once it's kept.
pub async fn show(quest: Quest, checkpoint: Checkpoint, session: Session) -> laravel::Result<Response> {
    if checkpoint.quest_id != quest.id {
        return Ok(laravel::abort(404).into_response());
    }
    let Some(run) = Run::last_of(quest.id).await? else {
        return Ok(Redirect::to(format!("/quests/{}", quest.id)).into_response());
    };
    let kind = checkpoint.challenge();
    let find = play::found(&run, &checkpoint).await?;
    let over = run.is_finished() || play::is_out_of_time(&quest, &run);
    let path = format!("/quests/{}/checkpoints/{}", quest.id, checkpoint.id);

    // The clue, and where it is from here, when both places are known...
    let mut clue: Vec<Node> = vec![
        text("Clue").caption().muted().into(),
        text(checkpoint.clue.clone()).headline().into(),
    ];
    if let Some((here, there)) = here().await.zip(checkpoint.coordinates()) {
        let metres = laranative::geolocation::distance(here, there);
        let way = if metres < 15.0 {
            "You're here!".to_owned()
        } else {
            let bearing = laranative::geolocation::bearing(here, there);
            format!("{} {}", screens::distance(metres), screens::compass(bearing))
        };
        clue.push(text(way).tone(Tone::Accent).bold().into());
    }

    let mut screen = Screen::new(checkpoint.title.clone())
        .accent(ACCENT)
        .message(screens::status(&session))
        .reload_on(laranative::camera::PHOTO_TAKEN)
        .reload_on(laranative::microphone::RECORDED)
        .child(row([
            badge(screens::label(kind)),
            badge(format!("{} points", checkpoint.points)).tone(Tone::Muted),
        ]))
        .child(card(clue));

    // Found it: the answer, the photo or the song...
    if let Some(find) = &find {
        let mut found: Vec<Node> = vec![
            icon("check-circle").size(40.0).tone(Tone::Success).into(),
            text("Found it!").title().tone(Tone::Success).into(),
        ];
        if kind == Kind::Answer
            && let Some(answer) = &find.answer
        {
            found.push(text(format!("“{answer}”")).center().into());
        }
        if find.photo.is_some() {
            let version = find.updated_at.as_second();
            found.push(
                image(format!("/finds/{}/photo?v={version}", find.id))
                    .height(260.0)
                    .corner(16.0)
                    .alt("Your photo")
                    .into(),
            );
        }
        if find.voice.is_some() {
            found.push(
                button("Play your answer", submit(format!("{path}/listen")))
                    .icon("mic")
                    .tonal()
                    .into(),
            );
        }
        screen = screen.child(card([column(found).center().spacing(8.0)]));
    }

    // ...and what finding it takes. A code or a riddle, once found, is done; a photo or a song can
    // be taken again.
    let again = matches!(kind, Kind::Photo | Kind::Voice);
    if over {
        screen = screen.child(
            text("Nothing more counts now: finish the quest to send your result.")
                .center()
                .muted(),
        );
    } else if find.is_none() || again {
        screen = match kind {
            Kind::Answer => screen
                .child(section([field("answer").placeholder("Your answer")]))
                .child(button("Check my answer", submit(format!("{path}/answer"))).full_width()),
            Kind::Scan => screen.child(
                button("Open the scanner", submit(format!("{path}/scan")))
                    .icon("qr")
                    .full_width(),
            ),
            Kind::Photo => screen.child(
                button(
                    if find.is_some() {
                        "Take another"
                    } else {
                        "Take the photo"
                    },
                    submit(format!("{path}/photo")),
                )
                .icon("camera")
                .full_width(),
            ),
            Kind::Voice => {
                let recording = laranative::microphone::status()
                    .await
                    .is_ok_and(|status| status == "recording");
                screen.child(if recording {
                    button("Recording… tap to stop", submit(format!("{path}/stop")))
                        .icon("mic")
                        .danger()
                        .full_width()
                } else {
                    button(
                        if find.is_some() {
                            "Sing it again"
                        } else {
                            "Record your answer"
                        },
                        submit(format!("{path}/record")),
                    )
                    .icon("mic")
                    .full_width()
                })
            }
        };
    }
    Ok(screen.into_response())
}

/// The checkpoint, if it's in the quest, and the run playing it.
async fn playing_at(quest: &Quest, checkpoint: &Checkpoint) -> laravel::Result<Option<Run>> {
    if checkpoint.quest_id != quest.id {
        return Ok(None);
    }
    playing(quest).await
}

fn back(quest: &Quest, checkpoint: &Checkpoint) -> Redirect {
    Redirect::to(format!("/quests/{}/checkpoints/{}", quest.id, checkpoint.id))
}

/// Say how giving evidence went, with a buzz the team feels.
async fn respond(session: &Session, outcome: Outcome, checkpoint: &Checkpoint) {
    match outcome {
        Outcome::Found => {
            buzz(laranative::haptics::Feedback::Success).await;
            session.flash("status", format!("Found it! +{} points", checkpoint.points));
        }
        Outcome::Wrong => {
            buzz(laranative::haptics::Feedback::Error).await;
            session.flash("status", "Not quite. Try again!");
        }
        Outcome::Over => session.flash("status", "Time's up: finish the quest to send your result."),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct Answer {
    #[validate(required, max_length(200))]
    answer: String,
}

/// The answer to a riddle, typed.
pub async fn answer(
    quest: Quest,
    checkpoint: Checkpoint,
    session: Session,
    Valid(form): Valid<Answer>,
) -> laravel::Result<Redirect> {
    let Some(run) = playing_at(&quest, &checkpoint).await? else {
        return Ok(back(&quest, &checkpoint));
    };
    let outcome = play::give(&quest, &run, &checkpoint, Evidence::Answer(&form.answer), here().await).await?;
    respond(&session, outcome, &checkpoint).await;
    Ok(back(&quest, &checkpoint))
}

/// Scan the code hidden at the checkpoint.
pub async fn scan(quest: Quest, checkpoint: Checkpoint, session: Session) -> laravel::Result<Redirect> {
    let Some(run) = playing_at(&quest, &checkpoint).await? else {
        return Ok(back(&quest, &checkpoint));
    };
    match laranative::scanner::scan().await {
        Ok(Some(code)) => {
            let outcome = play::give(&quest, &run, &checkpoint, Evidence::Answer(&code.content), here().await).await?;
            respond(&session, outcome, &checkpoint).await;
        }
        Ok(None) => {}
        Err(error) => tell(&session, Err::<(), _>(error), ""),
    }
    Ok(back(&quest, &checkpoint))
}

/// Take the photo the clue asks for. It arrives as a native event, which `keep_photo` keeps.
pub async fn photo(quest: Quest, checkpoint: Checkpoint, session: Session) -> laravel::Result<Redirect> {
    if let Some(run) = playing_at(&quest, &checkpoint).await? {
        tell(
            &session,
            laranative::camera::take_photo(capture_id(run.id, checkpoint.id)).await,
            "",
        );
    }
    Ok(back(&quest, &checkpoint))
}

/// Start recording a voice answer: up to a minute.
pub async fn record(quest: Quest, checkpoint: Checkpoint, session: Session) -> laravel::Result<Redirect> {
    if let Some(run) = playing_at(&quest, &checkpoint).await? {
        let result = laranative::microphone::start(capture_id(run.id, checkpoint.id), Some(60)).await;
        if result.is_ok() {
            let _ = laranative::haptics::impact(laranative::haptics::Impact::Light).await;
        }
        tell(&session, result, "Recording: tap Stop when you're done");
    }
    Ok(back(&quest, &checkpoint))
}

/// Stop recording. The recording arrives as a native event, which `keep_voice` keeps.
pub async fn stop(quest: Quest, checkpoint: Checkpoint, session: Session) -> laravel::Result<Redirect> {
    tell(&session, laranative::microphone::stop().await, "");
    Ok(back(&quest, &checkpoint))
}

/// Play the voice answer back.
pub async fn listen(quest: Quest, checkpoint: Checkpoint, session: Session) -> laravel::Result<Redirect> {
    if let Some(run) = Run::last_of(quest.id).await?
        && let Some(voice) = play::found(&run, &checkpoint).await?.and_then(|find| find.voice)
    {
        tell(
            &session,
            laranative::audio::play(&media::absolute(&voice).to_string_lossy()).await,
            "",
        );
    }
    Ok(back(&quest, &checkpoint))
}

/// The photo, or recording, a native event brings for a checkpoint: kept with the run, and the
/// checkpoint found with it, where the phone is.
async fn keep(media: &laranative::camera::Media, name: &str, voice: bool) -> laravel::Result<()> {
    let Some((run, checkpoint)) = captured(media.id.as_deref()) else {
        return Ok(());
    };
    let (Some(run), Some(checkpoint)) = (Run::find(run).await?, Checkpoint::find(checkpoint).await?) else {
        return Ok(());
    };
    let Some(quest) = Quest::find(checkpoint.quest_id)
        .await?
        .filter(|quest| quest.id == run.quest_id)
    else {
        return Ok(());
    };
    let kept = media::keep(run.id, &media.path, name).await?;
    let evidence = if voice {
        Evidence::Voice(kept.clone())
    } else {
        Evidence::Photo(kept.clone())
    };
    // Where the photo says it was taken, or else where the phone is...
    let position = match media.latitude.zip(media.longitude) {
        Some(position) => Some(position),
        None => here().await,
    };
    let outcome = play::give(&quest, &run, &checkpoint, evidence, position).await?;
    if outcome == Outcome::Found {
        buzz(laranative::haptics::Feedback::Success).await;
    } else {
        // Too late: the run's over...
        let _ = tokio::fs::remove_file(media::absolute(&kept)).await;
    }
    Ok(())
}

/// A photo taken for a checkpoint.
pub async fn keep_photo(event: &NativeEvent) -> laravel::Result<()> {
    if !event.is(laranative::camera::PHOTO_TAKEN) {
        return Ok(());
    }
    let Some(photo) = laranative::camera::media(event).into_iter().next() else {
        return Ok(());
    };
    let name = format!(
        "photo-{}.{}",
        laravel::str::uuid(),
        media::extension(&photo.path, "jpg")
    );
    keep(&photo, &name, false).await
}

/// A voice answer, recorded for a checkpoint.
pub async fn keep_voice(event: &NativeEvent) -> laravel::Result<()> {
    if !event.is(laranative::microphone::RECORDED) {
        return Ok(());
    }
    let Some(recording) = laranative::camera::media(event).into_iter().next() else {
        return Ok(());
    };
    let name = format!(
        "voice-{}.{}",
        laravel::str::uuid(),
        media::extension(&recording.path, "m4a")
    );
    keep(&recording, &name, true).await
}
