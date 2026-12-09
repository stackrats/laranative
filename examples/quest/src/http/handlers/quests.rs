//! A quest's page: starting it as a team, the checkpoints to find, the clock, and finishing.

use super::{buzz, tell};
use crate::http::screens::{self, ACCENT};
use crate::models::{Checkpoint, Find, Quest, Run};
use crate::{media, organiser, play, results, sync};
use laranative::view::{
    Node, Screen, Tone, badge, button, card, column, countdown, empty, field, item, row, section, spacer, stopwatch,
    submit, text, visit,
};
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::routing::Params;
use laravel::session::Session;

/// Where the phone is, if the team has let the app know: pages don't ask, and don't wait long.
pub async fn here() -> Option<(f64, f64)> {
    use std::time::Duration;

    tokio::time::timeout(Duration::from_secs(2), async {
        if !laranative::geolocation::permissions().await.ok()?.is_granted() {
            return None;
        }
        let position = laranative::geolocation::recent_position(Duration::from_secs(5 * 60))
            .await
            .ok()?;
        Some((position.latitude, position.longitude))
    })
    .await
    .ok()
    .flatten()
}

/// A quest: starting it as a team, the clock, the checkpoints to find, and finishing. A native
/// screen, which loads again when the phone's network changes, as a result waiting to send may
/// have gone.
pub async fn show(quest: Quest, session: Session) -> laravel::Result<Response> {
    let checkpoints = quest.checkpoints().await?;
    let total = checkpoints.iter().map(|checkpoint| checkpoint.points).sum::<i64>();
    let run = Run::last_of(quest.id).await?;

    let mut badges = vec![badge(quest.code.clone())];
    if let Some(minutes) = quest.minutes {
        badges.push(badge(format!("{minutes} minutes")).tone(Tone::Muted));
    }
    let mut screen = Screen::new(quest.title.clone())
        .accent(ACCENT)
        .refreshable()
        .message(screens::status(&session))
        .reload_on(laranative::network::CHANGED)
        .reload_on(laranative::background::RUN)
        .child(row(badges));
    if !quest.intro.is_empty() {
        screen = screen.child(text(quest.intro.clone()).muted());
    }

    let playing = run.as_ref().filter(|run| !run.is_finished());
    if let Some(run) = playing {
        // The clock, which the phone keeps ticking, and the score...
        let score = play::score(run, &checkpoints).await?;
        let started = run.started_at.as_second();
        let clock: Vec<Node> = match quest.minutes {
            Some(minutes) => {
                let ends = started + minutes * 60;
                let late = ends - laravel::now().timestamp().as_second() < 5 * 60;
                vec![
                    countdown(ends)
                        .title()
                        .bold()
                        .tone(if late { Tone::Danger } else { Tone::Accent })
                        .done("Time's up")
                        .into(),
                    text("left").caption().muted().into(),
                ]
            }
            None => vec![
                stopwatch(started).title().bold().tone(Tone::Accent).into(),
                text("so far").caption().muted().into(),
            ],
        };
        screen = screen.child(card([row::<Node>([
            column(std::iter::once(Node::from(text(run.team.clone()).caption().bold())).chain(clock))
                .spacing(2.0)
                .into(),
            spacer().into(),
            column([
                Node::from(text(format!("{}/{}", score.found, score.of)).title().bold()),
                text(format!("{} points", score.points)).caption().muted().into(),
            ])
            .spacing(2.0)
            .into(),
        ])
        .spacing(16.0)]));

        // ...the checkpoints, how far each is, and which are found...
        let finds = run.finds().await?;
        let here = here().await;
        let stops = checkpoints.iter().map(|checkpoint| {
            let kind = checkpoint.challenge();
            let found = finds.iter().any(|find| find.checkpoint_id == checkpoint.id);
            let mut about = vec![screens::label(kind).to_owned(), format!("{} points", checkpoint.points)];
            if let Some((here, there)) = here.zip(checkpoint.coordinates()) {
                about.push(screens::distance(laranative::geolocation::distance(here, there)));
            }
            let stop = item(checkpoint.title.clone())
                .subtitle(about.join(" · "))
                .on(visit(format!("/quests/{}/checkpoints/{}", quest.id, checkpoint.id)));
            if found {
                stop.icon("check-circle").detail("Found")
            } else {
                stop.icon(screens::icon(kind))
            }
        });
        screen = screen.child(section(stops).title("Checkpoints")).child(
            button(
                "Finish and send our result",
                submit(format!("/quests/{}/finish", quest.id)),
            )
            .icon("fingerprint")
            .full_width(),
        );
        return Ok(screen.into_response());
    }

    // Finished: the result, where it placed, and whether it's still waiting to send...
    if let Some(run) = &run {
        let score = play::score(run, &checkpoints).await?;
        let mut result = vec![Node::from(text(run.team.clone()).caption().bold().center())];
        if let Some(rank) = run.rank {
            result.push(
                text(screens::ordinal(rank))
                    .title()
                    .bold()
                    .tone(Tone::Accent)
                    .center()
                    .into(),
            );
        } else if sync::is_waiting(run).await? {
            result.push(badge("Waiting to send: it goes once you're online").into());
        }
        result.push(
            text(format!(
                "{} of {} found · {}/{total} points · {}",
                score.found,
                score.of,
                score.points,
                play::duration(score.seconds)
            ))
            .center()
            .into(),
        );
        screen = screen.child(card([column(result).center().spacing(6.0)])).child(
            row([
                button("Share", submit(format!("/quests/{}/share", quest.id)))
                    .icon("share")
                    .tonal(),
                button("Leaderboard", submit(format!("/quests/{}/leaderboard", quest.id)))
                    .icon("star")
                    .outlined(),
            ])
            .spacing(12.0),
        );
    }

    // ...and starting, or playing again.
    let mut about = format!("{} checkpoints, in any order", checkpoints.len());
    if let Some(minutes) = quest.minutes {
        about.push_str(&format!(", in {minutes} minutes"));
    }
    about.push_str(&format!(". Up to {total} points."));
    let mut team = field("team").label("Your team's name").placeholder("The Trailblazers");
    if let Some(run) = &run {
        team = team.value(run.team.clone());
    }
    Ok(screen
        .child(text(about).muted())
        .child(section([team]))
        .child(
            button(
                if run.is_some() { "Play again" } else { "Start the quest" },
                submit(format!("/quests/{}/start", quest.id)),
            )
            .full_width(),
        )
        .into_response())
}

