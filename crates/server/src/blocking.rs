//! Blocking (ADR-030): which rules apply now, the pause and the crash-loop guard.
//!
//! The rules and the pause live in the database. One task, the [`Blocker`], looks at them every
//! few seconds and when it is woken, and makes the world match: it ends a pause that has run
//! out, and keeps the program blocks of Windows (ADR-031) and the name filter (ADR-032) in step
//! with the rules that apply. Whatever goes wrong here, nothing stays blocked by accident:
//! a stopped service drops every block, and a block that cannot be set is reported and tried
//! again.

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use spiderred_core::api::{BackendMode, PauseReason};
use spiderred_core::control::{changes, guard};
use spiderred_core::live::Resource;
use spiderred_core::net_source::NetSource;
use spiderred_store::{PauseState, Store, StoreError};
use tokio::sync::{Notify, broadcast, watch};
use tokio_util::sync::CancellationToken;

use crate::alert_log::AlertLog;
use crate::clock::Clock;
use crate::config::ServerConfig;

/// What the Blocker found out about how well blocking works. Published for the status route.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Health {
    /// Windows did not take the blocks that were asked for. Nothing is blocked, and the Blocker
    /// tries again.
    pub not_working: bool,
    /// How many programs are blocked right now.
    pub blocked_programs: u32,
}

/// What the routes need from the Blocker: how it is doing, and a way to wake it.
#[derive(Clone)]
pub(crate) struct BlockingHandle {
    /// How blocking is doing.
    pub health: watch::Receiver<Health>,
    /// Wakes the Blocker, after a rule or the pause changed.
    pub wake: Arc<Notify>,
}

/// Looks at the rules and the pause, and keeps what is blocked in step with them.
pub(crate) struct Blocker {
    store: Arc<Store>,
    events: broadcast::Sender<Resource>,
    alerts: AlertLog,
    clock: Clock,
    mode: BackendMode,
    interval: Duration,
    wake: Arc<Notify>,
    health: watch::Sender<Health>,
}

impl Blocker {
    pub(crate) fn new(
        _source: Arc<dyn NetSource>,
        store: Arc<Store>,
        events: broadcast::Sender<Resource>,
        alerts: AlertLog,
        config: &ServerConfig,
    ) -> (Self, BlockingHandle) {
        let wake = Arc::new(Notify::new());
        let (health, health_rx) = watch::channel(Health::default());
        let blocker = Self {
            store,
            events,
            alerts,
            clock: config.clock.clone(),
            mode: config.mode,
            interval: config.blocking_interval,
            wake: Arc::clone(&wake),
            health,
        };
        (
            blocker,
            BlockingHandle {
                health: health_rx,
                wake,
            },
        )
    }

    /// Makes the Blocker and marks the start (see [`Blocker::start`]).
    pub(crate) async fn launch(
        source: Arc<dyn NetSource>,
        store: Arc<Store>,
        events: broadcast::Sender<Resource>,
        alerts: AlertLog,
        config: &ServerConfig,
    ) -> (Self, BlockingHandle) {
        let (mut blocker, handle) = Self::new(source, store, events, alerts, config);
        blocker.start().await;
        (blocker, handle)
    }

