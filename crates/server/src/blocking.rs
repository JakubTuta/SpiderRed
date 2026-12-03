//! Blocking (ADR-030): which rules apply now, the pause and the crash-loop guard.
//!
//! The rules and the pause live in the database. One task, the [`Blocker`], looks at them every
//! few seconds and when it is woken, and makes the world match: it ends a pause that has run
//! out, and keeps the program blocks of Windows (ADR-031) and the name filter (ADR-032) in step
//! with the rules that apply. Whatever goes wrong here, nothing stays blocked by accident:
//! a stopped service drops every block, and a block that cannot be set is reported and tried
//! again.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use spiderred_core::api::{BackendMode, PauseReason};
use spiderred_core::control::desired::{DesiredPrograms, desired_programs};
use spiderred_core::control::known_paths::KnownPaths;
use spiderred_core::control::{changes, guard};
use spiderred_core::live::Resource;
use spiderred_core::net_source::{NetSource, ProgramBlockStatus};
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

/// How long to wait before setting the blocks again after Windows did not take them.
const RETRY_AFTER: SignedDuration = SignedDuration::from_secs(60);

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
    source: Arc<dyn NetSource>,
    store: Arc<Store>,
    events: broadcast::Sender<Resource>,
    alerts: AlertLog,
    clock: Clock,
    mode: BackendMode,
    interval: Duration,
    time_zone: TimeZone,
    wake: Arc<Notify>,
    health: watch::Sender<Health>,
    /// The program files that were seen, by program name.
    known: KnownPaths,
    /// The files that were last asked to be blocked, and that Windows took.
    applied: Vec<String>,
    taken: HashSet<String>,
    /// The last attempt to set the blocks did not work. It is repeated at `retry_at`.
    failed: bool,
    retry_at: Option<Timestamp>,
}

impl Blocker {
    pub(crate) fn new(
        source: Arc<dyn NetSource>,
        store: Arc<Store>,
        events: broadcast::Sender<Resource>,
        alerts: AlertLog,
        config: &ServerConfig,
    ) -> (Self, BlockingHandle) {
        let wake = Arc::new(Notify::new());
        let (health, health_rx) = watch::channel(Health::default());
        let blocker = Self {
            source,
            store,
            events,
            alerts,
            clock: config.clock.clone(),
            mode: config.mode,
            interval: config.blocking_interval,
            time_zone: config.time_zone.clone(),
            wake: Arc::clone(&wake),
            health,
            known: KnownPaths::new(),
            applied: Vec::new(),
            taken: HashSet::new(),
            failed: false,
            retry_at: None,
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
            let paths = store.program_paths()?;
            Ok((starts, counts, paused, paths))
        })
        .await;
        let (starts, counts, paused, paths) = match marked {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "could not mark the start; the crash guard is off this time");
                return;
            }
        };
        for (name, path) in &paths {
            self.known.record(name, path);
        }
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
        self.learn_paths().await;
        self.apply().await;
    }

    /// Takes the program files that were seen since the last look, and keeps the new ones.
    async fn learn_paths(&mut self) {
        let source = Arc::clone(&self.source);
        let seen = match tokio::task::spawn_blocking(move || source.program_paths()).await {
            Ok(Ok(seen)) => seen,
            Ok(Err(error)) => {
                tracing::debug!(%error, "could not read the program files");
                return;
            }
            Err(error) => {
                tracing::warn!(%error, "the task that reads program files failed");
                return;
            }
        };
        let fresh: Vec<(String, String)> = seen
            .into_iter()
            .filter(|seen| self.known.record(&seen.name, &seen.path))
            .map(|seen| (seen.name, seen.path))
            .collect();
        if fresh.is_empty() {
            return;
        }
        let now = self.clock.now();
        if let Err(error) = with_store(&self.store, move |store| {
            store.add_program_paths(&fresh, now)
        })
        .await
        {
            tracing::warn!(%error, "could not save program files");
        }
    }

    /// Makes the program blocks of Windows match the rules that apply now (ADR-031). Nothing is
    /// blocked while blocking is paused.
    async fn apply(&mut self) {
        let now = self.clock.now();
        let loaded = with_store(&self.store, |store| {
            Ok((store.list_rules()?, store.pause_state()?))
        })
        .await;
        let (rules, pause) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                tracing::warn!(%error, "could not read the rules; blocks stay as they are");
                return;
            }
        };
        let desired = if effective_pause(pause, now).is_some() {
            DesiredPrograms::default()
        } else {
            desired_programs(&rules, now, &self.time_zone, &self.known)
        };
        let waiting = self.failed && self.retry_at.is_some_and(|at| now < at);
        if waiting || (desired.paths == self.applied && !self.failed) {
            self.publish_health(&desired);
            return;
        }
        let source = Arc::clone(&self.source);
        let paths = desired.paths.clone();
        let result = tokio::task::spawn_blocking(move || source.set_program_blocks(&paths)).await;
        match result {
            Ok(Ok(report)) => {
                self.taken = report
                    .outcomes
                    .iter()
                    .filter(|outcome| outcome.status == ProgramBlockStatus::Applied)
                    .map(|outcome| outcome.path.clone())
                    .collect();
                self.applied.clone_from(&desired.paths);
                self.failed = report.failed() > 0;
                if self.failed {
                    tracing::warn!(
                        failed = report.failed(),
                        "Windows did not take every program block; trying again"
                    );
                }
            }
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not set the program blocks; trying again");
                self.failed = true;
            }
            Err(error) => {
                tracing::warn!(%error, "the task that sets program blocks failed");
                self.failed = true;
            }
        }
        self.retry_at = self
            .failed
            .then(|| now.checked_add(RETRY_AFTER).unwrap_or(Timestamp::MAX));
        self.publish_health(&desired);
    }

    /// Tells the status route how blocking is doing.
    fn publish_health(&self, desired: &DesiredPrograms) {
        let blocked_programs = desired
            .blocked
            .iter()
            .filter(|program| {
                self.known
                    .paths_for(program)
                    .iter()
                    .any(|path| self.taken.contains(path) && desired.paths.contains(path))
            })
            .count();
        self.publish(Health {
            not_working: self.failed,
            blocked_programs: u32::try_from(blocked_programs).unwrap_or(u32::MAX),
        });
    }

    /// Tells the status route how blocking is doing, and nobody else when nothing changed.
    fn publish(&self, health: Health) {
        let changed = self.health.send_if_modified(|current| {
            let changed = *current != health;
            *current = health;
            changed
        });
        if changed {
            let _ = self.events.send(Resource::Blocking);
        }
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

    /// The service is stopping: lets go of every block and marks a clean stop. Windows drops
    /// the blocks by itself when the service's session ends, so this only makes it prompt.
    async fn finish(&mut self) {
        if self.mode != BackendMode::Service {
            return;
        }
        if !self.applied.is_empty() || self.failed {
            let source = Arc::clone(&self.source);
            if let Ok(Err(error)) =
                tokio::task::spawn_blocking(move || source.set_program_blocks(&[])).await
            {
                tracing::warn!(%error, "could not lift the program blocks at the end");
            }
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
