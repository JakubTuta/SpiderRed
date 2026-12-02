//! Shows a Windows notification for every alert the backend reports (ADR-020).
//!
//! A backend that runs as a service has no desktop to show notifications on, so the app asks
//! for the recent alerts every few seconds and shows the new ones itself. Whether alerts are
//! wanted is decided by the backend (a setting), not here.

use std::time::Duration;

use spiderred_core::api::{Alert, AlertList};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio_util::sync::CancellationToken;

use crate::backend::Backend;
use crate::connect;

/// How often the backend is asked for new alerts.
const POLL_EVERY: Duration = Duration::from_secs(3);

/// How long one question may take.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);

/// Starts watching for alerts. Stops when the app quits.
pub(crate) fn watch(app: AppHandle, shutdown: CancellationToken) {
    tauri::async_runtime::spawn(async move {
        let mut seen = SeenAlerts::default();
        let mut warned = false;
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                () = tokio::time::sleep(POLL_EVERY) => {}
            }
            let Some(alerts) = fetch(&app).await else {
                continue;
            };
            for alert in seen.new_among(alerts) {
                let shown = app
                    .notification()
                    .builder()
                    .title(alert.title)
                    .body(alert.body)
                    .show();
                if let Err(error) = shown
                    && !warned
                {
                    // Say it once: a notification that cannot be shown will keep failing.
                    warned = true;
                    tracing::warn!(%error, "could not show a notification");
                }
            }
        }
    });
}

/// The backend's recent alerts, oldest first. `None` when it did not answer.
async fn fetch(app: &AppHandle) -> Option<Vec<Alert>> {
    let connection = app.state::<Backend>().connection().await.ok()?;
    let answer = connect::get(&connection, "/api/v1/alerts", ANSWER_WITHIN).await?;
    if answer.status != 200 {
        return None;
    }
    let list: AlertList = serde_json::from_slice(&answer.body).ok()?;
    Some(list.items)
}

/// Remembers which alerts were shown, to show each one once.
#[derive(Default)]
struct SeenAlerts {
    /// The newest id seen, or `None` before the first answer.
    newest: Option<u64>,
}

impl SeenAlerts {
    /// The alerts in `items` that were not seen before.
    ///
    /// The first answer only sets the starting point: what happened before the app looked is
    /// not news. Ids start again from 1 when the backend restarts, so when the newest id goes
    /// down, everything in the list happened after the restart.
    fn new_among(&mut self, items: Vec<Alert>) -> Vec<Alert> {
        let newest = items.iter().map(|alert| alert.id).max();
        let Some(seen) = self.newest else {
            self.newest = Some(newest.unwrap_or(0));
            return Vec::new();
        };
        let restarted =
            newest.is_some_and(|newest| newest < seen) || (newest.is_none() && seen > 0);
        let since = if restarted { 0 } else { seen };
        self.newest = Some(newest.unwrap_or(0));
        items.into_iter().filter(|alert| alert.id > since).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(id: u64) -> Alert {
        Alert {
            id,
            title: "title".to_owned(),
            body: format!("body {id}"),
            created_at: jiff::Timestamp::UNIX_EPOCH,
        }
    }

    fn ids(alerts: &[Alert]) -> Vec<u64> {
        alerts.iter().map(|alert| alert.id).collect()
    }

    #[test]
    fn does_not_replay_what_happened_before_the_first_look() {
        let mut seen = SeenAlerts::default();
        assert!(seen.new_among(vec![alert(1), alert(2)]).is_empty());
        assert!(seen.new_among(vec![alert(1), alert(2)]).is_empty());
    }

    #[test]
    fn shows_each_new_alert_once() {
        let mut seen = SeenAlerts::default();
        seen.new_among(vec![alert(1)]);
        assert_eq!(
            ids(&seen.new_among(vec![alert(1), alert(2), alert(3)])),
            [2, 3]
        );
        assert!(
            seen.new_among(vec![alert(1), alert(2), alert(3)])
                .is_empty()
        );
    }

    #[test]
    fn starts_from_nothing_when_the_first_answer_was_empty() {
        let mut seen = SeenAlerts::default();
        assert!(seen.new_among(Vec::new()).is_empty());
        assert_eq!(ids(&seen.new_among(vec![alert(1)])), [1]);
    }

    #[test]
    fn shows_alerts_after_the_backend_restarted_and_numbers_began_again() {
        let mut seen = SeenAlerts::default();
        seen.new_among(vec![alert(4), alert(5)]);
        assert_eq!(ids(&seen.new_among(vec![alert(1)])), [1]);
        // And it carries on from there.
        assert_eq!(ids(&seen.new_among(vec![alert(1), alert(2)])), [2]);
    }

    #[test]
    fn stays_quiet_when_the_backend_restarted_without_news() {
        let mut seen = SeenAlerts::default();
        seen.new_among(vec![alert(4)]);
        assert!(seen.new_among(Vec::new()).is_empty());
        assert_eq!(ids(&seen.new_among(vec![alert(1)])), [1]);
    }
}
