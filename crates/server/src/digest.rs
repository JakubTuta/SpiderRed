//! Sends the weekly summary notification (ADR-026).
//!
//! The summary is the "Your week" card in words, as a short Windows notification. It is off
//! until the user turns it on. When it is on, it is sent at most once for each week, which
//! starts on Monday at midnight on this PC. A notification at night, one that nobody sees and
//! one that comes twice are all worse than none, so it waits until
//!
//! - it is between 09:00 and 21:00 on this PC,
//! - the desktop app is running (it asked for alerts in the last few seconds), and
//! - the week has not been done yet.
//!
//! "Done" is saved before the notification is queued, so a restart cannot repeat it. A week
//! that SpiderRed watched for less than a day is marked done without saying anything. Turning
//! the setting on marks the current week done, so it starts with the next one.

use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use spiderred_core::alerts::ToastText;
use spiderred_core::api::Settings;
use spiderred_core::history::week_start;
use spiderred_core::insights::digest_text;
use spiderred_core::live::LiveState;
use spiderred_store::{Store, StoreError};
use tokio::sync::watch;
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::alert_log::AlertLog;
use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::report::gather;
use crate::zone::Zone;

/// The summary is sent from this hour of the day on this PC (included).
const FIRST_HOUR: i8 = 9;

/// The summary is not sent from this hour on (excluded).
const LAST_HOUR: i8 = 21;

/// The desktop app counts as running when it asked for alerts this recently. It asks every few
/// seconds.
const DESKTOP_WITHIN: Duration = Duration::from_secs(10);

/// What a look at the week found.
enum Due {
    /// The week is done already.
    No,
    /// The week is marked done now. Say this.
    Say(ToastText),
    /// The week is marked done now. SpiderRed watched too little of it to say anything true.
    Nothing,
}

/// Sends the weekly summary when it is time.
pub(crate) struct DigestSender {
    store: Arc<Store>,
    settings: watch::Receiver<Settings>,
    live: watch::Receiver<Arc<LiveState>>,
    log: AlertLog,
    every: Duration,
    clock: Clock,
    time_zone: Zone,
}

impl DigestSender {
    pub(crate) fn new(
        store: Arc<Store>,
        settings: watch::Receiver<Settings>,
        live: watch::Receiver<Arc<LiveState>>,
        log: AlertLog,
        config: &ServerConfig,
    ) -> Self {
        Self {
            store,
            settings,
            live,
            log,
            every: config.digest_check_interval,
            clock: config.clock.clone(),
            time_zone: config.time_zone.clone(),
        }
    }

    /// Looks at the clock now and then, until `shutdown`.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = interval(self.every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => {
                    self.send_once().await;
                }
            }
        }
        tracing::debug!("weekly summary sender stopped");
    }

    /// Sends the summary if everything allows it. A failure is logged and tried again at the
    /// next check (fail open: it never stops anything else).
    pub(crate) async fn send_once(&mut self) {
        if !self.settings.borrow().weekly_digest {
            return;
        }
        let now = self.clock.now();
        let hour = now.to_zoned(self.time_zone.get()).hour();
        if !(FIRST_HOUR..LAST_HOUR).contains(&hour) || !self.log.read_within(DESKTOP_WITHIN) {
            return;
        }

        let store = Arc::clone(&self.store);
        let live = self.live.borrow().clone();
        let settings = *self.settings.borrow();
        let zone = self.time_zone.get();
        let due =
            tokio::task::spawn_blocking(move || prepare(&store, &live, settings, now, &zone)).await;
        match due {
            Ok(Ok(Due::Say(text))) => {
                tracing::info!("sending the weekly summary");
                self.log.push(text.title, text.body);
            }
            Ok(Ok(Due::Nothing)) => {
                tracing::info!("the week was watched too little for a weekly summary");
            }
            Ok(Ok(Due::No)) => {}
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not prepare the weekly summary; will try again");
            }
            Err(error) => tracing::warn!(%error, "weekly summary task failed; will try again"),
        }
    }
}

/// Decides, off the async runtime, whether the week is due, builds the words and marks the week
/// done. The marker is saved here, before the caller queues anything.
fn prepare(
    store: &Store,
    live: &LiveState,
    settings: Settings,
    now: jiff::Timestamp,
    zone: &TimeZone,
) -> Result<Due, StoreError> {
    let week = week_start(now, zone);
    if store.digest_week()?.is_some_and(|done| done >= week) {
        return Ok(Due::No);
    }
    let report = gather(store, live, settings, now, zone)?;
    let text = digest_text(&report.week);
    store.set_digest_week(week)?;
    Ok(text.map_or(Due::Nothing, Due::Say))
}
