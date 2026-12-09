//! The crash log. A phone's own log (logcat, Console.app) is gone by the time anyone asks why the
//! app closed, so a panic is also written to the app's storage, as `storage/logs/crash.log`, and
//! reported when the app starts next: in the log, and by [`NativeApp::last_crash`](crate::NativeApp::last_crash).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once, PoisonError};
use std::time::SystemTime;

const CRASH_LOG: &str = "crash.log";

/// The last crash, once reported, so it isn't reported again.
const REPORTED: &str = "crash.reported.log";

/// A log this long is a crash loop's: the first crashes say more than the rest.
const MAX_LOG_BYTES: u64 = 256 * 1024;

/// Where panics are written: the running app's `storage/logs`.
static LOGS: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Write panics to `logs`, then do what the panic hook did before, such as logging them.
pub(crate) fn record_panics(logs: &Path) {
    *LOGS.lock().unwrap_or_else(PoisonError::into_inner) = Some(logs.to_owned());

    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            // (`try_lock`: a panic while the path is being set mustn't wait on itself.)
            let logs = LOGS.try_lock().ok().and_then(|logs| logs.clone());
            if let Some(logs) = logs {
                let thread = std::thread::current();
                let backtrace = std::backtrace::Backtrace::force_capture();
                let entry = format!(
                    "[{}] thread '{}' {panic}\n{backtrace}\n\n",
                    httpdate::fmt_http_date(SystemTime::now()),
                    thread.name().unwrap_or("unnamed"),
                );
                write(&logs.join(CRASH_LOG), &entry);
            }
            previous(panic);
        }));
    });
}

fn write(path: &Path, entry: &str) {
    if fs::metadata(path).is_ok_and(|metadata| metadata.len() > MAX_LOG_BYTES) {
        return;
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(entry.as_bytes());
    }
}

/// The crashes since the app last started, if it had any, now reported. They're kept, as
/// `crash.reported.log`, until the next crash.
pub(crate) fn report_last(logs: &Path) -> Option<String> {
    let path = logs.join(CRASH_LOG);
    let report = fs::read_to_string(&path).ok().filter(|report| !report.is_empty())?;
    let _ = fs::rename(&path, logs.join(REPORTED));
    tracing::error!("the app crashed when it last ran:\n{report}");
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_written_down_and_reported_at_the_next_start() {
        let logs = tempfile::tempdir().unwrap();
        record_panics(logs.path());
        assert_eq!(report_last(logs.path()), None);

        let crashed = std::thread::Builder::new()
            .name("bridge".to_owned())
            .spawn(|| panic!("the bridge fell over"))
            .unwrap()
            .join();
        assert!(crashed.is_err());

        let report = report_last(logs.path()).expect("the crash wasn't written down");
        assert!(report.contains("thread 'bridge' panicked at"), "{report}");
        assert!(report.contains("the bridge fell over"), "{report}");
        assert!(report.contains(" GMT] "), "{report}");

        // ...once.
        assert_eq!(report_last(logs.path()), None);
        assert!(logs.path().join(REPORTED).exists());
    }
}
