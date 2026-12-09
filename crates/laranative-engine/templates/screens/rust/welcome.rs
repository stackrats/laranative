//! The app's first screen: native, drawn by Jetpack Compose on Android and SwiftUI on iOS. A route
//! answers with a `Screen` as it would with a page, and a tap on one is a request to the app's
//! routes: https://laranative.com/docs/native-screens

use laranative::view::{Screen, button, item, open, section, text};

pub async fn show() -> Screen {
    Screen::new("Welcome")
        .child(text("Your Laravel app, on your phone").headline())
        .child(
            text(format!(
                "Laravel Rust {}, running inside the app with its own SQLite database. This screen is \
                 src/http/handlers/welcome.rs: change it and save.",
                laravel::VERSION
            ))
            .muted(),
        )
        .child(
            section([
                item("Native screens")
                    .subtitle("Routes answer with screens that Compose and SwiftUI draw")
                    .icon("phone"),
                item("The phone's features")
                    .subtitle("laranative plugin add camera")
                    .icon("camera"),
            ])
            .title("What's here"),
        )
        .child(
            button(
                "LaraNative's guide",
                open("https://laranative.com/docs"),
            )
            .full_width(),
        )
}
