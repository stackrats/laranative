use laravel::model::model;
use laravel::time::Timestamp;
use serde::Serialize;

use super::Checkpoint;

/// A quest: checkpoints to find, in any order, against the clock or not.
#[model]
pub struct Quest {
    pub id: i64,
    /// What players type, or scan, to join, such as `PARK42`.
    pub code: String,
    pub title: String,
    pub intro: String,
    /// The time limit, if there is one.
    pub minutes: Option<i64>,
    /// The server this phone downloaded it from, where its results go. `None` for a quest made
    /// here: on the server, or the sample quest on a phone.
    pub origin: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Quest {
    pub async fn checkpoints(&self) -> laravel::Result<Vec<Checkpoint>> {
        Checkpoint::query()
            .filter(Checkpoint::quest_id.eq(self.id))
            .order_by(Checkpoint::position)
            .get()
            .await
    }

    pub async fn by_code(code: &str) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::code.eq(code.trim().to_uppercase()))
            .first()
            .await
    }

    /// Whether the quest was made here, rather than downloaded from another server.
    pub fn is_local(&self) -> bool {
        self.origin.is_none()
    }

    /// The quest as phones download it.
    pub async fn download(&self) -> laravel::Result<Download> {
        let checkpoints = self
            .checkpoints()
            .await?
            .into_iter()
            .map(|checkpoint| DownloadedCheckpoint {
                title: checkpoint.title,
                clue: checkpoint.clue,
                kind: checkpoint.kind,
                answer_hash: checkpoint.answer_hash,
                latitude: checkpoint.latitude,
                longitude: checkpoint.longitude,
                points: checkpoint.points,
            })
            .collect();
        Ok(Download {
            code: self.code.clone(),
            title: self.title.clone(),
            intro: self.intro.clone(),
            minutes: self.minutes,
            checkpoints,
        })
    }
}

/// A quest as phones download it: its checkpoints' answers only as hashes.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct Download {
    pub code: String,
    pub title: String,
    pub intro: String,
    pub minutes: Option<i64>,
    pub checkpoints: Vec<DownloadedCheckpoint>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct DownloadedCheckpoint {
    pub title: String,
    pub clue: String,
    pub kind: String,
    pub answer_hash: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub points: i64,
}
