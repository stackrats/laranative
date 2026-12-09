//! Runs the tools a job needs, reporting what they print line by line.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::Error;
use crate::events::{Event, Reporter};

/// Run `program` in `dir` with `env` added, sending each line it prints to `reporter`, and wait
/// for it.
pub(crate) fn run(
    program: &str,
    args: &[&str],
    dir: &Path,
    env: &[(&'static str, OsString)],
    reporter: &dyn Reporter,
) -> Result<(), Error> {
    let command_line = std::iter::once(program).chain(args.iter().copied()).collect::<Vec<_>>().join(" ");
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .envs(env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Spawn { program: program.to_owned(), source })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    std::thread::scope(|scope| {
        if let Some(stderr) = stderr {
            scope.spawn(|| forward(stderr, reporter));
        }
        if let Some(stdout) = stdout {
            forward(stdout, reporter);
        }
    });

    let status = child.wait().map_err(|source| Error::Spawn { program: program.to_owned(), source })?;
    if status.success() { Ok(()) } else { Err(Error::Failed { command: command_line, code: status.code() }) }
}

fn forward(stream: impl Read, reporter: &dyn Reporter) {
    for line in BufReader::new(stream).lines().map_while(Result::ok) {
        reporter.report(Event::Output { line });
    }
}

/// What `program` prints, run in `dir`, when it succeeds: for a question to a tool, such as Git's
/// list of a repository's tags, rather than a step of a job.
pub(crate) fn output(program: &str, args: &[&str], dir: &Path) -> Option<String> {
    let output = Command::new(program).args(args).current_dir(dir).stdin(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The name of an executable on this platform: `npm` is `npm.cmd` on Windows.
pub(crate) fn script(name: &str) -> String {
    if cfg!(windows) { format!("{name}.cmd") } else { name.to_owned() }
}
