//! The server behind the demo code on laranative.com: whoever scans it gets the app in `..` on
//! their phone, in LaraNative Dev, with nothing to install on a computer.
//!
//! `laranative dev` is for one developer: every phone with its code shares one app, and sees what
//! the others do. Here each code on the website is a different one, and each gets a copy of the
//! app to itself: a process with its own database, in a directory that's deleted when the phone
//! leaves ([`visitors`]). The phone reaches it as it does a laptop, encrypted, with the key in the
//! code ([`gateway`]).
//!
//! ```sh
//! laranative-demo-server          # serve
//! laranative-demo-server code     # what the website needs to make codes
//! ```
//!
//! | Setting | What it is | By itself |
//! | --- | --- | --- |
//! | `DEMO_URL` | The address phones use, such as `https://demo.laranative.com:8443` | Required |
//! | `DEMO_LISTEN` | Where it listens | `0.0.0.0`, on the URL's port |
//! | `DEMO_KEY_FILE` | Its private key, made the first time. Codes stop working if it changes | `demo.key` |
//! | `DEMO_VISITORS` | How many phones at once | 20 |

mod directory;
mod gateway;
mod identity;
mod resources;
mod visitors;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use laranative_dev_protocol::ConnectLink;
use url::Url;

use crate::directory::Directory;
use crate::visitors::{Limits, Visitors};

/// The argument that makes this process one visitor's copy of the app.
const APP: &str = "app";

fn main() -> ExitCode {
    let command = std::env::args().nth(1);
    if command.as_deref() == Some(APP) {
        // The app doesn't start without its limits...
        if let Err(error) = resources::limit_app() {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
        return laranative_runtime::dev::run(app::configure(), ".");
    }
    let result = match command.as_deref() {
        None => serve(),
        Some("code") => code(),
        Some(other) => Err(format!("There's no `{other}`. Run it alone to serve, or with `code`.").into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

type Error = Box<dyn std::error::Error + Send + Sync>;

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn url() -> Result<Url, Error> {
    let url: Url = setting("DEMO_URL").ok_or("Set DEMO_URL to the address phones use.")?.parse()?;
    if url.scheme() != "https" || url.path() != "/" {
        return Err("DEMO_URL should be an https address with no path.".into());
    }
    Ok(url)
}

fn identity() -> Result<identity::Identity, Error> {
    let file = setting("DEMO_KEY_FILE").map_or_else(|| PathBuf::from("demo.key"), PathBuf::from);
    Ok(identity::Identity::at(&file)?)
}

/// Print the website's settings: the address, and the public half of the key.
fn code() -> Result<(), Error> {
    println!("DEMO_URL={}", url()?.as_str().trim_end_matches('/'));
    println!("DEMO_KEY={}", identity()?.public_key());
    Ok(())
}

fn serve() -> Result<(), Error> {
    let url = url()?;
    let identity = identity()?;
    let listen =
        setting("DEMO_LISTEN").unwrap_or_else(|| format!("0.0.0.0:{}", url.port_or_known_default().unwrap_or(443)));
    let most = setting("DEMO_VISITORS").map_or(Ok(20), |most| most.parse());
    let limits = Limits::for_visitors(most.map_err(|_| "DEMO_VISITORS should be a number.")?);
    // What the app takes as its own address: LaraNative Dev's relay on the phone...
    let origin = ConnectLink::new(url, "any").with_server_key(identity.spki()).preview_url();
    let origin = origin.as_str().trim_end_matches('/').to_owned();
    let directory = Directory::open(std::env::temp_dir().join("laranative-demo"))?;
    resources::prepare_server()?;

    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(async {
        let visitors = Arc::new(Visitors::new(std::env::current_exe()?, origin, limits, directory));
        let listener = tokio::net::TcpListener::bind(&listen).await?;
        eprintln!("The demo is on {listen}, for {} phones at once", limits.visitors);

        tokio::select! {
            () = gateway::serve(listener, identity.acceptor()?, Arc::clone(&visitors), stopped()) => {}
            () = visitors.sweep_forever() => {}
        }
        visitors.close().await;
        Ok(())
    })
}

/// Ctrl+C, or being told to stop, as a deploy does.
async fn stopped() {
    #[cfg(unix)]
    if let Ok(mut terminate) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
