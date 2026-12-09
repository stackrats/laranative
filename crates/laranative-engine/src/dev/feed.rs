//! Everything the dev console shows, kept here rather than in the app so it outlives the app's
//! restarts: the app's own entries, read from it as they happen, and the dev tools' own, such as
//! builds and what phones' webviews print.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use laranative_dev_protocol::{Entry, EntryKind};
use tokio::sync::broadcast;

/// How many entries a newly opened console gets.
const KEEP: usize = 2000;

pub(crate) struct Feed {
    ids: AtomicU64,
    recent: Mutex<VecDeque<Entry>>,
    live: broadcast::Sender<Entry>,
}

impl Default for Feed {
    fn default() -> Self {
        Self {
            ids: AtomicU64::new(1),
            recent: Mutex::new(VecDeque::with_capacity(KEEP)),
            live: broadcast::channel(1024).0,
        }
    }
}

impl Feed {
    /// Record something that happened now. Entries get this feed's ids, wherever they came from,
    /// so ids keep increasing across the app's restarts.
    pub(crate) fn record(&self, kind: EntryKind) {
        self.record_at(now(), kind);
    }

    pub(crate) fn record_at(&self, at: u64, kind: EntryKind) {
        let entry = Entry { id: self.ids.fetch_add(1, Ordering::Relaxed), at, kind };

        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        if recent.len() == KEEP {
            recent.pop_front();
        }
        recent.push_back(entry.clone());
        drop(recent);

        let _ = self.live.send(entry);
    }

    /// Record a line from a webview's console, unless the same line arrived in the last few
    /// seconds: LaraNative Dev reports its page's console itself, and the DevTools connection of a
    /// phone on USB sees the same lines.
    pub(crate) fn record_console(&self, kind: EntryKind) {
        let EntryKind::Console { level, message, .. } = &kind else { return self.record(kind) };
        let now = now();
        let seen = self.recent.lock().unwrap_or_else(PoisonError::into_inner).iter().rev().take(200).any(|entry| {
            now.saturating_sub(entry.at) < 3000
                && matches!(&entry.kind, EntryKind::Console { level: seen_level, message: seen_message, .. } if seen_level == level && seen_message == message)
        });
        if !seen {
            self.record(kind);
        }
    }

    /// Everything kept, oldest first.
    pub(crate) fn recent(&self) -> Vec<Entry> {
        self.recent.lock().unwrap_or_else(PoisonError::into_inner).iter().cloned().collect()
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Entry> {
        self.live.subscribe()
    }
}

/// Milliseconds since the Unix epoch.
pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn console(message: &str, device: &str) -> EntryKind {
        EntryKind::Console {
            level: "error".into(),
            message: message.into(),
            source: None,
            stack: None,
            device: device.into(),
        }
    }

    #[test]
    fn a_console_line_seen_from_both_sources_is_kept_once() {
        let feed = Feed::default();
        feed.record_console(console("Uncaught TypeError", "OPPO Reno14 Pro 5G"));
        feed.record_console(console("Uncaught TypeError", "CPH2701"));
        feed.record_console(console("Another", "CPH2701"));
        assert_eq!(feed.recent().len(), 2);
    }

    #[test]
    fn entries_get_increasing_ids_whatever_their_source_called_them() {
        let feed = Feed::default();
        let mut live = feed.subscribe();
        feed.record_at(5, EntryKind::Phone { connected: true, device: "a".into(), ready: true });
        feed.record(EntryKind::Phone { connected: false, device: "a".into(), ready: false });

        let recent = feed.recent();
        assert_eq!(recent.len(), 2);
        assert!(recent[0].id < recent[1].id);
        assert_eq!(recent[0].at, 5);
        assert_eq!(live.try_recv().unwrap().id, recent[0].id);
    }
}
