use laravel::http::middleware::Timeout;
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::http::handlers::{gallery, outside};

pub fn routes(route: &mut Router) {
    route.get("/", gallery::index);
    route.get("/text", gallery::text);
    route.get("/inputs", gallery::inputs);
    route.get("/choices", gallery::choices);
    route.get("/feedback", gallery::feedback);
    route.post("/feedback/step", gallery::step);
    route.post("/feedback/reset", gallery::reset);
    route.get("/panes", gallery::panes);
    route.get("/gestures", gallery::gestures);
    route.post("/gestures", gallery::add);
    route.post("/gestures/reset", gallery::reset_rows);
    route.post("/gestures/{id}/pin", gallery::pin);
    route.delete("/gestures/{id}", gallery::delete);
    route.post("/gestures/restore", gallery::restore);
    route.post("/gestures/{id}/rename", gallery::rename);
    route.post("/echo", gallery::echo);
    route.get("/navigation", gallery::navigation);
    route.get("/navigation/new", gallery::new_note);
    route.post("/navigation/notes", gallery::add_note);
    route.get("/navigation/pushed", gallery::pushed);
    route.get("/navigation/sheet", gallery::sheet);
    route.get("/navigation/sheet/more", gallery::sheet_more);
    route.get("/about", gallery::about);
    route.get("/lists", gallery::lists);
    route.get("/lists/photos/{photo}", gallery::photo);
    route.get("/media", gallery::media);

    // The phone's own pickers and screens, which wait for the owner...
    let waiting = || Timeout::after(5.minutes());
    route.get("/phone", gallery::phone);
    route.post("/phone/file", gallery::pick_file).middleware(waiting());
    route
        .post("/phone/contact", gallery::pick_contact)
        .middleware(waiting());
    route
        .post("/phone/calendar", gallery::add_to_calendar)
        .middleware(waiting());
    route.post("/phone/awake", gallery::keep_awake);
    route.post("/phone/upright", gallery::hold_upright);
    route
        .post("/phone/photos", gallery::save_to_photos)
        .middleware(waiting());
    route.post("/phone/review", gallery::ask_for_rating);
    route.post("/phone/store", gallery::look_up_products);

    // What the phone does while the app's in a pocket, or closed...
    route.get("/outside", outside::index);
    route.post("/outside/leaflet", outside::leaflet);
    route.post("/outside/torch", outside::torch);
    route.post("/outside/private", outside::keep_private);
    route.post("/outside/follow", outside::follow).middleware(waiting());
    route.post("/outside/remind", outside::remind).middleware(waiting());
    route.post("/outside/forget", outside::forget);

    route.fallback(async || laravel::abort(404));
}
