use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        Ok(props! {
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            // In the app, where the phone's camera, scanner and the rest are: pages offer them...
            inApp => laranative::is_available(),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
