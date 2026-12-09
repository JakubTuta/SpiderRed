//! Blocking (ADR-030): which rules apply now, the pause and the crash-loop guard.
//!
//! The rules and the pause live in the database. One task, the [`Blocker`], looks at them every
//! few seconds and when it is woken, and makes the world match: it ends a pause that has run
//! out, and keeps the program blocks of Windows (ADR-031) and the name filter (ADR-032) in step
//! with the rules that apply. Whatever goes wrong here, nothing stays blocked by accident:
//! a stopped service drops every block, and a block that cannot be set is reported and tried
//! again.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use spiderred_core::api::{BackendMode, PauseReason, Rule};
use spiderred_core::blocklists;
use spiderred_core::control::desired::{DesiredPrograms, desired_programs};
use spiderred_core::control::known_paths::KnownPaths;
use spiderred_core::control::{changes, guard};
use spiderred_core::devices::clients_by_address;
use spiderred_core::filter::{DnsFilter, Hit, NameList, NameSet, name_rules};
use spiderred_core::live::{LiveState, Resource};
use spiderred_core::net_source::{NetSource, ProgramBlockStatus};
use spiderred_store::{BlockListRow, PauseState, Store, StoreError};
use tokio::sync::{Notify, broadcast, watch};
use tokio_util::sync::CancellationToken;

use crate::alert_log::AlertLog;
use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::name_filter::FilterPublisher;
use crate::zone::Zone;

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

/// How often what the name filter did is written to the database.
const HITS_EVERY: SignedDuration = SignedDuration::from_secs(60);

/// What the routes need from the Blocker: how it is doing, and a way to wake it.
#[derive(Clone)]
pub(crate) struct BlockingHandle {
    /// How blocking is doing.
    pub health: watch::Receiver<Health>,
    /// Wakes the Blocker, after a rule or the pause changed.
    pub wake: Arc<Notify>,
}

/// A block list that was read from its file and is ready to be asked (ADR-033).
struct LoadedList {
    /// When the copy arrived. The list is read again when this changes.
    updated_ms: i64,
    blocked: Arc<NameSet>,
    exceptions: Arc<NameSet>,
}

/// What the Blocker reads from the database each look.
#[derive(Clone)]
struct StoreRead {
    rules: Vec<Rule>,
    pause: Option<PauseState>,
    lists: Vec<BlockListRow>,
}

/// What the Blocker reads and writes besides the database and Windows.
pub(crate) struct Links {
    /// The devices, to tell which device an address belongs to.
    pub live: watch::Receiver<Arc<LiveState>>,
    /// Where the name filter is put.
    pub filter: FilterPublisher,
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
    time_zone: Zone,
    wake: Arc<Notify>,
    health: watch::Sender<Health>,
    /// The devices, to tell which device an address belongs to.
    live: watch::Receiver<Arc<LiveState>>,
    /// Where the name filter is put for the name server to use (ADR-032).
    filter: FilterPublisher,
    /// When what the filter did was last written to the database.
    hits_saved_at: Option<Timestamp>,
    /// The block lists that are switched on and were read, by id.
    lists: HashMap<String, LoadedList>,
    /// The copy of a list, by its time, that could not be read, and when it is tried again.
    unreadable: HashMap<String, (i64, Timestamp)>,
    /// What the database said last time. When it cannot be read, rules and the pause go on
    /// following the clock: a timer or a schedule still ends.
    last_read: Option<StoreRead>,
    /// The last read of the database failed, so that the log says so once, not every look.
    store_failing: bool,
    /// The program files that were seen, by program name.
    known: KnownPaths,
    /// The files that were last asked to be blocked, and that Windows took.
    applied: Vec<String>,
    taken: HashSet<String>,
    /// The last attempt to set the blocks did not work. It is repeated at `retry_at`.
    failed: bool,
    /// Windows said a file it was asked to block does not exist. The file may come back, for
    /// example when the program is updated, so it is asked again at `retry_at`.
    missing: bool,
    retry_at: Option<Timestamp>,
}

