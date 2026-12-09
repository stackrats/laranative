use laravel::http::middleware::{PreventRequestForgery, Throttle, Timeout};
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::http::handlers::{checkpoints, home, organiser, quests, settings};
use crate::http::middleware::{organisers, playing};

pub fn routes(route: &mut Router) {
    // Some routes wait on a person: to aim at a code, to show a face, to say yes. Laravel's 30
    // seconds suit a server, not a person...
    let waiting = || Timeout::after(5.minutes());

    route.get("/", home::index);
    route.post("/join", home::join);
    route.post("/join/scan", home::scan).middleware(waiting());
    route.get("/join/{code}", home::link);
    route.get("/join/{code}/qr", home::qr);
    route.get("/leaderboard/{code}", quests::board);

    route.middleware(playing).group(|route| {
        route.get("/quests/{quest}", quests::show);
        route.post("/quests/{quest}/start", quests::start);
        route
            .post("/quests/{quest}/finish", quests::finish)
            .middleware(waiting());
        route.post("/quests/{quest}/share", quests::share);
        route.post("/quests/{quest}/leaderboard", quests::leaderboard);
        route.get("/quests/{quest}/checkpoints/{checkpoint}", checkpoints::show);
        route.post("/quests/{quest}/checkpoints/{checkpoint}/answer", checkpoints::answer);
        route
            .post("/quests/{quest}/checkpoints/{checkpoint}/scan", checkpoints::scan)
            .middleware(waiting());
        route.post("/quests/{quest}/checkpoints/{checkpoint}/photo", checkpoints::photo);
        route.post("/quests/{quest}/checkpoints/{checkpoint}/record", checkpoints::record);
        route.post("/quests/{quest}/checkpoints/{checkpoint}/stop", checkpoints::stop);
        route.post("/quests/{quest}/checkpoints/{checkpoint}/listen", checkpoints::listen);
        route.get("/finds/{find}/{kind}", quests::file);

        route.get("/settings", settings::show);
        route.post("/settings/send", settings::send);
        route.post("/settings/app", settings::app);
    });

    route.get("/organiser", organiser::show);
    // ...and the website's organiser key isn't for guessing.
    route
        .post("/organiser/unlock", organiser::unlock)
        .middleware(waiting())
        .middleware(Throttle::per_minute(5).bucket("organiser"));
    route.post("/organiser/lock", organiser::lock);
    route.middleware(organisers).group(|route| {
        route.get("/organiser/quests/new", organiser::create);
        // The website makes a quest with all its checkpoints; the phone, one at a time...
        route.post("/organiser/quests", organiser::store);
        route.post("/organiser/quests/new", organiser::start);
        route.get("/organiser/quests/{quest}", organiser::key);
        route.get(
            "/organiser/quests/{quest}/checkpoints/new/{kind}",
            organiser::new_checkpoint,
        );
        route
            .post(
                "/organiser/quests/{quest}/checkpoints/new/{kind}",
                organiser::add_checkpoint,
            )
            .middleware(waiting());
        route.get("/organiser/quests/{quest}/checkpoints/{checkpoint}/qr", organiser::qr);
        route.get(
            "/organiser/quests/{quest}/checkpoints/{checkpoint}/qr.png",
            organiser::qr_png,
        );
        route.post("/organiser/quests/{quest}/reset", quests::reset);
        route.delete("/organiser/quests/{quest}", organiser::destroy);
    });

    // The files that let the phone apps open the website's links, its join links among them, when
    // it's deployed and its .env names them: see laranative::links...
    laranative::links::routes(route);

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
