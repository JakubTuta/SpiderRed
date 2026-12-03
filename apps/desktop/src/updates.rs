//! Looking for new versions, and installing one when the user asks (ADR-028).
//!
//! Only this app makes the call, as the signed-in user. The background service never does. The
//! app looks once a day while it runs, if the setting is on, and tells the user once per
//! version. It never installs by itself: that needs a click in Settings.
//!
//! The updater plugin checks the signature of every installer against the public key in
//! `tauri.conf.json` before it starts one. This module adds two more limits of its own: the
//! installer must come from this project's releases, and nothing is asked unless the user
//! allows it.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use spiderred_core::api::{Settings, UpdatePhase, UpdateStatus};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, Updater, UpdaterExt};
use tokio_util::sync::CancellationToken;

use crate::backend::Backend;
use crate::connect;

/// How long after the app starts the first automatic look happens.
const FIRST_LOOK_AFTER: Duration = Duration::from_mins(2);

/// How often the app asks itself whether a look is due.
const TICK: Duration = Duration::from_hours(1);

/// How long to leave between two automatic looks.
const LOOK_EVERY: Duration = Duration::from_hours(24);

/// How long the backend gets to answer the question "is this switched on?".
const SETTINGS_WITHIN: Duration = Duration::from_secs(2);

/// How long one request to the update server may take.
const REQUEST_WITHIN: Duration = Duration::from_secs(30);

/// The only host an installer may be downloaded from, and where on it (ADR-028).
const DOWNLOAD_HOST: &str = "github.com";
const DOWNLOAD_PATH_PREFIX: &str = "/JakubTuta/SpiderRed/releases/download/";

/// In a debug build nothing is looked up by itself, unless this is set to anything.
const DEBUG_LOOK_VARIABLE: &str = "SPIDERRED_CHECK_UPDATES";

/// In a debug build, the address of a fake update server to ask instead of GitHub.
const DEBUG_ENDPOINT_VARIABLE: &str = "SPIDERRED_UPDATE_ENDPOINT";

/// What the user sees when a look did not work.
const LOOK_FAILED: &str =
    "We could not look for a new version. Your internet may be down. We will try again later.";

/// What the user sees when an install did not work.
const INSTALL_FAILED: &str =
    "The new version could not be installed, so nothing was changed. Try again in a little while.";

/// What came of one look.
enum Outcome {
    /// Nothing newer exists.
    Nothing,
    /// A newer version exists.
    Newer { version: String, notes: String },
    /// The look did not work.
    Failed,
}

/// Everything the app knows about newer versions. Kept in Tauri's managed state.
pub(crate) struct Updates {
    inner: Mutex<Inner>,
}

struct Inner {
    phase: UpdatePhase,
    /// The newer version that **Install** would start.
    pending: Option<Update>,
    /// When the last look ended, however it ended.
    last_look: Option<Instant>,
    /// The newest version the user was already told about.
    told_about: Option<String>,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            inner: Mutex::new(Inner {
                phase: UpdatePhase::NotChecked,
                pending: None,
                last_look: None,
                told_about: None,
            }),
        }
    }
}

impl Updates {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves plain data behind, so carry on.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What to show the user.
    pub(crate) fn status(&self) -> UpdateStatus {
        UpdateStatus {
            current_version: env!("CARGO_PKG_VERSION").to_owned(),
            phase: self.lock().phase.clone(),
        }
    }

    /// Starts a look. `false` when one is already running or an install has begun.
    fn begin_look(&self) -> bool {
        let mut inner = self.lock();
        if matches!(inner.phase, UpdatePhase::Checking | UpdatePhase::Installing) {
            return false;
        }
        inner.phase = UpdatePhase::Checking;
        true
    }

    /// Records how a look ended. Returns the version to tell the user about, when this look
    /// should do that and the user was not told yet.
    fn finish_look(
        &self,
        outcome: Outcome,
        newer: Option<Update>,
        announce: bool,
    ) -> Option<String> {
        let mut inner = self.lock();
        inner.last_look = Some(Instant::now());
        inner.pending = None;
        match outcome {
            Outcome::Nothing => {
                inner.phase = UpdatePhase::UpToDate {
                    checked_at: Timestamp::now(),
                };
                None
            }
            Outcome::Failed => {
                inner.phase = UpdatePhase::Failed {
                    message: LOOK_FAILED.to_owned(),
                };
                None
            }
            Outcome::Newer { version, notes } => {
                inner.pending = newer;
                inner.phase = UpdatePhase::Available {
                    version: version.clone(),
                    notes,
                };
                let new_to_the_user = inner.told_about.as_deref() != Some(version.as_str());
                if announce && new_to_the_user {
                    inner.told_about = Some(version.clone());
                    return Some(version);
                }
                None
            }
        }
    }

    /// Takes the newer version out for installing. `None` when there is nothing to install.
    fn begin_install(&self) -> Option<Update> {
        let mut inner = self.lock();
        if !matches!(inner.phase, UpdatePhase::Available { .. }) {
            return None;
        }
        let update = inner.pending.take()?;
        inner.phase = UpdatePhase::Installing;
        Some(update)
    }

