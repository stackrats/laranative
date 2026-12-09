use laravel::model::model;
use laravel::time::Timestamp;

/// A checkpoint a team found: with the photo or voice answer it asked for, and where.
#[model]
pub struct Find {
    pub id: i64,
    pub run_id: i64,
    pub checkpoint_id: i64,
    /// What the team scanned or typed, which the leaderboard checks again for itself.
    pub answer: Option<String>,
    /// Files in the app's storage, as paths from its base: `storage/app/runs/…`.
    pub photo: Option<String>,
    pub voice: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
