//! Keeps the history within its limits (ADR-022): deletes what is older than the user wants to
//! keep and, if the database is still too big, the oldest day of history, again and again. It
//! also forgets the addresses of devices that were not seen for a week.
//!
//! Runs once at the start, then every hour, and right away when the user changes how long
//! history is kept.

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use spiderred_core::api::Settings;
use spiderred_core::history::cutoffs;
use spiderred_core::live::Resource;
use spiderred_store::{Store, StoreError};
use tokio::sync::{broadcast, watch};
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::zone::Zone;

/// Deletes old history on a timer.
pub(crate) struct HistoryKeeper {
    store: Arc<Store>,
    settings: watch::Receiver<Settings>,
    events: broadcast::Sender<Resource>,
    every: Duration,
    max_bytes: u64,
    clock: Clock,
    time_zone: Zone,
}

impl HistoryKeeper {
    pub(crate) fn new(
        store: Arc<Store>,
        settings: watch::Receiver<Settings>,
        events: broadcast::Sender<Resource>,
        config: &ServerConfig,
    ) -> Self {
        Self {
            store,
            settings,
            events,
            every: config.history_maintenance_interval,
            max_bytes: config.history_max_bytes,
            clock: config.clock.clone(),
            time_zone: config.time_zone.clone(),
        }
    }

    /// Cleans up now, then on every tick and whenever the choice of days changes, until
    /// `shutdown` is cancelled.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = interval(self.every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        // The first tick of an interval fires at once: that is the cleanup at the start.
        let mut days = self.settings.borrow().history_days;
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => self.maintain_once().await,
                changed = self.settings.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let now = self.settings.borrow_and_update().history_days;
                    if now != days {
                        days = now;
                        self.maintain_once().await;
                    }
                }
            }
        }
        tracing::debug!("history keeper stopped");
    }

    /// Deletes history older than the user keeps it, then trims it to the size cap. Tells the
    /// UI when something went. A failure is logged and tried again next time (fail open).
    pub(crate) async fn maintain_once(&mut self) {
        let days = self.settings.borrow().history_days;
        let cut = cutoffs(self.clock.now(), days, &self.time_zone.get());
        let store = Arc::clone(&self.store);
        let max_bytes = self.max_bytes;
        let done = tokio::task::spawn_blocking(move || -> Result<(usize, u64, u64), StoreError> {
            let before = store.used_bytes()?;
            let deleted = store.prune_history(&cut)?;
            store.trim_history(max_bytes)?;
            let addresses = store.forget_old_addresses(Timestamp::now())?;
            if addresses > 0 {
                tracing::debug!(addresses, "forgot old device addresses");
            }
            Ok((deleted, before, store.used_bytes()?))
        })
        .await;
        match done {
            Ok(Ok((deleted, before, after))) => {
                if deleted > 0 || after < before {
                    tracing::info!(rows = deleted, "deleted old history");
                    // Nobody watching is normal.
                    let _ = self.events.send(Resource::History);
                } else {
                    tracing::debug!("no old history to delete");
                }
            }
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not clean up the history; will try again");
            }
            Err(error) => tracing::warn!(%error, "history cleanup task failed; will try again"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jiff::tz::TimeZone;
    use spiderred_core::api::HistoryResolution;
    use spiderred_core::history::HistoryBuffer;

    use super::*;
    use crate::auth::ApiToken;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const NOW: &str = "2026-12-20T12:00:00Z";

    fn day_rows(store: &Store) -> usize {
        store
            .usage_rows(HistoryResolution::Day, 0, i64::MAX)
            .unwrap()
            .len()
    }

    #[tokio::test]
    async fn cleans_up_at_once_when_the_days_to_keep_change() {
        let now: Timestamp = NOW.parse().unwrap();
        let store = Arc::new(Store::open_in_memory().unwrap());
        let mut buffer = HistoryBuffer::new();
        buffer.add_watch(
            now.checked_sub(jiff::SignedDuration::from_hours(20 * 24))
                .unwrap(),
            Duration::from_secs(60),
        );
        store.record_history(&buffer.drain(&TimeZone::UTC)).unwrap();
        assert_eq!(day_rows(&store), 1, "twenty days old, the default keeps 30");

        let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
        config.clock = Clock::from_fn(move || now);
        config.time_zone = TimeZone::UTC.into();
        // An hour is far away: only the start and the change of days can clean up in this test.
        config.history_maintenance_interval = Duration::from_hours(1);
        let (settings, watched) = watch::channel(Settings::default());
        let (events, mut heard) = broadcast::channel(8);
        let keeper = HistoryKeeper::new(Arc::clone(&store), watched, events, &config);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(keeper.run(shutdown.clone()));

        // The cleanup at the start removes the minute rows of that old reading and says so.
        let started = tokio::time::timeout(Duration::from_secs(2), heard.recv()).await;
        assert!(matches!(started, Ok(Ok(Resource::History))), "{started:?}");
        assert_eq!(day_rows(&store), 1, "the default keeps 30 days");

        settings.send_modify(|settings| settings.history_days = 7);
        for _ in 0..200 {
            if day_rows(&store) == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            day_rows(&store),
            0,
            "twenty days is more than the week kept now"
        );
        let told = tokio::time::timeout(Duration::from_secs(2), heard.recv()).await;
        assert!(matches!(told, Ok(Ok(Resource::History))), "{told:?}");

        shutdown.cancel();
        task.await.unwrap();
    }
}
