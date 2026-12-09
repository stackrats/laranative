//! The console on its own, with a stand-in dev server, for working on its pages: `cargo run -p
//! laranative-dev-console`, and `npm run dev` here for Vite's hot reload. Open
//! http://localhost:8000/_laranative.

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

fn main() -> ExitCode {
    let sample = Arc::new(dev_console::sample::Sample::new());
    dev_console::configure(sample, Path::new(env!("CARGO_MANIFEST_DIR"))).with_env("APP_DEBUG", "true").run()
}
