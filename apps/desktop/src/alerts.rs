//! Shows a Windows notification for every alert the backend reports (ADR-020).
//!
//! A backend that runs as a service has no desktop to show notifications on, so the app asks
//! for the recent alerts every few seconds and shows the new ones itself. Whether alerts are
//! wanted is decided by the backend (a setting), not here.
//!
//! A click on a notification brings the window to the front and opens the page the alert is
//! about, such as the page of the new device. Windows reports a click only while the toast is
//! on screen, not once it moved to the Action Center.

use std::time::Duration;

use spiderred_core::api::{Alert, AlertLink, AlertList};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::{ActionPerformed, NotificationExt};
use tokio_util::sync::CancellationToken;

use crate::backend::Backend;
use crate::connect;
use crate::show_main_window;

/// How often the backend is asked for new alerts.
const POLL_EVERY: Duration = Duration::from_secs(3);

/// How long one question may take.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);

/// The name of the toast's extra value that holds the page a click opens.
const PAGE_KEY: &str = "page";

/// The action id Windows reports for a click on the toast itself.
const CLICK: &str = "tap";

/// The event the web app listens for (`web/src/lib/open-page.ts`).
const OPEN_PAGE_EVENT: &str = "spiderred:open-page";

/// Starts watching for alerts. Stops when the app quits.
pub(crate) fn watch(app: AppHandle, shutdown: CancellationToken) {
    // Before the first toast: a toast shown earlier would report no click.
    open_page_on_click(&app);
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
                let mut toast = app
                    .notification()
                    .builder()
                    .title(alert.title)
                    .body(alert.body);
                if let Some(link) = &alert.link {
                    toast = toast.extra(PAGE_KEY, page_for(link));
                }
                let shown = toast.show();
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

/// Makes a click on a toast bring the window to the front and open the page of its alert.
fn open_page_on_click(app: &AppHandle) {
    let handle = app.clone();
    let registered = app.notification().on_action(move |performed| {
        let Some(path) = page_clicked(performed) else {
            return;
        };
        show_main_window(&handle);
        let Some(script) = open_page_script(&path) else {
            return;
        };
        if let Some(window) = handle.get_webview_window("main")
            && let Err(error) = window.eval(script)
        {
            tracing::warn!(%error, "could not open the page of a notification");
        }
    });
    if let Err(error) = registered {
        tracing::warn!(%error, "a click on a notification will not open a page");
    }
}

/// The page a click leads to, as the toast carried it. `None` for anything but a click. A click
/// on a toast without a page still brings the window to the front, so it gives an empty path.
fn page_clicked(performed: &ActionPerformed) -> Option<String> {
    if performed.action_id() != CLICK {
        return None;
    }
    let page = performed
        .notification()
        .and_then(|toast| toast.extra().get(PAGE_KEY))
        .and_then(serde_json::Value::as_str);
    Some(page.unwrap_or_default().to_owned())
}

/// The page of the app an alert is about.
fn page_for(link: &AlertLink) -> String {
    match link {
        AlertLink::Device { id } => format!("/devices/{id}"),
        AlertLink::Devices => "/devices".to_owned(),
        AlertLink::Blocking => "/blocking".to_owned(),
        AlertLink::Past => "/past".to_owned(),
    }
}

/// The script that asks the web app to open `path`. `None` unless the path is made of lower
/// case letters, digits and slashes only: it goes into a script, and the web app only opens a
/// few pages anyway.
fn open_page_script(path: &str) -> Option<String> {
    let plain = path.starts_with('/')
        && path
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'/');
    plain.then(|| {
        format!(
            "window.dispatchEvent(new CustomEvent('{OPEN_PAGE_EVENT}', {{ detail: '{path}' }}))"
        )
    })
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
            link: None,
        }
    }

    fn performed(action_id: &str, page: Option<&str>) -> ActionPerformed {
        let extra = page.map_or_else(
            || serde_json::json!({}),
            |page| serde_json::json!({ PAGE_KEY: page }),
        );
        serde_json::from_value(serde_json::json!({
            "actionId": action_id,
            "inputValue": null,
            "notification": { "id": 1, "title": "New device", "extra": extra },
        }))
        .expect("a performed action")
    }

    #[test]
    fn leads_each_alert_to_its_page() {
        assert_eq!(page_for(&AlertLink::Device { id: 42 }), "/devices/42");
        assert_eq!(page_for(&AlertLink::Devices), "/devices");
        assert_eq!(page_for(&AlertLink::Blocking), "/blocking");
        assert_eq!(page_for(&AlertLink::Past), "/past");
    }

    #[test]
    fn opens_the_page_the_toast_carried_when_it_is_clicked() {
        assert_eq!(
            page_clicked(&performed("tap", Some("/devices/7"))).as_deref(),
            Some("/devices/7")
        );
    }

    #[test]
    fn only_brings_the_window_forward_when_the_toast_has_no_page() {
        assert_eq!(page_clicked(&performed("tap", None)).as_deref(), Some(""));
    }

    #[test]
    fn ignores_what_is_not_a_click_on_the_toast() {
        assert_eq!(
            page_clicked(&performed("dismiss", Some("/devices/7"))),
            None
        );
    }

    #[test]
    fn still_brings_the_window_forward_when_the_toast_cannot_be_read() {
        let unreadable: ActionPerformed = serde_json::from_value(serde_json::json!({
            "actionId": "tap",
            "inputValue": null,
            "notification": { "id": "not a number" },
        }))
        .expect("a performed action");
        assert_eq!(page_clicked(&unreadable).as_deref(), Some(""));
    }

    #[test]
    fn asks_the_web_app_for_a_plain_path() {
        assert_eq!(
            open_page_script("/devices/7").as_deref(),
            Some(
                "window.dispatchEvent(new CustomEvent('spiderred:open-page', { detail: '/devices/7' }))"
            )
        );
    }

    #[test]
    fn refuses_a_path_that_could_change_the_script() {
        for path in [
            "",
            "devices",
            "/devices/7'); alert(1); ('",
            "/devices/7\n",
            "/Devices",
            "/devices?x=1",
            "//example.org/a b",
        ] {
            assert_eq!(open_page_script(path), None, "{path}");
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
