mod handle_inertia_requests;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;

/// Playing happens in the app (and anywhere while developing). A deployed website has only the
/// quests' join pages and leaderboards, and organiser mode: the quests it holds, and their codes,
/// aren't there for anyone who guesses their addresses.
#[middleware]
pub async fn playing(request: Request, next: Next) -> Response {
    if crate::play::is_allowed() {
        next.run(request).await
    } else {
        Redirect::to("/").into_response()
    }
}

/// Organiser pages: once organiser mode is open.
#[middleware]
pub async fn organisers(request: Request, next: Next) -> Response {
    let unlocked = request.session().is_ok_and(crate::organiser::is_unlocked);
    if unlocked {
        next.run(request).await
    } else {
        Redirect::to("/organiser").into_response()
    }
}
