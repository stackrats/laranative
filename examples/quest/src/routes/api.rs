use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::api;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));
    // What phones ask a quest's server: no session, no cookies. Each address may ask so often,
    // which keeps anyone from trying codes until one's a quest...
    route.middleware(Throttle::per_minute(30)).group(|route| {
        route.get("/quests/{code}", api::quest);
        route.post("/results", api::result);
    });

    route.fallback(async || laravel::abort(404));
}
