//! The `laranative:*` commands, in the app's own console, as Laravel's commands are:
//! `cargo run -- laranative:run android` is `laranative run android`, run in the app.
//!
//! | Command | Does |
//! | --- | --- |
//! | `laranative:dev` | Serves the app for LaraNative Dev on a phone, and opens the dev console |
//! | `laranative:run` | Builds the app and runs it on a phone, an emulator or a simulator |
//! | `laranative:build` | Builds a release, for the stores |
//! | `laranative:plugin` | Adds, removes and lists the app's native features |
//! | `laranative:links` | The links that open the app |
//! | `laranative:updates` | Updates over the air: publishes the app's web pages and views to phones |
//! | `laranative:signing` | Sets up signing for releases |
//! | `laranative:logs` | Follows the app's log on a phone |
//! | `laranative:doctor` | Checks this computer has what LaraNative needs |
//!
//! Each passes what it's given to the `laranative` CLI, from the `PATH` or `LARANATIVE`, so they
//! take what it takes: `laranative:run --help` lists it. [`ServiceProvider`](crate::ServiceProvider)
//! registers them.

use laravel::console::{Commands, Console, clap};

/// Register the `laranative:*` commands.
pub(crate) fn register(commands: &mut Commands) {
    commands
        .add::<Dev>()
        .add::<Run>()
        .add::<Build>()
        .add::<Plugin>()
        .add::<Links>()
        .add::<Updates>()
        .add::<Signing>()
        .add::<Logs>()
        .add::<Doctor>();
}

macro_rules! laranative_commands {
    ($($type:ident => $name:literal, $cli:literal, $about:literal;)*) => {$(
        #[doc = $about]
        #[derive(clap::Parser)]
        #[command(name = $name, about = $about, disable_help_flag = true)]
        struct $type {
            /// What `laranative` takes: `--help` lists it.
            #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
            args: Vec<String>,
        }

        #[laravel::console::command(long_running)]
        impl $type {
            async fn handle(self, console: &mut Console) -> u8 {
                laranative(console, $cli, &self.args)
            }
        }
    )*};
}

laranative_commands! {
    Dev => "laranative:dev", "dev", "Serve the app for LaraNative Dev on a phone, and open the dev console";
    Run => "laranative:run", "run", "Build the app and run it on a phone, an emulator or a simulator";
    Build => "laranative:build", "build", "Build a release, ready for the app stores";
    Plugin => "laranative:plugin", "plugin", "The app's native features: add, remove and list them";
    Links => "laranative:links", "links", "The links that open the app";
    Updates => "laranative:updates", "updates", "Updates over the air: publish the app's web pages and views to phones";
    Signing => "laranative:signing", "signing", "Set up signing for release builds";
    Logs => "laranative:logs", "logs", "Follow the app's log on a phone or emulator";
    Doctor => "laranative:doctor", "doctor", "Check this computer has what LaraNative needs";
}

/// Run `laranative <command> <args>` here, as the person would, and answer with how it ended.
fn laranative(console: &mut Console, command: &str, args: &[String]) -> u8 {
    let program = std::env::var_os("LARANATIVE").unwrap_or_else(|| "laranative".into());
    match std::process::Command::new(&program).arg(command).args(args).status() {
        Ok(status) => status.code().and_then(|code| u8::try_from(code).ok()).unwrap_or(1),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            console.error(
                "LaraNative's CLI, `laranative`, isn't on the PATH: install it (`cargo install --path apps/cli` in \
                 LaraNative's checkout), or set LARANATIVE to where it is",
            );
            1
        }
        Err(error) => {
            console.error(format!("couldn't run `{}`: {error}", program.to_string_lossy()));
            1
        }
    }
}
