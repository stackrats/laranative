use laravel::model::model;
use laravel::time::Timestamp;

use super::Find;

/// A team playing a quest on this phone.
#[model]
pub struct Run {
    pub id: i64,
    pub quest_id: i64,
    pub team: String,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    /// Set once the team confirms its result, which goes to the leaderboard.
    #[serde(skip_serializing)]
    pub submission_key: Option<String>,
    /// Its place on the leaderboard, once the leaderboard has it.
    pub rank: Option<i64>,
}

impl Run {
    pub async fn finds(&self) -> laravel::Result<Vec<Find>> {
        Find::query().filter(Find::run_id.eq(self.id)).get().await
    }

    /// The quest's latest run on this phone.
    pub async fn last_of(quest: i64) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::quest_id.eq(quest))
            .latest(Self::id)
            .first()
            .await
    }

    pub fn is_finished(&self) -> bool {
        self.finished_at.is_some()
    }

    pub fn is_submitted(&self) -> bool {
        self.submission_key.is_some()
    }
}
