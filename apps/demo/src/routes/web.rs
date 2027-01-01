use laravel::http::middleware::Timeout;
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::http::handlers::{books, phone, read_books};

pub fn routes(route: &mut Router) {
    route.get("/", books::index);
    route.get("/books/create", books::create);
    route.post("/books", books::store);
    route.get("/books/{book}", books::show);
    route.delete("/books/{book}", books::destroy);
    route.post("/books/{book}/read", read_books::store);
    route.delete("/books/{book}/read", read_books::destroy);

    // These wait for whoever holds the phone, who can take longer than a server's usual 30 seconds...
    let waiting = || Timeout::after(2.minutes());
    route.get("/phone", phone::index);
    route.post("/phone/feel/{feedback}", phone::feel);
    route.post("/phone/confirm", phone::confirm).middleware(waiting());
    route.post("/phone/remind", phone::remind).middleware(waiting());
    route.post("/phone/share", phone::share).middleware(waiting());

    route.fallback(async || laravel::abort(404));
}
