//! Playing a quest on a phone: a team starts it, finds its checkpoints in any order, and finishes,
//! with its score: the checkpoints found, their points, and the time it took.

use laravel::model::{create, update};
use serde::Serialize;

use crate::answers;
use crate::models::{Checkpoint, Find, Kind, Quest, Run};

/// Whether quests can be played here: in the app, and anywhere while developing, but not on a
/// deployed website, which has only the join pages, leaderboards and organiser mode.
pub fn is_allowed() -> bool {
    laranative::is_available()
        || laravel::config()
            .section::<crate::config::services::Website>()
            .is_open()
}

/// Notifications' ids for a run's time-limit reminders: two per run.
fn reminder_ids(run: &Run) -> [i32; 2] {
    let base = i32::try_from(run.id % 100_000).unwrap_or_default() * 2 + 1_000;
    [base, base + 1]
}

/// Start the quest for `team`, now. Against the clock, the phone says when five minutes are left,
/// and when time's up, even with the app closed.
pub async fn start(quest: &Quest, team: &str) -> laravel::Result<Run> {
    let run = create!(Run {
        quest_id: quest.id,
        team: team.trim().to_owned(),
        started_at: laravel::now().timestamp(),
    })
    .await?;
    if let Some(minutes) = quest.minutes.and_then(|minutes| u64::try_from(minutes).ok()) {
        let [warning, end] = reminder_ids(&run);
        let extra = serde_json::json!({ "quest": quest.id });
        let reminders = [
            (
                warning,
                minutes.saturating_sub(5),
                "Five minutes left",
                "Head for your last checkpoints.",
            ),
            (end, minutes, "Time's up", "Finish your quest to send your result."),
        ];
        for (id, after, title, body) in reminders {
            if after == 0 {
                continue;
            }
            let shown = laranative::notifications::notification(id, format!("{}: {title}", quest.title))
                .body(body)
                .extra(extra.clone())
                .after(std::time::Duration::from_secs(after * 60))
                .show()
                .await;
            match shown {
                Ok(()) | Err(laranative::Error::Unavailable) => {}
                Err(error) => tracing::warn!(%error, "couldn't schedule the quest's reminder"),
            }
        }
    }
    Ok(run)
}

/// What a team gives at a checkpoint.
pub enum Evidence<'a> {
    /// What it scanned, or typed: checked against the checkpoint's answer.
    Answer(&'a str),
    /// A photo, or a voice answer, kept with the find: at `path` from the app's base.
    Photo(String),
    Voice(String),
}

/// The outcome of giving evidence at a checkpoint.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Found,
    Wrong,
    /// The run has finished, or its time is up: nothing more counts.
    Over,
}

/// Give `evidence` at `checkpoint`, in `run` of `quest`, found at `position`.
pub async fn give(
    quest: &Quest,
    run: &Run,
    checkpoint: &Checkpoint,
    evidence: Evidence<'_>,
    position: Option<(f64, f64)>,
) -> laravel::Result<Outcome> {
    if run.is_finished() || is_out_of_time(quest, run) {
        return Ok(Outcome::Over);
    }
    let (answer, photo, voice) = match evidence {
        Evidence::Answer(given) => {
            let right = checkpoint.challenge().is_checked()
                && checkpoint
                    .answer_hash
                    .as_deref()
                    .is_some_and(|expected| answers::matches(&quest.code, given, expected));
            if !right {
                return Ok(Outcome::Wrong);
            }
            (Some(given.trim().to_owned()), None, None)
        }
        Evidence::Photo(path) => (None, Some(path), None),
        Evidence::Voice(path) => (None, None, Some(path)),
    };

    let (latitude, longitude) =
        position.map_or((None, None), |(latitude, longitude)| (Some(latitude), Some(longitude)));
    match found(run, checkpoint).await? {
        Some(mut find) => {
            // A new photo, or voice answer, in place of the last...
            let replaced = [
                photo.as_ref().and(find.photo.clone()),
                voice.as_ref().and(find.voice.clone()),
            ];
            update!(find {
                answer: answer.or(find.answer.clone()),
                photo: photo.or(find.photo.clone()),
                voice: voice.or(find.voice.clone()),
                latitude: latitude.or(find.latitude),
                longitude: longitude.or(find.longitude),
            })
            .await?;
            for path in replaced.into_iter().flatten() {
                let _ = tokio::fs::remove_file(crate::media::absolute(&path)).await;
            }
        }
        None => {
            create!(Find {
                run_id: run.id,
                checkpoint_id: checkpoint.id,
                answer,
                photo,
                voice,
                latitude,
                longitude,
            })
            .await?;
        }
    }
    Ok(Outcome::Found)
}

/// Whether the quest's time limit has passed for `run`.
pub fn is_out_of_time(quest: &Quest, run: &Run) -> bool {
    quest.minutes.is_some_and(|minutes| {
        let ends = run.started_at.as_second() + minutes * 60;
        run.finished_at
            .unwrap_or_else(|| laravel::now().timestamp())
            .as_second()
            > ends
    })
}

pub async fn found(run: &Run, checkpoint: &Checkpoint) -> laravel::Result<Option<Find>> {
    Find::query()
        .filter(Find::run_id.eq(run.id))
        .filter(Find::checkpoint_id.eq(checkpoint.id))
        .first()
        .await
}

/// A run's score.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Score {
    pub found: i64,
    pub of: i64,
    pub points: i64,
    /// From the start to the finish, or to now while it runs.
    pub seconds: i64,
}

pub async fn score(run: &Run, checkpoints: &[Checkpoint]) -> laravel::Result<Score> {
    let finds = run.finds().await?;
    let found: Vec<&Checkpoint> = checkpoints
        .iter()
        .filter(|checkpoint| finds.iter().any(|find| find.checkpoint_id == checkpoint.id))
        .collect();
    let end = run.finished_at.unwrap_or_else(|| laravel::now().timestamp());
    Ok(Score {
        found: i64::try_from(found.len()).unwrap_or_default(),
        of: i64::try_from(checkpoints.len()).unwrap_or_default(),
        points: found.iter().map(|checkpoint| checkpoint.points).sum(),
        seconds: (end.as_second() - run.started_at.as_second()).max(0),
    })
}

/// Finish the run: the clock stops, and its reminders are no longer needed.
pub async fn finish(run: &mut Run) -> laravel::Result<()> {
    if !run.is_finished() {
        update!(run {
            finished_at: Some(laravel::now().timestamp())
        })
        .await?;
    }
    cancel_reminders(run).await;
    Ok(())
}

/// The run's time-limit reminders, called off.
pub async fn cancel_reminders(run: &Run) {
    match laranative::notifications::cancel(&reminder_ids(run)).await {
        Ok(()) | Err(laranative::Error::Unavailable) => {}
        Err(error) => tracing::warn!(%error, "couldn't cancel the quest's reminders"),
    }
}

/// `seconds` as a clock shows them: `12:04`, or `1:02:03`.
pub fn duration(seconds: i64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The checkpoints' kinds, for showing: what each asks.
pub fn ask(kind: Kind) -> &'static str {
    match kind {
        Kind::Scan => "Scan the code hidden here",
        Kind::Photo => "Take the photo",
        Kind::Answer => "Answer the riddle",
        Kind::Voice => "Record your answer",
    }
}
