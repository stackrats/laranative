use laravel::prelude::*;

use crate::http::handlers;

pub(crate) fn web(route: &mut Router) {
    route.get("/_laranative", handlers::console);
    route.get("/_laranative/stream", handlers::stream);
    route.post("/_laranative/devices/{serial}/{action}", handlers::act);
    route.post("/_laranative/emulators/{name}/start", handlers::start_emulator);
    route.post("/_laranative/pairing", handlers::start_pairing);
}
