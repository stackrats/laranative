use std::time::Duration;

use laranative::haptics::{self, Feedback};
use laranative::view::{Screen, item, section, submit};
use laranative::{biometrics, notifications, share};
use laravel::prelude::*;

use super::screen;

/// The reminder's id: asking again replaces it.
const REMINDER: i32 = 1;

pub async fn index(session: Session) -> Screen {
    screen("Your phone", "phone.rs", &session)
        .child(
            section([
                item("Success").icon("check-circle").on(submit("/phone/feel/success")),
                item("Warning").icon("warning").on(submit("/phone/feel/warning")),
                item("Error").icon("close").on(submit("/phone/feel/error")),
            ])
            .title("Haptics")
            .footer("Each one feels different."),
        )
        .child(
            section([item("Check it's you").icon("fingerprint").on(submit("/phone/confirm"))])
                .title("Biometrics")
                .footer("Your phone does the checking. Laravel only hears yes or no."),
        )
        .child(
            section([item("Remind me in 10 seconds").icon("notifications").on(submit("/phone/remind"))])
                .title("Notifications")
                .footer("It shows even if you close the app."),
        )
        .child(
            section([item("Share LaraNative").icon("share").on(submit("/phone/share"))])
                .title("Sharing")
                .footer("Your phone's own share sheet."),
        )
}

pub async fn feel(Params(feedback): Params<String>, session: Session) -> laravel::Result<Redirect> {
    let feedback = match feedback.as_str() {
        "success" => Feedback::Success,
        "warning" => Feedback::Warning,
        "error" => Feedback::Error,
        _ => return Err(laravel::abort(404)),
    };
    if haptics::feedback(feedback).await.is_err() {
        session.flash("status", "This phone couldn't do that");
    }
    Ok(redirect!(index))
}

pub async fn confirm(session: Session) -> Redirect {
    let status = match biometrics::prompt("Show the demo it's you").title("Is it you?").authenticate().await {
        Ok(true) => "It's you",
        Ok(false) => "Not confirmed",
        Err(_) => "This phone has no fingerprint, face or PIN set up",
    };
    session.flash("status", status);
    redirect!(index)
}

pub async fn remind(session: Session) -> Redirect {
    let shown = notifications::notification(REMINDER, "Time to read")
        .body("Sent by a Laravel route, ten seconds ago.")
        .after(Duration::from_secs(10))
        .show()
        .await;
    session.flash("status", if shown.is_ok() { "Coming in 10 seconds" } else { "Notifications are off for this app" });
    redirect!(index)
}

pub async fn share(session: Session) -> Redirect {
    if share::url("LaraNative", "Native mobile apps with Laravel", "https://laranative.com").await.is_err() {
        session.flash("status", "This phone couldn't share");
    }
    redirect!(index)
}