#[laravel::input]
#[validate(anyone)]
pub struct Start {
    #[validate(required, max_length(40))]
    team: String,
}

/// Start the quest, as a team.
pub async fn start(quest: Quest, session: Session, Valid(form): Valid<Start>) -> laravel::Result<Redirect> {
    let back = Redirect::to(format!("/quests/{}", quest.id));
    if Run::last_of(quest.id).await?.is_some_and(|run| !run.is_finished()) {
        return Ok(back);
    }
    play::start(&quest, &form.team).await?;
    let _ = laranative::haptics::impact(laranative::haptics::Impact::Heavy).await;
    session.flash("status", format!("Go, {}!", form.team.trim()));
    Ok(back)
}

/// Finish: once the team confirms it's them (a face or fingerprint, so a pocket can't), the clock
/// stops and the result goes to the leaderboard.
pub async fn finish(quest: Quest, session: Session) -> laravel::Result<Redirect> {
    let back = Redirect::to(format!("/quests/{}", quest.id));
    let Some(mut run) = Run::last_of(quest.id).await?.filter(|run| !run.is_finished()) else {
        return Ok(back);
    };
    match organiser::confirm("Finish and send your result", &quest.title).await {
        Ok(true) => {}
        Ok(false) => {
            session.flash("status", "Still playing: finish when you're ready.");
            return Ok(back);
        }
        Err(error) => {
            session.flash("status", error.to_string());
            return Ok(back);
        }
    }
    play::finish(&mut run).await?;
    sync::submit(&quest, &mut run).await?;
    buzz(laranative::haptics::Feedback::Success).await;
    session.flash("status", "Finished!");
    Ok(back)
}

/// Share the team's result: the phone's share sheet.
pub async fn share(quest: Quest, session: Session) -> laravel::Result<Redirect> {
    let back = Redirect::to(format!("/quests/{}", quest.id));
    let Some(run) = Run::last_of(quest.id).await?.filter(Run::is_finished) else {
        return Ok(back);
    };
    let score = play::score(&run, &quest.checkpoints().await?).await?;
    let text = format!(
        "{} found {} of {} checkpoints in {}: {} points in {}.",
        run.team,
        score.found,
        score.of,
        quest.title,
        score.points,
        play::duration(score.seconds),
    );
    let link = leaderboard_url(&quest).unwrap_or_default();
    tell(&session, laranative::share::url(&quest.title, &text, &link).await, "");
    Ok(back)
}