    /// Marks that the service is running, and starts with blocking paused when the last runs
    /// ended without warning twice in a short time (the crash-loop guard).
    pub(crate) async fn start(&mut self) {
        if self.mode != BackendMode::Service {
            return;
        }
        let now = self.clock.now();
        let marked = with_store(&self.store, move |store| {
            let starts = store.begin_run(now)?;
            let counts = store.rule_counts()?;
            let paused = store.pause_state()?.is_some();
            Ok((starts, counts, paused))
        })
        .await;
        let (starts, counts, paused) = match marked {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "could not mark the start; the crash guard is off this time");
                return;
            }
        };
        if paused || counts.total == 0 || !guard::tripped(&starts, now) {
            return;
        }
        let paused = with_store(&self.store, move |store| {
            store.set_pause(Some(PauseState {
                until: None,
                reason: PauseReason::Crashes,
            }))?;
            store.record_change(now, changes::paused_after_crashes())
        })
        .await;
        match paused {
            Ok(_) => {
                tracing::warn!("the service stopped without warning twice; blocking starts paused");
                self.alerts.push(
                    "Blocking is paused".to_owned(),
                    "SpiderRed stopped without warning twice in a short time, so blocking \
                     started paused. You can switch it on again on the Blocking page."
                        .to_owned(),
                );
                let _ = self.events.send(Resource::Blocking);
            }
            Err(error) => tracing::warn!(%error, "could not pause blocking after crashes"),
        }
    }

    /// Runs until `shutdown`, then lets go of everything that was blocked and marks a clean
    /// stop.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = tokio::time::interval(self.interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => self.tick().await,
                () = self.wake.notified() => self.tick().await,
            }
        }
        self.finish().await;
    }

    /// Looks at the rules and the pause once. For tests: the real server does this in the
    /// background.
    pub(crate) async fn tick(&mut self) {
        if self.mode != BackendMode::Service {
            return;
        }
        self.end_expired_pause().await;
        // Nothing is applied yet: no program is blocked.
        self.publish(Health::default());
    }

    /// Tells the status route how blocking is doing, and nobody else when nothing changed.
    fn publish(&self, health: Health) {
        self.health.send_if_modified(|current| {
            let changed = *current != health;
            *current = health;
            changed
        });
    }

    /// Ends a pause whose time has run out.
    async fn end_expired_pause(&mut self) {
        let now = self.clock.now();
        let ended = with_store(&self.store, move |store| match store.pause_state()? {
            Some(pause) if pause.until.is_some_and(|until| until <= now) => {
                store.set_pause(None)?;
                store.record_change(now, changes::resumed())?;
                Ok(true)
            }
            _ => Ok(false),
        })
        .await;
        match ended {
            Ok(true) => {
                let _ = self.events.send(Resource::Blocking);
            }
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "could not end a pause that ran out"),
        }
    }

    /// The service is stopping: marks a clean stop. Blocks are dropped by Windows itself when
    /// the service's session ends.
    async fn finish(&mut self) {
        if self.mode != BackendMode::Service {
            return;
        }
        if let Err(error) = with_store(&self.store, Store::end_run).await {
            tracing::warn!(%error, "could not mark a clean stop");
        }
    }
}

/// Whether blocking is paused at `now`. A pause whose time has run out is no pause.
pub(crate) fn effective_pause(pause: Option<PauseState>, now: Timestamp) -> Option<PauseState> {
    pause.filter(|pause| pause.until.is_none_or(|until| until > now))
}

/// Runs a database call away from the async runtime (CLAUDE.md section 5).
pub(crate) async fn with_store<T: Send + 'static>(
    store: &Arc<Store>,
    call: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
) -> Result<T, StoreError> {
    let store = Arc::clone(store);
    match tokio::task::spawn_blocking(move || call(&store)).await {
        Ok(result) => result,
        Err(error) => {
            tracing::error!(%error, "a database task failed");
            Err(StoreError::Corrupt("a database task failed".to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn a_pause_without_an_end_lasts() {
        let pause = PauseState {
            until: None,
            reason: PauseReason::User,
        };
        assert_eq!(
            effective_pause(Some(pause), at("2030-01-01T00:00:00Z")),
            Some(pause)
        );
    }

    #[test]
    fn a_pause_ends_at_its_time() {
        let pause = PauseState {
            until: Some(at("2026-12-03T11:00:00Z")),
            reason: PauseReason::User,
        };
        assert_eq!(
            effective_pause(Some(pause), at("2026-12-03T10:59:59Z")),
            Some(pause)
        );
        assert_eq!(
            effective_pause(Some(pause), at("2026-12-03T11:00:00Z")),
            None
        );
        assert_eq!(effective_pause(None, at("2026-12-03T11:00:00Z")), None);
    }
}
