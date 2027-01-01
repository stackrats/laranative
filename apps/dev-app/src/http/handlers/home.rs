//! The home screen: scan a dev server's code, paste its link, or open one the phone has opened
//! before; and, while the phone connects, how it's going.

use laranative::view::{Screen, screen};
use laranative_dev_protocol::ConnectLink;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use laravel::view::data;
use serde::{Deserialize, Serialize};

use crate::connection::{self, Stage, Status};
use crate::models::Server;

/// On a computer, in a browser, there's no phone to connect.
const NO_PHONE: &str = "Connecting needs the phone: this is LaraNative Dev's home screen, in a browser.";

pub async fn show(session: Session) -> laravel::Result<Screen> {
    let shell = connection::shell();
    let status = shell.as_ref().map(|shell| shell.status()).unwrap_or_default();
    // A scan the camera refused, which the phone's settings can put right...
    let camera = session.get::<bool>("camera").unwrap_or(false);
    screen(
        "home",
        data! {
            status => Shown::from(&status),
            camera,
            servers => Server::recent().await?.into_iter().map(Recent::from).collect::<Vec<_>>(),
            version => shell.map(|shell| shell.version()).unwrap_or_default(),
        },
    )
}

/// A dev server opened before, as the home screen lists it: without its link, which holds its token.
#[derive(Serialize)]
struct Recent {
    id: i64,
    address: String,
    opened_at: laravel::time::Timestamp,
}

impl From<Server> for Recent {
    fn from(server: Server) -> Self {
        Self { id: server.id, address: server.address().to_owned(), opened_at: server.opened_at }
    }
}

/// How the connection is going, as the home screen shows it.
#[derive(Serialize)]
struct Shown {
    stage: Stage,
    title: &'static str,
    progress: f64,
    under_way: bool,
    failed: bool,
    asking: bool,
    message: String,
    settings: bool,
    retry: bool,
    server: String,
    elsewhere: bool,
    demo: bool,
}

impl From<&Status> for Shown {
    fn from(status: &Status) -> Self {
        Self {
            stage: status.stage,
            title: status.title(),
            progress: status.stage.progress(),
            under_way: status.stage.is_under_way(),
            failed: status.stage == Stage::Failed,
            asking: status.stage == Stage::Asking,
            message: status.message.clone(),
            settings: status.settings,
            retry: status.retry,
            server: status.server.clone(),
            elsewhere: status.elsewhere,
            demo: status.demo,
        }
    }
}

/// Scan a dev server's code with the camera, and connect to it.
pub async fn scan(session: Session) -> laravel::Result<Redirect> {
    let Some(shell) = connection::shell() else {
        session.flash("status", NO_PHONE);
        return Ok(Redirect::to("/"));
    };
    match laranative::scanner::scan().await {
        Ok(Some(code)) => shell.connect(code.content),
        // Cancelled, or the camera refused: then the phone's settings can allow it...
        Ok(None) => {
            if !camera_allowed().await {
                session.flash("camera", true);
            }
        }
        Err(error) => session.flash("status", error.to_string()),
    }
    Ok(Redirect::to("/"))
}

async fn camera_allowed() -> bool {
    let answer = laranative::call("Scanner.CheckPermissions", serde_json::json!({})).await;
    answer.is_ok_and(|answer| answer["camera"] == "granted")
}

/// A link pasted rather than scanned.
#[laravel::input]
#[validate(anyone)]
pub struct Paste {
    #[validate(required, max_length(2000))]
    link: String,
}

/// Connect to the dev server a pasted link points to.
pub async fn connect(session: Session, Valid(paste): Valid<Paste>) -> laravel::Result<Redirect> {
    let link = paste.link.trim();
    if let Err(message) = ConnectLink::parse(link) {
        invalid!(link => message);
    }
    match connection::shell() {
        Some(shell) => shell.connect(link.to_owned()),
        None => session.flash("status", NO_PHONE),
    }
    Ok(Redirect::to("/"))
}

/// Open LaraNative's demo.
pub async fn demo(session: Session) -> Redirect {
    match connection::shell() {
        Some(shell) => shell.demo(),
        None => session.flash("status", NO_PHONE),
    }
    Redirect::to("/")
}

/// Connect to the dev server the home screen asked about.
pub async fn approve() -> Redirect {
    if let Some(shell) = connection::shell() {
        shell.approve();
    }
    Redirect::to("/")
}

/// Don't connect to the dev server the home screen asked about.
pub async fn decline() -> Redirect {
    if let Some(shell) = connection::shell() {
        shell.decline();
    }
    Redirect::to("/")
}

/// Try the last link again.
pub async fn retry() -> Redirect {
    if let Some(shell) = connection::shell() {
        shell.retry();
    }
    Redirect::to("/")
}

/// The app's page in the phone's settings, to allow what was refused.
pub async fn settings(session: Session) -> Redirect {
    if let Err(error) = laranative::system::open_app_settings().await {
        session.flash("status", error.to_string());
    }
    Redirect::to("/")
}

#[derive(Deserialize)]
pub struct Id {
    id: i64,
}

/// Open the app from a dev server the phone has opened before.
pub async fn open(Params(Id { id }): Params<Id>, session: Session) -> laravel::Result<Redirect> {
    let Some(server) = Server::find(id).await? else {
        return Ok(Redirect::to("/"));
    };
    match connection::shell() {
        Some(shell) => shell.connect(server.link),
        None => session.flash("status", NO_PHONE),
    }
    Ok(Redirect::to("/"))
}

/// Forget a dev server.
pub async fn forget(Params(Id { id }): Params<Id>, session: Session) -> laravel::Result<Redirect> {
    if let Some(server) = Server::find(id).await? {
        server.delete().await?;
        session.flash("status", "Forgotten");
    }
    Ok(Redirect::to("/"))
}
