//! The notebook's server: what phones sync with, once they've shown its key.

use laranative::sync;
use laravel::prelude::*;

use crate::notebook;

#[derive(serde::Deserialize)]
pub struct Id {
    id: String,
}

/// The notes the server has: their ids.
pub async fn notes() -> laravel::Result<Json<Vec<String>>> {
    let names = sync::documents(notebook::PREFIX).await?;
    Ok(Json(
        names
            .iter()
            .map(|name| name.trim_start_matches(notebook::PREFIX).to_owned())
            .collect(),
    ))
}

/// A phone's side of a sync, as [`sync::Exchange`] says it: what it has, and what it's sending.
#[laravel::input]
#[validate(anyone)]
pub struct Exchange {
    #[validate(required, max_length(100_000))]
    state_vector: String,
    #[validate(max_length(20_000_000))]
    update: Option<String>,
}

/// A phone's edits to a note, and the edits it lacks in return.
pub async fn sync(Params(Id { id }): Params<Id>, Valid(request): Valid<Exchange>) -> laravel::Result<Response> {
    if !notebook::is_id(&id) {
        return Ok(laravel::abort(404).into_response());
    }
    let request = sync::Exchange {
        state_vector: request.state_vector,
        update: request.update,
    };
    Ok(Json(sync::exchange(&notebook::document(&id), request).await?).into_response())
}
