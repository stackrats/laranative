use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::api;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    // Phones signing in, for a token each (ten tries a minute, against guessing)...
    route
        .post("/laranative/tokens", api::sign_in)
        .middleware(Throttle::per_minute(10));
    route.delete("/laranative/tokens", api::sign_out);
    // ...and what they do with it.
    route
        .middleware(Authenticate::via::<api::DeviceTokens>())
        .group(|route| {
            route.post("/sync/tasks", api::sync_tasks);
            #[cfg(feature = "server")]
            route.post("/laranative/push-tokens", api::push_token);
        });

    route.fallback(async || laravel::abort(404));
}
