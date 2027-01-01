//! How much of the computer the server and each copy of the app may use.

use std::io;

#[cfg(target_os = "linux")]
use rustix::process::{DumpableBehavior, set_dumpable_behavior};
#[cfg(unix)]
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// How much memory a copy of the app can take beyond what it starts with. A busy one takes 30 MB
/// as this counts it, which is mostly room for its threads.
#[cfg(target_os = "linux")]
const MEMORY: u64 = 48 * 1024 * 1024;
/// The largest file it can write. Its database is far smaller.
#[cfg(unix)]
const FILE: u64 = 16 * 1024 * 1024;
#[cfg(unix)]
const OPEN_FILES: u64 = 512;

/// Limit this process, one visitor's copy of the app, so that whatever its phone sends, the others
/// keep theirs. One that wants more than this stops, and its phone gets a new one.
pub(crate) fn limit_app() -> io::Result<()> {
    #[cfg(unix)]
    {
        limit(Resource::Fsize, FILE)?;
        limit(Resource::Nofile, OPEN_FILES)?;
    }
    #[cfg(target_os = "linux")]
    {
        limit(Resource::Data, memory_in_use()? + MEMORY)?;
        // If the computer runs out all the same, it stops one of these before the server. Some
        // containers don't let a process say so.
        let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
    }
    leave_no_trace()
}

/// Keep what's in this process's memory and environment (the server's key, a visitor's token) out
/// of the computer's crash reports.
fn leave_no_trace() -> io::Result<()> {
    #[cfg(unix)]
    limit(Resource::Core, 0)?;
    // Some systems report a crash whatever the limit, with the process's environment...
    #[cfg(target_os = "linux")]
    set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    Ok(())
}

/// Ready this process to be the server, and let it open as many files as it's allowed: each
/// connection is one.
pub(crate) fn prepare_server() -> io::Result<()> {
    leave_no_trace()?;
    #[cfg(unix)]
    {
        let allowed = getrlimit(Resource::Nofile);
        setrlimit(Resource::Nofile, Rlimit { current: allowed.maximum, maximum: allowed.maximum })?;
    }
    Ok(())
}

#[cfg(unix)]
fn limit(resource: Resource, most: u64) -> io::Result<()> {
    let most = Some(getrlimit(resource).maximum.map_or(most, |allowed| allowed.min(most)));
    Ok(setrlimit(resource, Rlimit { current: most, maximum: most })?)
}

/// This process's memory, as the limit counts it.
#[cfg(target_os = "linux")]
fn memory_in_use() -> io::Result<u64> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let kilobytes =
        status.lines().find_map(|line| line.strip_prefix("VmData:")?.trim().strip_suffix(" kB")?.parse().ok());
    kilobytes.map(|kilobytes: u64| kilobytes * 1024).ok_or_else(|| io::Error::other("no VmData in /proc/self/status"))
}
