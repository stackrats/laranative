//! The phone's settings: a native screen, drawn by Compose and SwiftUI, as all of Quest's are.

use laranative::view::{Screen, button, item, section, submit, text, visit};
use laravel::prelude::*;
use laravel::session::Session;

use super::tell;
use crate::sync;

pub async fn show(session: Session) -> laravel::Result<Screen> {
    let waiting = sync::waiting().await?;
    let network = laranative::network::status().await.ok();
    let device = laranative::device::info().await.ok();
    let biometrics = laranative::biometrics::status().await.ok();

    let connection = match network.as_ref() {
        Some(network) if network.connected => network.kind.clone(),
        Some(_) => "Offline".to_owned(),
        None => "Unknown".to_owned(),
    };
    let mut phone = vec![item("Connection").icon("wifi").detail(connection)];
    if let Some(device) = device {
        phone.push(
            item("Phone")
                .icon("phone")
                .subtitle(device.model.unwrap_or_default())
                .detail(device.os_version.unwrap_or_default()),
        );
    }
    phone.push(
        item("Face or fingerprint")
            .icon("fingerprint")
            .detail(match biometrics {
                Some(status) if status.is_available => "Ready",
                Some(_) => "Not set up",
                None => "Unavailable",
            }),
    );

    let results = if waiting == 0 {
        item("Results").icon("check").detail("All sent")
    } else {
        item("Results waiting to send")
            .icon("refresh")
            .detail(waiting.to_string())
    };
    let runtime = format!("Laravel Rust {} on {}", laravel::VERSION, std::env::consts::OS);
    Ok(Screen::new("Settings")
        .accent("#7c3aed")
        .refreshable()
        .message(session.get::<String>("status").unwrap_or_default())
        .child(section([results]).title("Leaderboards"))
        .child(
            text("Results go when the phone is online, even if Quest is closed by then.")
                .caption()
                .muted(),
        )
        .child(
            button("Send them now", submit("/settings/send"))
                .icon("refresh")
                .outlined()
                .full_width(),
        )
        .child(section(phone).title("This phone"))
        .child(section([
            item("Organiser mode").icon("lock").on(visit("/organiser")),
            item("Quest's permissions").icon("settings").on(submit("/settings/app")),
        ]))
        .child(text(runtime).caption().muted()))
}

/// Send the waiting results now.
pub async fn send(session: Session) -> laravel::Result<Redirect> {
    sync::retry().await?;
    session.flash("status", "Sending…");
    Ok(Redirect::to("/settings"))
}

/// The phone's settings for Quest: its permissions.
pub async fn app(session: Session) -> laravel::Result<Redirect> {
    tell(&session, laranative::system::open_app_settings().await, "");
    Ok(Redirect::to("/settings"))
}
