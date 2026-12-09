use laravel::prelude::*;
use serde_json::json;

use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;

use crate::http::handlers::{account, api};
use crate::http::middleware::notebook_key;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    // What phones sync with: only those with the notebook's key...
    route.middleware(notebook_key).group(|route| {
        route.get("/notes", api::notes);
        route.post("/sync/notes/{id}", api::sync);
    });

    // Phones signing in, for a token each, and what they sync behind it...
    route
        .post("/laranative/tokens", account::sign_in)
        .middleware(Throttle::per_minute(10));
    route.delete("/laranative/tokens", account::sign_out);
    route
        .middleware(Authenticate::via::<account::DeviceTokens>())
        .group(|route| {
            route.post("/sync/tasks", account::sync_tasks);
            #[cfg(feature = "server")]
            route.post("/laranative/push-tokens", account::push_token);
        });

    route.fallback(async || laravel::abort(404));
}
