use laravel::model::model;
use serde::{Deserialize, Serialize};

/// What a checkpoint asks of a team.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Scan the QR code hidden there.
    Scan,
    /// Take a photo of what the clue asks for.
    Photo,
    /// Type the answer to a riddle.
    Answer,
    /// Say it: record a voice answer.
    Voice,
}

impl Kind {
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "scan" => Some(Self::Scan),
            "photo" => Some(Self::Photo),
            "answer" => Some(Self::Answer),
            "voice" => Some(Self::Voice),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Scan => "scan",
            Self::Photo => "photo",
            Self::Answer => "answer",
            Self::Voice => "voice",
        }
    }

    /// Whether the checkpoint has an answer to check: a code to scan, or a riddle's answer.
    pub const fn is_checked(self) -> bool {
        matches!(self, Self::Scan | Self::Answer)
    }
}

/// A place, or a challenge, in a quest.
#[model]
pub struct Checkpoint {
    pub id: i64,
    pub quest_id: i64,
    pub position: i64,
    pub title: String,
    pub clue: String,
    pub kind: String,
    /// The answer, or what the checkpoint's QR code says: only where the quest was made.
    #[serde(skip_serializing)]
    pub answer: Option<String>,
    #[serde(skip_serializing)]
    pub answer_hash: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub points: i64,
}

impl Checkpoint {
    /// What it asks of a team.
    pub fn challenge(&self) -> Kind {
        Kind::parse(&self.kind).unwrap_or(Kind::Photo)
    }

    /// Where it is, if the quest says.
    pub fn coordinates(&self) -> Option<(f64, f64)> {
        Some((self.latitude?, self.longitude?))
    }
}
