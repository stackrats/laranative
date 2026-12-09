use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::{clock, notes, welcome};

pub fn routes(route: &mut Router) {
    route.get("/", notes::index);
    route.post("/notes", notes::store);
    route.post("/notes/clear", notes::clear);
    route.delete("/notes/{note}", notes::destroy);
    route.get("/welcome", welcome::show);
    route.get("/clock", clock::stream);

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
