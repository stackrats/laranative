//! What phones ask a quest's server: a quest, to play, and where a result placed.

use laravel::prelude::*;
use laravel::routing::Params;

use crate::models::Quest;
use crate::results::{self, Refused, Submission};

#[derive(serde::Deserialize)]
pub struct Code {
    code: String,
}

/// A quest, as phones download it: its answers only as hashes.
pub async fn quest(Params(Code { code }): Params<Code>) -> laravel::Result<Response> {
    match Quest::by_code(&code).await?.filter(Quest::is_local) {
        Some(quest) => Ok(Json(quest.download().await?).into_response()),
        None => Ok(laravel::abort(404).into_response()),
    }
}

/// A team's result, for its quest's leaderboard.
pub async fn result(Valid(submission): Valid<Submission>) -> laravel::Result<Response> {
    Ok(match results::accept(submission).await? {
        Ok(placed) => Json(placed).into_response(),
        Err(Refused::Unknown) => laravel::abort(404).into_response(),
        Err(Refused::Invalid) => laravel::abort(422).into_response(),
    })
}
