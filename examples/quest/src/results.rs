//! The leaderboard: each team's result, once, where the quest was made. A phone sends what it
//! found, and the answers it gave; the leaderboard checks the answers again itself, and works out
//! the points, so a result can't claim a riddle it didn't solve.

use laravel::model::create;
use serde::{Deserialize, Serialize};

use crate::answers;
use crate::models::{Quest, QuestResult};

/// The most a result can say it took: a week.
const MOST_SECONDS: i64 = 7 * 24 * 60 * 60;

/// A team's result, as a phone sends it.
#[laravel::input]
#[validate(anyone)]
#[derive(Debug, Clone, Serialize)]
pub struct Submission {
    #[validate(required, max_length(12))]
    pub code: String,
    /// The run's own key, which makes sending it again harmless.
    #[validate(required, uuid)]
    pub submission_key: String,
    #[validate(required, max_length(40))]
    pub team: String,
    #[validate(min_value(0), max_value(604_800))]
    pub seconds: i64,
    #[validate(max_items(100))]
    pub found: Vec<Found>,
}

/// A checkpoint the team found: its place in the quest, and the answer it gave, if it asks for one.
#[laravel::input]
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    #[validate(min_value(1))]
    pub position: i64,
    #[validate(max_length(200))]
    pub answer: Option<String>,
}

/// Where a result placed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub submission_key: String,
    pub found: i64,
    pub points: i64,
    pub rank: i64,
    /// How many teams the leaderboard has.
    pub teams: i64,
}

/// Why a submission wasn't taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// There's no quest with its code here, or not one made here.
    Unknown,
    Invalid,
}

impl Submission {
    fn valid(&self) -> bool {
        let team = self.team.trim().chars().count();
        let mut positions: Vec<i64> = self.found.iter().map(|found| found.position).collect();
        positions.sort_unstable();
        positions.dedup();
        is_key(&self.submission_key)
            && (1..=40).contains(&team)
            && (0..=MOST_SECONDS).contains(&self.seconds)
            && self.found.len() <= 100
            && positions.len() == self.found.len()
            && self
                .found
                .iter()
                .all(|found| found.answer.as_ref().is_none_or(|answer| answer.chars().count() <= 200))
    }
}

/// A run's key: a UUID, as `laravel::str::uuid` writes it.
fn is_key(key: &str) -> bool {
    key.len() == 36
        && key.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()
            }
        })
}

/// Put `submission` on its quest's leaderboard, once: sent again, it places where it did.
pub async fn accept(submission: Submission) -> laravel::Result<Result<Placed, Refused>> {
    if !submission.valid() {
        return Ok(Err(Refused::Invalid));
    }
    let Some(quest) = Quest::by_code(&submission.code).await?.filter(Quest::is_local) else {
        return Ok(Err(Refused::Unknown));
    };
    if let Some(result) = existing(&submission.submission_key).await? {
        return Ok(Ok(place(result).await?));
    }

    // What the team found that counts: each place in the quest once, its answer right if it asks
    // for one...
    let checkpoints = quest.checkpoints().await?;
    let counted: Vec<_> = checkpoints
        .iter()
        .filter(|checkpoint| {
            submission.found.iter().any(|found| {
                found.position == checkpoint.position
                    && (!checkpoint.challenge().is_checked()
                        || checkpoint
                            .answer_hash
                            .as_deref()
                            .zip(found.answer.as_deref())
                            .is_some_and(|(expected, given)| answers::matches(&quest.code, given, expected)))
            })
        })
        .collect();
    let created = create!(QuestResult {
        quest_code: quest.code.clone(),
        submission_key: submission.submission_key.clone(),
        team: submission.team.trim().to_owned(),
        found: i64::try_from(counted.len()).unwrap_or_default(),
        points: counted.iter().map(|checkpoint| checkpoint.points).sum::<i64>(),
        seconds: submission.seconds,
    })
    .await;
    let result = match created {
        Ok(result) => result,
        // The same result, sent twice at once: the other got there first...
        Err(error) => existing(&submission.submission_key).await?.ok_or(error)?,
    };
    Ok(Ok(place(result).await?))
}

async fn existing(key: &str) -> laravel::Result<Option<QuestResult>> {
    QuestResult::query()
        .filter(QuestResult::submission_key.eq(key))
        .first()
        .await
}

async fn place(result: QuestResult) -> laravel::Result<Placed> {
    let board = leaderboard(&result.quest_code).await?;
    let rank = board
        .iter()
        .position(|other| other.id == result.id)
        .map_or(board.len(), |index| index + 1);
    Ok(Placed {
        submission_key: result.submission_key,
        found: result.found,
        points: result.points,
        rank: i64::try_from(rank).unwrap_or_default(),
        teams: i64::try_from(board.len()).unwrap_or_default(),
    })
}

/// A quest's leaderboard: the most points first, then the quickest, then the first to finish.
pub async fn leaderboard(code: &str) -> laravel::Result<Vec<QuestResult>> {
    QuestResult::query()
        .filter(QuestResult::quest_code.eq(code))
        .latest(QuestResult::points)
        .order_by(QuestResult::seconds)
        .order_by(QuestResult::id)
        .get()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_uuids() {
        assert!(is_key("a1458031-619f-41a5-b60b-072500565f3b"));
        assert!(!is_key("A1458031-619F-41A5-B60B-072500565F3B"));
        assert!(!is_key("a1458031619f41a5b60b072500565f3b"));
    }
}
