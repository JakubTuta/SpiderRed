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
