//! The monitor loop: polls the operating system, saves devices, publishes the live view.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Instant;

use jiff::Timestamp;
use spiderred_core::api::TrafficList;
use spiderred_core::connections::build_connections;
use spiderred_core::devices::{Sighting, StoredDevice, build_devices, sightings};
use spiderred_core::discovery::{DeviceHint, DiscoveryStatus};
use spiderred_core::dns_cache::DnsCache;
use spiderred_core::live::{LiveState, Resource, changed_resources};
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{
    NetSource, NetSourceError, RawConnection, RawNetwork, TrafficReading,
};
use spiderred_core::network::network_summary;
use spiderred_core::presence::Presence;
use spiderred_core::traffic::TrafficWindow;
use spiderred_store::{Store, StoreError};
use tokio::sync::{Notify, broadcast, mpsc, watch};
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::announcer::Announcer;
use crate::config::ServerConfig;
use crate::sweeper::{DiscoveryUpdate, TrafficReport};

/// Owns the latest raw readings and republishes the live view when something changes.
pub(crate) struct Monitor {
    source: Arc<dyn NetSource>,
    store: Arc<Store>,
    live: watch::Sender<Arc<LiveState>>,
    events: broadcast::Sender<Resource>,
    refresh: Arc<Notify>,
    config: ServerConfig,
    discovery_updates: mpsc::Receiver<DiscoveryUpdate>,
    announcer: Announcer,

    network: Option<RawNetwork>,
    sightings: Vec<Sighting>,
    /// Devices found by sweeps and not saved yet. Saved with the next network poll.
    swept: BTreeMap<MacAddress, Sighting>,
    /// What devices said about themselves, not saved yet. Saved with the next network poll.
    pending_hints: Vec<(MacAddress, DeviceHint)>,
    presence: Presence,
    discovery: DiscoveryStatus,
    stored: Vec<StoredDevice>,
    connections: Vec<RawConnection>,
    /// The last few readings of bytes per program (ADR-021).
    traffic: TrafficWindow,
    /// Which name belongs to which address, from the lookups programs on this PC made.
    lookups: DnsCache,
    /// Whether the last reading could measure traffic at all.
    traffic_available: bool,
    /// When the last reading was taken. The first one only starts the clock.
    traffic_read_at: Option<Instant>,
    failing: bool,
}