    fn fail_install(&self) {
        self.lock().phase = UpdatePhase::Failed {
            message: INSTALL_FAILED.to_owned(),
        };
    }

    /// How long ago the last look ended. `None` when there was none.
    fn since_last_look(&self) -> Option<Duration> {
        self.lock().last_look.map(|at| at.elapsed())
    }
}

/// Whether an automatic look is due: the user allows it, and none happened in the last day.
fn is_due(allowed: bool, since_last_look: Option<Duration>) -> bool {
    allowed && since_last_look.is_none_or(|elapsed| elapsed >= LOOK_EVERY)
}

/// Whether an installer may be fetched from this address. Only this project's releases on
/// GitHub. In a debug build a server on this PC is allowed too, for trying it out.
fn download_is_allowed(scheme: &str, host: Option<&str>, path: &str) -> bool {
    if scheme == "https" && host == Some(DOWNLOAD_HOST) && path.starts_with(DOWNLOAD_PATH_PREFIX) {
        return true;
    }
    cfg!(debug_assertions) && matches!(host, Some("127.0.0.1" | "localhost"))
}

/// Starts the daily look. Stops when the app quits.
pub(crate) fn watch(app: AppHandle, shutdown: CancellationToken) {
    if cfg!(debug_assertions) && std::env::var_os(DEBUG_LOOK_VARIABLE).is_none() {
        tracing::info!("not looking for new versions in a debug build");
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut wait = FIRST_LOOK_AFTER;
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                () = tokio::time::sleep(wait) => {}
            }
            wait = TICK;
            let since = app.state::<Updates>().since_last_look();
            // Ask the backend last: it is the only step that can take a while.
            if is_due(true, since) && switched_on(&app).await {
                look_now(&app, true).await;
            }
        }
    });
}

/// Whether the user allows the daily look. An unreadable setting counts as "no".
async fn switched_on(app: &AppHandle) -> bool {
    let Ok(connection) = app.state::<Backend>().connection().await else {
        return false;
    };
    let Some(answer) = connect::get(&connection, "/api/v1/settings", SETTINGS_WITHIN).await else {
        return false;
    };
    answer.status == 200
        && serde_json::from_slice::<Settings>(&answer.body).is_ok_and(|s| s.check_updates)
}

/// Looks for a newer version now. With `announce` the user gets a notification the first time
/// a version is found. Does nothing when a look or an install is already running.
pub(crate) async fn look_now(app: &AppHandle, announce: bool) -> UpdateStatus {
    let updates = app.state::<Updates>();
    if !updates.begin_look() {
        return updates.status();
    }
    let (outcome, newer) = look(app).await;
    if let Some(version) = updates.finish_look(outcome, newer, announce) {
        let shown = app
            .notification()
            .builder()
            .title(format!("SpiderRed {version} is ready"))
            .body("Open SpiderRed, go to Settings and press Install. Nothing changes until you do.")
            .show();
        if let Err(error) = shown {
            tracing::warn!(%error, "could not show a notification about the new version");
        }
    }
    updates.status()
}

/// Asks the update server. The address holds no version and no identifier.
async fn look(app: &AppHandle) -> (Outcome, Option<Update>) {
    let updater = match build_updater(app) {
        Ok(updater) => updater,
        Err(error) => {
            tracing::warn!(%error, "could not prepare the look for a new version");
            return (Outcome::Failed, None);
        }
    };
    match updater.check().await {
        Ok(None) => {
            tracing::info!("no newer version of SpiderRed exists");
            (Outcome::Nothing, None)
        }
        Ok(Some(update)) => {
            let url = &update.download_url;
            if !download_is_allowed(url.scheme(), url.host_str(), url.path()) {
                tracing::warn!("the new version points outside SpiderRed's releases; ignored");
                return (Outcome::Failed, None);
            }
            tracing::info!(version = %update.version, "a newer version of SpiderRed exists");
            let outcome = Outcome::Newer {
                version: update.version.clone(),
                notes: update.body.clone().unwrap_or_default(),
            };
            (outcome, Some(update))
        }
        Err(error) => {
            tracing::warn!(%error, "could not look for a new version");
            (Outcome::Failed, None)
        }
    }
}

fn build_updater(app: &AppHandle) -> tauri_plugin_updater::Result<Updater> {
    let mut builder = app.updater_builder().timeout(REQUEST_WITHIN);
    if cfg!(debug_assertions)
        && let Ok(address) = std::env::var(DEBUG_ENDPOINT_VARIABLE)
    {
        if let Ok(url) = address.parse() {
            builder = builder.endpoints(vec![url])?;
        } else {
            tracing::warn!("{DEBUG_ENDPOINT_VARIABLE} is not an address; ignored");
        }
    }
    builder.build()
}

