//! The last few alerts, for `GET /api/v1/alerts` (ADR-020).
//!
//! A backend that runs as a Windows Service has no desktop and cannot show notifications. It
//! keeps the alerts here and the desktop app fetches and shows them.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use spiderred_core::api::{Alert, AlertLink};

/// How many alerts are kept. A window that was closed for a while only needs the news.
const KEPT: usize = 16;

/// A short, shared list of alerts. Cloning shares it.
#[derive(Clone, Default)]
pub(crate) struct AlertLog {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    last_id: u64,
    items: VecDeque<Alert>,
    /// When something last asked for the alerts. Only the desktop app does, every few seconds.
    last_read: Option<Instant>,
}

impl AlertLog {
    /// Adds an alert as the newest one.
    pub(crate) fn push(&self, title: String, body: String, link: Option<AlertLink>) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.last_id += 1;
        let alert = Alert {
            id: inner.last_id,
            title,
            body,
            created_at: jiff::Timestamp::now(),
            link,
        };
        if inner.items.len() == KEPT {
            inner.items.pop_front();
        }
        inner.items.push_back(alert);
    }

    /// Notes that something is reading the alerts right now.
    pub(crate) fn note_reader(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.last_read = Some(Instant::now());
    }

    /// Whether the alerts were read within the last `span`. The desktop app reads them every
    /// few seconds while it runs, so this says whether someone can show a notification.
    pub(crate) fn read_within(&self, span: Duration) -> bool {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.last_read.is_some_and(|at| at.elapsed() <= span)
    }

    /// The alerts newer than `after`, oldest first. `after = 0` returns everything kept.
    pub(crate) fn after(&self, after: u64) -> Vec<Alert> {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner
            .items
            .iter()
            .filter(|alert| alert.id > after)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(alerts: &[Alert]) -> Vec<u64> {
        alerts.iter().map(|alert| alert.id).collect()
    }

    #[test]
    fn numbers_alerts_from_one_and_returns_only_newer_ones() {
        let log = AlertLog::default();
        assert!(log.after(0).is_empty());
        log.push("a".to_owned(), "first".to_owned(), None);
        log.push(
            "b".to_owned(),
            "second".to_owned(),
            Some(AlertLink::Devices),
        );
        assert_eq!(ids(&log.after(0)), [1, 2]);
        assert_eq!(ids(&log.after(1)), [2]);
        assert!(log.after(2).is_empty());
        assert_eq!(log.after(1)[0].body, "second");
        assert_eq!(log.after(1)[0].link, Some(AlertLink::Devices));
    }

    #[test]
    fn knows_whether_someone_read_the_alerts_lately() {
        let log = AlertLog::default();
        assert!(
            !log.read_within(Duration::from_secs(10)),
            "nobody asked yet"
        );
        log.note_reader();
        assert!(log.read_within(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(30));
        assert!(
            !log.read_within(Duration::from_millis(10)),
            "that was too long ago"
        );
        assert!(log.read_within(Duration::from_secs(10)));
    }

    #[test]
    fn keeps_only_the_newest_alerts() {
        let log = AlertLog::default();
        for number in 0..(KEPT + 4) {
            log.push("t".to_owned(), number.to_string(), None);
        }
        let kept = log.after(0);
        assert_eq!(kept.len(), KEPT);
        assert_eq!(kept.first().map(|alert| alert.id), Some(5));
        assert_eq!(kept.last().map(|alert| alert.id), Some(20));
    }
}