impl Blocker {
    pub(crate) fn new(
        source: Arc<dyn NetSource>,
        store: Arc<Store>,
        events: broadcast::Sender<Resource>,
        alerts: AlertLog,
        links: Links,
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
            live: links.live,
            filter: links.filter,
            hits_saved_at: None,
            lists: HashMap::new(),
            unreadable: HashMap::new(),
            last_read: None,
            store_failing: false,
            known: KnownPaths::new(),
            applied: Vec::new(),
            taken: HashSet::new(),
            failed: false,
            missing: false,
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
        links: Links,
        config: &ServerConfig,
    ) -> (Self, BlockingHandle) {
        let (mut blocker, handle) = Self::new(source, store, events, alerts, links, config);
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
        self.save_hits(false).await;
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
            Ok(StoreRead {
                rules: store.list_rules()?,
                pause: store.pause_state()?,
                lists: store.block_lists()?,
            })
        })
        .await;
        let StoreRead {
            rules,
            pause,
            lists,
        } = match loaded {
            Ok(read) => {
                if self.store_failing {
                    tracing::info!("the rules can be read again");
                    self.store_failing = false;
                }
                self.last_read = Some(read.clone());
                read
            }
            Err(error) => {
                if !self.store_failing {
                    tracing::warn!(%error, "could not read the rules; going on with what was read last");
                    self.store_failing = true;
                }
                let Some(read) = self.last_read.clone() else {
                    return;
                };
                read
            }
        };
        let paused = effective_pause(pause, now).is_some();
        self.load_lists(&lists, now).await;
        let lists = if paused {
            Vec::new()
        } else {
            self.name_lists(&lists)
        };
        self.apply_filter(&rules, lists, paused, now);
        let desired = if paused {
            DesiredPrograms::default()
        } else {
            desired_programs(&rules, now, &self.time_zone.get(), &self.known)
        };
        let unchanged = desired.paths == self.applied;
        // A failure waits whatever the rules say. A missing file waits only while nothing else
        // changed: a new rule must not wait for a file that is gone.
        let waiting = (self.failed || (self.missing && unchanged))
            && self.retry_at.is_some_and(|at| now < at);
        if waiting || (unchanged && !self.failed && !self.missing) {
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
                self.missing = report.missing() > 0;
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
        self.retry_at = (self.failed || self.missing)
            .then(|| now.checked_add(RETRY_AFTER).unwrap_or(Timestamp::MAX));
        self.publish_health(&desired);
    }

    /// Puts the name filter that the rules ask for in place of the old one, when it differs.
    /// Nothing is filtered while blocking is paused (ADR-032).
    fn apply_filter(&self, rules: &[Rule], lists: Vec<NameList>, paused: bool, now: Timestamp) {
        let filter = if paused {
            DnsFilter::default()
        } else {
            let devices = Arc::clone(&self.live.borrow());
            DnsFilter::new(
                clients_by_address(&devices.devices),
                name_rules(rules, now, &self.time_zone.get()),
                lists,
            )
        };
        self.filter.publish(filter);
    }

    /// Reads the copies of the lists that are switched on and forgets the others. A copy is read
    /// again only when a new one came. One that cannot be read is left out and tried again after
    /// a minute, so the old one keeps working meanwhile.
    async fn load_lists(&mut self, rows: &[BlockListRow], now: Timestamp) {
        let on = |id: &str| rows.iter().any(|row| row.enabled && row.id == id);
        self.lists.retain(|id, _| on(id));
        self.unreadable.retain(|id, _| on(id));
        for row in rows.iter().filter(|row| row.enabled) {
            let Some(updated) = row.updated else {
                self.lists.remove(&row.id);
                continue;
            };
            let updated_ms = updated.as_millisecond();
            let current = self
                .lists
                .get(&row.id)
                .is_some_and(|list| list.updated_ms == updated_ms);
            let waiting = self
                .unreadable
                .get(&row.id)
                .is_some_and(|(copy, retry_at)| *copy == updated_ms && now < *retry_at);
            if current || waiting {
                continue;
            }
            if let Some(list) = read_list(&self.store, &row.id, updated_ms).await {
                self.unreadable.remove(&row.id);
                self.lists.insert(row.id.clone(), list);
            } else {
                let retry_at = now.checked_add(RETRY_AFTER).unwrap_or(Timestamp::MAX);
                self.unreadable
                    .insert(row.id.clone(), (updated_ms, retry_at));
            }
        }
    }

    /// The lists that are switched on and were read, in the order of the catalog.
    fn name_lists(&self, rows: &[BlockListRow]) -> Vec<NameList> {
        rows.iter()
            .filter(|row| row.enabled)
            .filter_map(|row| {
                let list = self.lists.get(&row.id)?;
                Some(NameList {
                    id: Arc::from(row.id.as_str()),
                    watch_only: row.watch_only,
                    blocked: Arc::clone(&list.blocked),
                    exceptions: Arc::clone(&list.exceptions),
                })
            })
            .collect()
    }

    /// Writes what the name filter did to the rules, once a minute, or at once with `force`.
    async fn save_hits(&mut self, force: bool) {
        let now = self.clock.now();
        let due = self
            .hits_saved_at
            .is_none_or(|at| at.checked_add(HITS_EVERY).is_ok_and(|next| next <= now));
        if !force && !due {
            return;
        }
        self.hits_saved_at = Some(now);
        let mut counts: Vec<(i64, u64, u64)> = Vec::new();
        let mut list_counts: Vec<(String, u64, u64)> = Vec::new();
        for (hit, count) in self.filter.take_hits() {
            match hit {
                Hit::Rule(id) => counts.push((id.0, count.blocked, count.would_block)),
                Hit::List(id) => {
                    list_counts.push((id.to_string(), count.blocked, count.would_block));
                }
            }
        }
        if counts.is_empty() && list_counts.is_empty() {
            return;
        }
        let saved = with_store(&self.store, move |store| {
            store.add_rule_hits(&counts)?;
            store.add_list_hits(&list_counts)
        })
        .await;
        match saved {
            Ok(()) => {
                let _ = self.events.send(Resource::Blocking);
            }
            Err(error) => tracing::warn!(%error, "could not save what the name filter did"),
        }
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
        self.filter.publish(DnsFilter::default());
        self.save_hits(true).await;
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

/// Reads the kept copy of a list. `None` when there is none, or it cannot be used: the copy
/// was cleaned when it came in, so this only fails when the file was changed by hand.
async fn read_list(store: &Arc<Store>, id: &str, updated_ms: i64) -> Option<LoadedList> {
    let owned = id.to_owned();
    let text = match with_store(store, move |store| store.block_list_text(&owned)).await {
        Ok(Some(text)) => text,
        Ok(None) => {
            tracing::warn!(list = id, "a block list has no copy; it is left out");
            return None;
        }
        Err(error) => {
            tracing::warn!(%error, list = id, "could not read a block list; it is left out");
            return None;
        }
    };
    // Parsing a big list takes a moment, so it is not done on the async runtime.
    match tokio::task::spawn_blocking(move || blocklists::parse(text.as_bytes())).await {
        Ok(Ok(parsed)) => Some(LoadedList {
            updated_ms,
            blocked: Arc::new(parsed.blocked),
            exceptions: Arc::new(parsed.exceptions),
        }),
        Ok(Err(error)) => {
            tracing::warn!(%error, list = id, "a block list cannot be used; it is left out");
            None
        }
        Err(error) => {
            tracing::warn!(%error, list = id, "the task that reads a block list failed");
            None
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
