//! Quests that come with Quest: the starter quest, on every phone, to see how a quest works before
//! joining one; and a walk round the block, for a new server to start with.

use laravel::model::create;

use crate::answers;
use crate::models::{Checkpoint, Kind, Quest};

pub const CODE: &str = "START1";
pub const DEMO: &str = "WALK42";

/// A checkpoint as written here: its title, clue, kind, and answer.
type Written = (&'static str, &'static str, Kind, Option<&'static str>);

/// The starter quest, made the first time it's needed.
pub async fn quest() -> laravel::Result<Quest> {
    make(
        CODE,
        "Starter Quest",
        "Four challenges you can do from where you are: a code to scan, a photo to take, a riddle, \
         and a song. Open the organiser's answer key on another screen to scan its code.",
        Some(15),
        &[
            (
                "The hidden code",
                "The organiser has a code for you to find. Scan it.",
                Kind::Scan,
                None,
            ),
            (
                "Something green",
                "Photograph something green: a leaf, a plant, a door.",
                Kind::Photo,
                None,
            ),
            (
                "The riddle",
                "I have keys but open no locks, I have space but no room. What am I?",
                Kind::Answer,
                Some("a keyboard"),
            ),
            (
                "Sing it",
                "Sing the first line of a song you love, out loud.",
                Kind::Voice,
                None,
            ),
        ],
    )
    .await
}

/// A walk round the block, for a new server: `db:seed` makes it.
pub async fn demo() -> laravel::Result<Quest> {
    make(
        DEMO,
        "Round the Block",
        "A walk round the block, in any order. Print the codes from organiser mode, and hide the \
         start line's where everyone begins.",
        Some(45),
        &[
            (
                "The start line",
                "Scan the code the organiser put up where you started.",
                Kind::Scan,
                None,
            ),
            (
                "Tick tock",
                "I have hands but can't clap, and a face but can't smile. What am I?",
                Kind::Answer,
                Some("a clock"),
            ),
            (
                "Look up",
                "Photograph the tallest tree you can find.",
                Kind::Photo,
                None,
            ),
            (
                "Sky report",
                "Describe the sky right now, like a weather reporter.",
                Kind::Voice,
                None,
            ),
        ],
    )
    .await
}

/// The quest `code`, made here the first time it's needed.
async fn make(
    code: &str,
    title: &str,
    intro: &str,
    minutes: Option<i64>,
    checkpoints: &[Written],
) -> laravel::Result<Quest> {
    if let Some(quest) = Quest::by_code(code).await? {
        return Ok(quest);
    }
    laravel::db::transaction(async |_| {
        let quest = create!(Quest {
            code: code.to_owned(),
            title: title.to_owned(),
            intro: intro.to_owned(),
            minutes: minutes,
        })
        .await?;
        for (position, (title, clue, kind, answer)) in checkpoints.iter().enumerate() {
            // A scan checkpoint's answer is what its code says: made up here, to print...
            let answer = match kind {
                Kind::Scan => Some(answers::qr_content(code)),
                _ => answer.map(str::to_owned),
            };
            create!(Checkpoint {
                quest_id: quest.id,
                position: i64::try_from(position).unwrap_or_default() + 1,
                title: (*title).to_owned(),
                clue: (*clue).to_owned(),
                kind: kind.name().to_owned(),
                answer_hash: answer.as_deref().map(|answer| answers::hash(code, answer)),
                answer,
                points: 10_i64,
            })
            .await?;
        }
        Ok(quest)
    })
    .await
}
