use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::{notes, settings, tasks};

pub fn routes(route: &mut Router) {
    route.get("/", notes::index);
    route.post("/notes", notes::create);
    route.get("/notes/{id}", notes::show);
    route.put("/notes/{id}", notes::save);

    route.get("/tasks", tasks::index);
    route.post("/tasks", tasks::create);
    route.post("/tasks/{uuid}/done", tasks::done);
    route.delete("/tasks/{uuid}", tasks::delete);
    route.get("/account", tasks::account);
    route.post("/account", tasks::sign_in);
    route.post("/account/out", tasks::sign_out);
    route.get("/settings", settings::show);
    route.post("/settings", settings::save);

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
