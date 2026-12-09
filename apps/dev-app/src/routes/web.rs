use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::home;

pub fn routes(route: &mut Router) {
    route.get("/", home::show);
    route.post("/scan", home::scan);
    route.post("/connect", home::connect);
    route.post("/retry", home::retry);
    route.post("/approve", home::approve);
    route.post("/decline", home::decline);
    route.post("/settings", home::settings);
    route.post("/servers/{id}", home::open);
    route.delete("/servers/{id}", home::forget);

    route.fallback(async || laravel::abort(404)).without_middleware::<PreventRequestForgery>();
}