impl Monitor {
    #[allow(
        clippy::too_many_arguments,
        reason = "the monitor is wired to every channel of the app in one place"
    )]
    pub(crate) fn new(
        source: Arc<dyn NetSource>,
        store: Arc<Store>,
        live: watch::Sender<Arc<LiveState>>,
        events: broadcast::Sender<Resource>,
        refresh: Arc<Notify>,
        discovery_updates: mpsc::Receiver<DiscoveryUpdate>,
        announcer: Announcer,
        config: ServerConfig,
    ) -> Self {
        Self {
            source,
            store,
            live,
            events,
            refresh,
            config,
            discovery_updates,
            announcer,
            network: None,
            sightings: Vec::new(),
            swept: BTreeMap::new(),
            pending_hints: Vec::new(),
            presence: Presence::new(),
            discovery: DiscoveryStatus::default(),
            stored: Vec::new(),
            connections: Vec::new(),
            traffic: TrafficWindow::new(),
            lookups: DnsCache::new(),
            traffic_available: false,
            traffic_read_at: None,
            failing: false,
        }
    }

    /// Reads everything once, so the API has data before it starts answering.
    pub(crate) async fn poll_now(&mut self) {
        self.poll_network().await;
        self.poll_connections().await;
    }

    /// Applies every discovery update that is waiting, then saves and republishes. For tests,
    /// which run a sweep inline instead of in the background.
    pub(crate) async fn apply_discovery_updates_now(&mut self) {
        while let Ok(update) = self.discovery_updates.try_recv() {
            self.apply_discovery_update(update);
        }
        self.poll_network().await;
    }

    /// Runs until `shutdown` is cancelled.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut network_tick = interval(self.config.network_interval);
        let mut connections_tick = interval(self.config.connections_interval);
        for tick in [&mut network_tick, &mut connections_tick] {
            tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        }
        // The first tick of an interval fires immediately; `poll_now` already did that work.
        network_tick.tick().await;
        connections_tick.tick().await;

        let refresh = Arc::clone(&self.refresh);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = network_tick.tick() => self.poll_network().await,
                _ = connections_tick.tick() => self.poll_connections().await,
                () = refresh.notified() => self.reload_devices().await,
                Some(update) = self.discovery_updates.recv() => {
                    self.apply_discovery_update(update);
                    self.publish();
                }
            }
        }
        tracing::debug!("monitor stopped");
    }

    async fn poll_network(&mut self) {
        let source = Arc::clone(&self.source);
        let read = tokio::task::spawn_blocking(move || -> Result<_, NetSourceError> {
            let network = source.network()?;
            let neighbors = source.neighbors()?;
            Ok((network, neighbors))
        })
        .await;

        let (network, neighbors) = match flatten(read) {
            Ok(values) => values,
            Err(error) => {
                self.note_failure("reading the network", &error);
                return;
            }
        };

        self.sightings = network
            .as_ref()
            .map(|net| sightings(net, &neighbors))
            .unwrap_or_default();
        self.network = network;

        let now = Timestamp::now();
        self.presence.confirm_seen(&self.sightings, now);
        self.presence.prune(now);

        // Devices found by sweeps are saved together with the neighbor table: one write and at
        // most one change event per poll, however many devices answered.
        let store = Arc::clone(&self.store);
        let mut to_save = self.sightings.clone();
        to_save.extend(self.swept.values().cloned());
        let hints = std::mem::take(&mut self.pending_hints);
        let saved = tokio::task::spawn_blocking(move || -> Result<_, StoreError> {
            let inserted = store.record_sightings(&to_save, now)?;
            store.record_hints(&hints, now)?;
            Ok((inserted, store.list_devices()?))
        })
        .await;
        match flatten(saved) {
            Ok((inserted, stored)) => {
                self.stored = stored;
                self.swept.clear();
                self.note_success();
                self.announcer.saved(inserted);
                self.announce_new_devices(now);
            }
            Err(error) => self.note_failure("saving devices", &error),
        }
        self.publish();
    }

    /// Tells the announcer how the devices look now, so it can word its alert.
    fn announce_new_devices(&mut self, now: Timestamp) {
        let devices = build_devices(
            &self.stored,
            &self.sightings,
            self.network.as_ref(),
            &self.presence,
            now,
        );
        self.announcer.announce(&devices, self.discovery.searching);
    }

    async fn poll_connections(&mut self) {
        let source = Arc::clone(&self.source);
        let read = tokio::task::spawn_blocking(move || source.connections()).await;
        match flatten(read) {
            Ok(connections) => {
                self.connections = connections;
                self.note_success();
                self.read_lookups().await;
                self.read_traffic().await;
                self.publish();
            }
            Err(error) => self.note_failure("reading connections", &error),
        }
    }

    /// Remembers the names that programs on this PC looked up since the last reading, so a
    /// connection can show a website name instead of "Internet". Seeing none is normal.
    async fn read_lookups(&mut self) {
        let source = Arc::clone(&self.source);
        let read = tokio::task::spawn_blocking(move || source.dns_answers()).await;
        match flatten(read) {
            Ok(answers) => {
                let now = Timestamp::now();
                for answer in &answers {
                    self.lookups.record(answer, now);
                }
            }
            Err(error) => tracing::debug!(%error, "could not read name lookups"),
        }
    }

    /// Reads how many bytes each program moved since the last reading. Not being able to is
    /// normal (no rights, ADR-021): traffic is then reported as unavailable and nothing else
    /// changes.
    async fn read_traffic(&mut self) {
        let source = Arc::clone(&self.source);
        let read = tokio::task::spawn_blocking(move || source.program_traffic()).await;
        let now = Instant::now();
        match flatten(read) {
            Ok(TrafficReading::Counters(programs)) => {
                // The first reading has no start time to measure from, so it only starts the clock.
                if let Some(before) = self.traffic_read_at.replace(now) {
                    self.traffic.add(now.duration_since(before), programs);
                }
                self.traffic_available = true;
            }
            Ok(TrafficReading::Unavailable) => self.forget_traffic(),
            Err(error) => {
                tracing::debug!(%error, "could not read traffic per program");
                self.forget_traffic();
            }
        }
    }

    fn forget_traffic(&mut self) {
        self.traffic.clear();
        self.traffic_read_at = None;
        self.traffic_available = false;
    }

    /// Reloads stored devices (after a rename) and republishes.
    async fn reload_devices(&mut self) {
        let store = Arc::clone(&self.store);
        let loaded = tokio::task::spawn_blocking(move || store.list_devices()).await;
        match flatten(loaded) {
            Ok(stored) => {
                self.stored = stored;
                self.publish();
            }
            Err(error) => self.note_failure("loading devices", &error),
        }
    }

    /// Records what discovery reported. Callers publish afterwards.
    fn apply_discovery_update(&mut self, update: DiscoveryUpdate) {
        match update {
            DiscoveryUpdate::Started => self.discovery.searching = true,
            DiscoveryUpdate::Found(sighting) => {
                self.presence.confirm(sighting.mac, Timestamp::now());
                let queued = self.swept.entry(sighting.mac).or_insert_with(|| Sighting {
                    ips: Vec::new(),
                    ..sighting.clone()
                });
                for ip in sighting.ips {
                    if !queued.ips.contains(&ip) {
                        queued.ips.push(ip);
                    }
                }
            }
            DiscoveryUpdate::Hints(hints) => {
                for hint in hints {
                    // A hint about an address no device is known at has nobody to belong to.
                    if let Some(mac) = self.mac_of(hint.ip) {
                        self.pending_hints.push((mac, hint));
                    }
                }
            }
            DiscoveryUpdate::Traffic(report) => match report {
                TrafficReport::Cleared => {
                    self.discovery.router_shares_traffic = None;
                    self.discovery.home_traffic = None;
                }
                TrafficReport::Unavailable => {
                    self.discovery.router_shares_traffic = Some(false);
                    self.discovery.home_traffic = None;
                }
                TrafficReport::Working => {
                    self.discovery.router_shares_traffic = Some(true);
                    self.discovery.home_traffic = None;
                }
                TrafficReport::Rate(speed) => {
                    self.discovery.router_shares_traffic = Some(true);
                    self.discovery.home_traffic = Some(speed);
                }
            },
            DiscoveryUpdate::Ended { completed, at } => {
                self.discovery.searching = false;
                self.announcer.search_ended(completed);
                if completed {
                    self.discovery.last_search_at = Some(at);
                }
            }
        }
    }

    /// The device that has `ip` right now: found by a sweep, in the neighbor table, or else the
    /// stored device that used the address most recently.
    fn mac_of(&self, ip: IpAddr) -> Option<MacAddress> {
        let live = self
            .swept
            .values()
            .chain(&self.sightings)
            .find(|sighting| sighting.ips.contains(&ip));
        if let Some(sighting) = live {
            return Some(sighting.mac);
        }
        self.stored
            .iter()
            .filter_map(|device| {
                let seen = device
                    .ips
                    .iter()
                    .filter(|stored| stored.ip == ip)
                    .map(|stored| stored.last_seen)
                    .max()?;
                Some((seen, device.mac))
            })
            .max_by_key(|(seen, _)| *seen)
            .map(|(_, mac)| mac)
    }

    fn publish(&self) {
        let devices = build_devices(
            &self.stored,
            &self.sightings,
            self.network.as_ref(),
            &self.presence,
            Timestamp::now(),
        );
        let next = LiveState {
            network: network_summary(self.network.as_ref(), &devices, &self.discovery),
            connections: build_connections(
                &self.connections,
                &devices,
                self.network.as_ref(),
                &self.lookups,
                Timestamp::now(),
            ),
            devices,
            traffic: TrafficList {
                available: self.traffic_available,
                items: self.traffic.speeds(),
            },
        };
        let changed = changed_resources(&self.live.borrow(), &next);
        if changed.is_empty() {
            return;
        }
        self.live.send_replace(Arc::new(next));
        for resource in changed {
            // No receivers is normal: nobody is watching right now.
            let _ = self.events.send(resource);
        }
    }

    /// Logs the first failure of a streak as a warning and the rest at debug level.
    fn note_failure(&mut self, doing: &str, error: &dyn std::fmt::Display) {
        if self.failing {
            tracing::debug!(%error, "still failing while {doing}");
        } else {
            self.failing = true;
            tracing::warn!(%error, "problem while {doing}; will keep trying");
        }
    }

    fn note_success(&mut self) {
        if self.failing {
            self.failing = false;
            tracing::info!("recovered");
        }
    }
}

/// Merges a `spawn_blocking` join error with the task's own error.
fn flatten<T, E>(result: Result<Result<T, E>, tokio::task::JoinError>) -> Result<T, String>
where
    E: std::fmt::Display,
{
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(error.to_string()),
        Err(join_error) => Err(format!("background task failed: {join_error}")),
    }
}