/// Downloads the installer, checks its signature and starts it. On Windows the app closes once
/// the installer is running, so on success this normally never returns.
pub(crate) async fn install_now(app: &AppHandle) -> UpdateStatus {
    let updates = app.state::<Updates>();
    let Some(update) = updates.begin_install() else {
        return updates.status();
    };
    match update.download_and_install(|_, _| {}, || {}).await {
        Ok(()) => tracing::info!("the installer of the new version was started"),
        Err(error) => {
            tracing::warn!(%error, "could not install the new version");
            updates.fail_install();
        }
    }
    updates.status()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn newer(version: &str) -> Outcome {
        Outcome::Newer {
            version: version.to_owned(),
            notes: String::new(),
        }
    }

    fn phase(updates: &Updates) -> UpdatePhase {
        updates.status().phase
    }

    #[test]
    fn looks_only_when_allowed_and_a_day_has_passed() {
        let day = LOOK_EVERY;
        assert!(is_due(true, None));
        assert!(is_due(true, Some(day)));
        assert!(!is_due(true, Some(Duration::from_hours(23))));
        assert!(!is_due(false, None));
        assert!(!is_due(false, Some(day * 3)));
    }

    #[test]
    fn fetches_installers_only_from_this_projects_releases() {
        let path = "/JakubTuta/SpiderRed/releases/download/v0.2.0/setup.exe";
        assert!(download_is_allowed("https", Some("github.com"), path));
        assert!(!download_is_allowed("http", Some("github.com"), path));
        assert!(!download_is_allowed("https", Some("evil.example"), path));
        assert!(!download_is_allowed(
            "https",
            Some("github.com"),
            "/other/repo/setup.exe"
        ));
        assert!(!download_is_allowed("https", None, path));
        assert!(!download_is_allowed(
            "https",
            Some("github.com.evil.example"),
            path
        ));
    }

    #[test]
    fn allows_a_server_on_this_pc_only_in_a_debug_build() {
        assert_eq!(
            download_is_allowed("http", Some("127.0.0.1"), "/setup.exe"),
            cfg!(debug_assertions)
        );
    }

    #[test]
    fn starts_with_nothing_looked_up() {
        let updates = Updates::default();
        assert_eq!(phase(&updates), UpdatePhase::NotChecked);
        assert_eq!(updates.status().current_version, env!("CARGO_PKG_VERSION"));
        assert!(updates.since_last_look().is_none());
    }

    #[test]
    fn does_not_start_a_second_look_while_one_runs() {
        let updates = Updates::default();
        assert!(updates.begin_look());
        assert_eq!(phase(&updates), UpdatePhase::Checking);
        assert!(!updates.begin_look());
    }

    #[test]
    fn says_up_to_date_when_nothing_newer_exists() {
        let updates = Updates::default();
        updates.begin_look();
        assert_eq!(updates.finish_look(Outcome::Nothing, None, true), None);
        assert!(matches!(phase(&updates), UpdatePhase::UpToDate { .. }));
        assert!(updates.since_last_look().is_some());
        assert!(updates.begin_look(), "a new look may start afterwards");
    }

    #[test]
    fn says_failed_in_plain_words_when_a_look_does_not_work() {
        let updates = Updates::default();
        updates.begin_look();
        updates.finish_look(Outcome::Failed, None, true);
        assert_eq!(
            phase(&updates),
            UpdatePhase::Failed {
                message: LOOK_FAILED.to_owned()
            }
        );
        assert!(
            updates.since_last_look().is_some(),
            "a failure also waits a day"
        );
    }

    #[test]
    fn tells_the_user_about_a_version_once() {
        let updates = Updates::default();
        updates.begin_look();
        assert_eq!(
            updates.finish_look(newer("0.2.0"), None, true),
            Some("0.2.0".to_owned())
        );
        updates.begin_look();
        assert_eq!(updates.finish_look(newer("0.2.0"), None, true), None);
        updates.begin_look();
        assert_eq!(
            updates.finish_look(newer("0.3.0"), None, true),
            Some("0.3.0".to_owned()),
            "a still newer version is news again"
        );
    }

    #[test]
    fn stays_quiet_when_the_user_asked_for_the_look_themselves() {
        let updates = Updates::default();
        updates.begin_look();
        assert_eq!(updates.finish_look(newer("0.2.0"), None, false), None);
        assert!(matches!(phase(&updates), UpdatePhase::Available { .. }));
    }

    #[test]
    fn installs_nothing_when_no_installer_is_waiting() {
        let updates = Updates::default();
        assert!(updates.begin_install().is_none());
        assert_eq!(phase(&updates), UpdatePhase::NotChecked);
        // A version was found, but its installer is not held (it could not be kept).
        updates.begin_look();
        updates.finish_look(newer("0.2.0"), None, false);
        assert!(updates.begin_install().is_none());
        assert!(matches!(phase(&updates), UpdatePhase::Available { .. }));
    }

    #[test]
    fn says_so_when_an_install_did_not_work() {
        let updates = Updates::default();
        updates.fail_install();
        assert_eq!(
            phase(&updates),
            UpdatePhase::Failed {
                message: INSTALL_FAILED.to_owned()
            }
        );
    }
}
