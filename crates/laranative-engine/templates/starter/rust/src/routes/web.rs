use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::{account, tasks};

pub fn routes(route: &mut Router) {
    // The phone's screens: its tabs, Tasks and Account (resources/views/layouts/app.html)...
    route.get("/", tasks::index);
    route.post("/tasks", tasks::store);
    route.post("/tasks/{uuid}/done", tasks::done);
    route.delete("/tasks/{uuid}", tasks::destroy);

    route.get("/account", account::show);
    route.post("/account", account::store);
    route.delete("/account", account::destroy);

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