/// The quest's leaderboard, where its server shows it.
fn leaderboard_url(quest: &Quest) -> Option<String> {
    Some(format!("{}/leaderboard/{}", quest.origin.as_deref()?, quest.code))
}

/// The leaderboard: this phone's, for a quest made here; its server's, in the app's browser, for
/// one from a server.
pub async fn leaderboard(quest: Quest, session: Session) -> laravel::Result<Response> {
    let Some(url) = leaderboard_url(&quest) else {
        return Ok(Redirect::to(format!("/leaderboard/{}", quest.code)).into_response());
    };
    tell(&session, laranative::browser::open_in_app(&url).await, "");
    Ok(Redirect::to(format!("/quests/{}", quest.id)).into_response())
}

#[derive(serde::Deserialize)]
pub struct Code {
    code: String,
}

/// A quest's leaderboard, where it was made: a page on the website, or a native screen on the
/// phone, for its own quests.
pub async fn board(Params(Code { code }): Params<Code>) -> laravel::Result<Response> {
    let Some(quest) = Quest::by_code(&code).await?.filter(Quest::is_local) else {
        return Ok(laravel::abort(404).into_response());
    };
    let total = quest
        .checkpoints()
        .await?
        .iter()
        .map(|checkpoint| checkpoint.points)
        .sum::<i64>();
    let results = results::leaderboard(&quest.code).await?;
    if !play::is_allowed() {
        return Ok(inertia::render(
            "Leaderboard",
            props! { quest => quest.download().await?, results => results, total => total },
        )
        .into_response());
    }

    let teams = match results.len() {
        1 => "1 team".to_owned(),
        teams => format!("{teams} teams"),
    };
    let mut screen = Screen::new("Leaderboard")
        .accent(ACCENT)
        .refreshable()
        .child(text(quest.title.clone()).title())
        .child(text(format!("{teams} · up to {total} points")).muted());
    screen = if results.is_empty() {
        screen.child(empty("No one's finished yet").icon("star").message("Who'll be first?"))
    } else {
        screen.child(section(results.iter().enumerate().map(|(index, result)| {
            item(result.team.clone())
                .subtitle(format!(
                    "{} · {} found · {}",
                    screens::ordinal(i64::try_from(index).unwrap_or_default() + 1),
                    result.found,
                    play::duration(result.seconds)
                ))
                .detail(format!("{} points", result.points))
                .icon(if index == 0 { "star" } else { "person" })
        })))
    };
    Ok(screen.into_response())
}

#[derive(serde::Deserialize)]
pub struct FileKind {
    kind: String,
}

/// A find's photo, or voice answer.
pub async fn file(find: Find, Params(FileKind { kind }): Params<FileKind>) -> laravel::Result<Response> {
    let path = match kind.as_str() {
        "photo" => find.photo,
        "voice" => find.voice,
        _ => None,
    };
    Ok(match path {
        Some(path) => laravel::http::File::new(path).into_response(),
        None => laravel::abort(404).into_response(),
    })
}

/// Play the quest again: its runs, and their photos and voice answers, gone from this phone.
/// Organiser mode only.
pub async fn reset(quest: Quest, session: Session) -> laravel::Result<Redirect> {
    for run in Run::query().filter(Run::quest_id.eq(quest.id)).get().await? {
        let id = run.id;
        play::cancel_reminders(&run).await;
        Find::query().filter(Find::run_id.eq(id)).delete().await?;
        run.delete().await?;
        media::forget(id).await;
    }
    buzz(laranative::haptics::Feedback::Warning).await;
    session.flash("status", format!("{} is ready to play again", quest.title));
    Ok(Redirect::to("/organiser"))
}

/// The checkpoint `id`, if it's in `quest`.
pub async fn checkpoint_of(quest: &Quest, id: i64) -> laravel::Result<Option<Checkpoint>> {
    Ok(Checkpoint::find(id)
        .await?
        .filter(|checkpoint| checkpoint.quest_id == quest.id))
}

/// The run being played, of `quest`.
pub async fn playing(quest: &Quest) -> laravel::Result<Option<Run>> {
    Ok(Run::last_of(quest.id).await?.filter(|run| !run.is_finished()))
}
