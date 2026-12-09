use laravel::model::model;
use laravel::time::Timestamp;

/// A team's result on the leaderboard, on the server.
#[model(table = "results")]
pub struct QuestResult {
    pub id: i64,
    pub quest_code: String,
    #[serde(skip_serializing)]
    pub submission_key: String,
    pub team: String,
    pub found: i64,
    pub points: i64,
    pub seconds: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
