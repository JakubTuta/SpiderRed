//! The monitor loop: polls the operating system, saves devices, publishes the live view.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use spiderred_core::api::{DeviceLink, TrafficList};
use spiderred_core::connections::{RemoteNamer, build_connections};
use spiderred_core::devices::{
    Sighting, StoredDevice, build_devices, clients_by_address, sightings,
};
use spiderred_core::directory::connection_about;
use spiderred_core::discovery::{DeviceHint, DiscoveryStatus, HintSource};
use spiderred_core::dns_cache::DnsCache;
use spiderred_core::dns_sensor::LookupTally;
use spiderred_core::etw::dns_client::DnsAnswer;
use spiderred_core::feed::Remote;
use spiderred_core::history::{DeviceLookup, HistoryBatch, HistoryBuffer, NameKind, PcUse};
use spiderred_core::live::{LiveState, Resource, changed_resources};
use spiderred_core::model::{DeviceId, IpScope, MacAddress, ip_scope};
use spiderred_core::net_source::{
    NetReader, NetSourceError, ProgramBytes, RawConnection, RawNetwork, TrafficReading,
};
use spiderred_core::network::network_summary;
use spiderred_core::presence::{OnlineTime, Presence};
use spiderred_core::program_files::ProgramFiles;
use spiderred_core::router::RouterHost;
use spiderred_core::traffic::TrafficWindow;
use spiderred_store::{Store, StoreError};
use tokio::sync::{Notify, broadcast, mpsc, watch};
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::announcer::Announcer;
use crate::config::ServerConfig;
use crate::feed::FeedLog;
use crate::sweeper::{DiscoveryUpdate, RouterReport, TrafficReport};
use crate::task::blocking;

/// Batches of history that could not be written are kept up to this many (about an hour).
const MAX_PENDING_BATCHES: usize = 60;

/// Owns the latest raw readings and republishes the live view when something changes.
pub(crate) struct Monitor {
    reader: Arc<dyn NetReader>,
    store: Arc<Store>,
    live: watch::Sender<Arc<LiveState>>,
    events: broadcast::Sender<Resource>,
    refresh: Arc<Notify>,
    /// Held while history is saved, so "Delete history" cannot run in the middle of a save.
    /// Holds how many times all history was deleted.
    history_gate: Arc<tokio::sync::Mutex<u64>>,
    /// How many deletions of all history this monitor has taken into account.
    deletions_seen: u64,
    /// What the DNS sensor counted since the last flush (ADR-027). Saved with the history.
    lookup_tally: Arc<Mutex<LookupTally>>,
    /// What happens on the network, line by line (ADR-043).
    feed: Arc<FeedLog>,
    config: ServerConfig,
    discovery_updates: mpsc::Receiver<DiscoveryUpdate>,
    announcer: Announcer,

    network: Option<RawNetwork>,
    sightings: Vec<Sighting>,
    /// Devices found by sweeps and not saved yet. Saved with the next network poll.
    swept: BTreeMap<MacAddress, Sighting>,
    /// What devices said about themselves, not saved yet. Saved with the next network poll.
    pending_hints: Vec<(MacAddress, DeviceHint)>,
    /// How the router says each device is connected, by hardware address, from its last list
    /// (ADR-035). Empty while no router is read.
    router_links: HashMap<String, DeviceLink>,
    /// Devices of the router's list that are not news when they are saved for the first time:
    /// the first list, and devices the router says are not connected.
    quiet_macs: BTreeSet<MacAddress>,
    presence: Presence,
    discovery: DiscoveryStatus,
    stored: Vec<StoredDevice>,
    connections: Vec<RawConnection>,
    /// The last few readings of bytes per program (ADR-021).
    traffic: TrafficWindow,
    /// Which name belongs to which address, from the lookups programs on this PC made.
    lookups: DnsCache,
    /// What the files of programs say about themselves (ADR-025).
    program_files: ProgramFiles,
    /// Whether the last reading could measure traffic at all.
    traffic_available: bool,
    /// The connections were read at least once.
    connections_read: bool,
    /// When the last reading was taken. The first one only starts the clock.
    traffic_read_at: Option<Instant>,
    /// What was measured since the last write to the history (ADR-022).
    history: HistoryBuffer,
    /// Batches of history that could not be written yet, oldest first.
    history_pending: VecDeque<HistoryBatch>,
    /// When the network was last polled, by the history clock. The first poll only starts it.
    history_network_at: Option<Timestamp>,
    /// When the devices were last read, by the real clock: what answered since then is online.
    presence_polled_at: Option<Timestamp>,
    /// Which online time is booked in the history.
    online_time: OnlineTime,
    /// When traffic was last read, by the history clock. The first reading only starts it.
    history_traffic_at: Option<Timestamp>,
    failing: bool,
}

impl Monitor {
    #[allow(
        clippy::too_many_arguments,
        reason = "the monitor is wired to every channel of the app in one place"
    )]
    pub(crate) fn new(
        reader: Arc<dyn NetReader>,
        store: Arc<Store>,
        live: watch::Sender<Arc<LiveState>>,
        events: broadcast::Sender<Resource>,
        refresh: Arc<Notify>,
        history_gate: Arc<tokio::sync::Mutex<u64>>,
        lookup_tally: Arc<Mutex<LookupTally>>,
        feed: Arc<FeedLog>,
        discovery_updates: mpsc::Receiver<DiscoveryUpdate>,
        announcer: Announcer,
        config: ServerConfig,
    ) -> Self {
        Self {
            reader,
            store,
            live,
            events,
            refresh,
            history_gate,
            deletions_seen: 0,
            lookup_tally,
            feed,
            config,
            discovery_updates,
            announcer,
            network: None,
            sightings: Vec::new(),
            swept: BTreeMap::new(),
            pending_hints: Vec::new(),
            router_links: HashMap::new(),
            quiet_macs: BTreeSet::new(),
            presence: Presence::new(),
            discovery: DiscoveryStatus::default(),
            stored: Vec::new(),
            connections: Vec::new(),
            traffic: TrafficWindow::new(),
            lookups: DnsCache::new(),
            program_files: ProgramFiles::default(),
            traffic_available: false,
            connections_read: false,
            traffic_read_at: None,
            history: HistoryBuffer::new(),
            history_pending: VecDeque::new(),
            history_network_at: None,
            presence_polled_at: None,
            online_time: OnlineTime::new(),
            history_traffic_at: None,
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
        let mut history_tick = interval(self.config.history_flush_interval);
        for tick in [&mut network_tick, &mut connections_tick, &mut history_tick] {
            tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        }
        // The first tick of an interval fires immediately; `poll_now` already did that work.
        network_tick.tick().await;
        connections_tick.tick().await;
        history_tick.tick().await;

        let refresh = Arc::clone(&self.refresh);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = network_tick.tick() => self.poll_network().await,
                _ = connections_tick.tick() => self.poll_connections().await,
                _ = history_tick.tick() => self.flush_history().await,
                () = refresh.notified() => self.reload_devices().await,
                Some(update) = self.discovery_updates.recv() => {
                    self.apply_discovery_update(update);
                    // A sweep sends one update for each device that answers: take what waits
                    // and publish once.
                    while let Ok(update) = self.discovery_updates.try_recv() {
                        self.apply_discovery_update(update);
                    }
                    self.publish();
                }
            }
        }
        // Do not lose the last minute.
        self.flush_history().await;
        tracing::debug!("monitor stopped");
    }

    /// Writes what was measured since the last write to the history. A batch that cannot be
    /// written is kept, up to an hour of them, and tried again with the next one.
    pub(crate) async fn flush_history(&mut self) {
        let gate = Arc::clone(&self.history_gate);
        let deletions = gate.lock().await;
        if *deletions != self.deletions_seen {
            self.deletions_seen = *deletions;
            self.forget_unsaved_history();
        }
        self.collect_lookups();
        if !self.history.is_empty() {
            let mut batch = self.history.drain(&self.config.time_zone.get());
            if !batch.is_empty() {
                // Saved with every batch that names the program, so a row that was pruned or
                // deleted in between comes back with the next minute of use.
                batch.program_files = self.program_files.rows_for(
                    batch
                        .names
                        .iter()
                        .filter(|row| row.kind == NameKind::Program)
                        .map(|row| row.name.as_str()),
                );
                if self.history_pending.len() >= MAX_PENDING_BATCHES {
                    self.history_pending.pop_front();
                }
                self.history_pending.push_back(batch);
            }
        }
        if self.history_pending.is_empty() {
            return;
        }
        let store = Arc::clone(&self.store);
        let mut waiting = std::mem::take(&mut self.history_pending);
        let written = tokio::task::spawn_blocking(move || {
            let mut failure = None;
            while let Some(batch) = waiting.front() {
                match store.record_history(batch) {
                    Ok(()) => {
                        waiting.pop_front();
                    }
                    Err(error) => {
                        failure = Some(error.to_string());
                        break;
                    }
                }
            }
            (waiting, failure)
        })
        .await;
        match written {
            Ok((waiting, failure)) => {
                self.history_pending = waiting;
                if let Some(error) = failure {
                    self.note_failure("saving history", &error);
                } else {
                    self.note_success();
                    // Nobody watching is normal.
                    let _ = self.events.send(Resource::History);
                }
            }
            Err(error) => self.note_failure("saving history", &error),
        }
    }

    /// Moves what the DNS sensor counted into the history buffer, by device. A lookup from an
    /// address that belongs to no known device only counts in the total.
    fn collect_lookups(&mut self) {
        let batch = self
            .lookup_tally
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain();
        if batch.is_empty() {
            return;
        }
        let devices = Arc::clone(&self.live.borrow());
        let by_address = clients_by_address(&devices.devices);
        let named: Vec<DeviceLookup<'_>> = batch
            .counts
            .iter()
            .filter_map(|pair| {
                Some(DeviceLookup {
                    device: *by_address.get(&pair.client)?,
                    name: &pair.name,
                    count: pair.count,
                    blocked: pair.blocked,
                })
            })
            .collect();
        self.history.add_lookups(
            self.config.clock.now(),
            Duration::from_millis(batch.measured_ms),
            batch.total,
            batch.blocked,
            &named,
        );
    }

    /// Forgets the history that was not written yet. After the user deleted all history, so the
    /// last minute does not come back.
    fn forget_unsaved_history(&mut self) {
        self.history = HistoryBuffer::new();
        self.history_pending.clear();
        self.lookup_tally
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain();
    }

    async fn poll_network(&mut self) {
        let reader = Arc::clone(&self.reader);
        let read = blocking(move || -> Result<_, NetSourceError> {
            let network = reader.network()?;
            let neighbors = reader.neighbors()?;
            Ok((network, neighbors))
        })
        .await;

        let (network, neighbors) = match read {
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
        // The next search tells again whether this is the home network. Until then the old
        // answer is about another one.
        if network
            .as_ref()
            .map(|net| (net.interface_index, &net.gateways))
            != self
                .network
                .as_ref()
                .map(|net| (net.interface_index, &net.gateways))
        {
            self.discovery.elsewhere = false;
        }
        self.network = network;

        let now = Timestamp::now();
        self.presence.confirm_seen(&self.sightings, now);
        self.presence.prune(now);

        // Devices found by sweeps are saved together with the neighbor table: one write and at
        // most one change event per poll, however many devices answered.
        let store = Arc::clone(&self.store);
        let mut to_save = self.sightings.clone();
        to_save.extend(self.swept.values().cloned());
        // Kept until the save worked, like the sweep results above.
        let hints = self.pending_hints.clone();
        let saved = blocking(move || -> Result<_, StoreError> {
            let inserted = store.record_sightings(&to_save, now)?;
            store.record_hints(&hints, now)?;
            Ok((inserted, store.list_devices()?))
        })
        .await;
        let mut devices = None;
        match saved {
            Ok((mut inserted, stored)) => {
                self.stored = stored;
                self.swept.clear();
                self.pending_hints.clear();
                let quiet = std::mem::take(&mut self.quiet_macs);
                inserted.retain(|mac| !quiet.contains(mac));
                self.note_success();
                self.announcer.saved(inserted);
                let built = self.devices_now(now);
                self.announcer.announce(&built, self.discovery.searching);
                devices = Some(built);
                self.record_network_history(now);
            }
            Err(error) => self.note_failure("saving devices", &error),
        }
        self.publish_devices(devices.unwrap_or_else(|| self.devices_now(Timestamp::now())));
    }

    /// Adds the time since the last poll to the history: SpiderRed ran, and the devices that
    /// answered since then were online (see [`OnlineTime`]). A gap that is longer than two
    /// polls (the PC slept) counts as two polls only.
    fn record_network_history(&mut self, now: Timestamp) {
        let at = self.config.clock.now();
        let polled_before = self.presence_polled_at.replace(now);
        let Some(before) = self.history_network_at.replace(at) else {
            return;
        };
        let longest = self.config.network_interval * 2;
        let Some(elapsed) = elapsed_since(before, at, longest) else {
            self.online_time.forget();
            return;
        };
        if at.duration_since(before).unsigned_abs() > longest {
            self.online_time.forget();
        }
        let since = polled_before.unwrap_or(now);
        let confirmed: Vec<DeviceId> = self
            .stored
            .iter()
            .filter(|device| {
                std::iter::once(device.mac)
                    .chain(device.other_macs.iter().copied())
                    .any(|mac| self.presence.confirmed_since(mac, since))
            })
            .map(|device| device.id)
            .collect();
        self.history.add_watch(at, elapsed);
        for span in self.online_time.book(at, elapsed, &confirmed) {
            self.history
                .add_online_span(span.device, span.from, span.to);
        }
    }

    /// Adds what programs moved since the last reading to the history: per program, and per
    /// website when the address is on the internet and a lookup gave it a name (ADR-023).
    fn record_pc_history(&mut self, programs: &[ProgramBytes]) {
        let at = self.config.clock.now();
        let Some(before) = self.history_traffic_at.replace(at) else {
            return;
        };
        let Some(elapsed) = elapsed_since(before, at, self.config.connections_interval * 2) else {
            return;
        };
        // Lookups expire by the real time, not by the history clock.
        let now = Timestamp::now();
        let scope_of = |ip: IpAddr| match &self.network {
            Some(net) => net.scope_of(ip),
            None => ip_scope(ip),
        };
        let names: Vec<String> = programs
            .iter()
            .map(|program| program.process.display_name())
            .collect();
        let uses: Vec<PcUse<'_>> = programs
            .iter()
            .zip(&names)
            .map(|(program, name)| {
                let internet = scope_of(program.remote) == IpScope::Internet;
                PcUse {
                    program: name,
                    website: if internet {
                        self.lookups.name_for(program.remote, now)
                    } else {
                        None
                    },
                    internet,
                    received: program.received,
                    sent: program.sent,
                }
            })
            .collect();
        self.history.add_pc(at, elapsed, &uses);
    }

    async fn poll_connections(&mut self) {
        let reader = Arc::clone(&self.reader);
        let read = blocking(move || reader.connections()).await;
        match read {
            Ok(connections) => {
                self.connections = connections;
                self.connections_read = true;
                self.note_success();
                self.read_lookups().await;
                self.read_program_files().await;
                self.read_traffic().await;
                self.publish();
                self.feed.settle();
            }
            Err(error) => self.note_failure("reading connections", &error),
        }
    }

    /// Remembers the names that programs on this PC looked up since the last reading, so a
    /// connection can show a website name instead of "Internet". Seeing none is normal.
    async fn read_lookups(&mut self) {
        let reader = Arc::clone(&self.reader);
        let read = blocking(move || reader.dns_answers()).await;
        match read {
            Ok(answers) => {
                let now = Timestamp::now();
                for answer in &answers {
                    self.lookups.record(answer, now);
                }
                self.feed_lookups(&answers);
            }
            Err(error) => tracing::debug!(%error, "could not read name lookups"),
        }
    }

    /// Tells the feed which program looked up which name.
    fn feed_lookups(&self, answers: &[DnsAnswer]) {
        let programs: HashMap<u32, String> = self
            .connections
            .iter()
            .map(|connection| (connection.pid, connection.process.display_name()))
            .collect();
        let lookups: Vec<(String, String)> = answers
            .iter()
            .map(|answer| {
                let program = programs
                    .get(&answer.pid)
                    .cloned()
                    .unwrap_or_else(|| "A program on this PC".to_owned());
                (program, answer.name.clone())
            })
            .collect();
        self.feed.program_lookups(&lookups);
    }

    /// Tells the feed what programs moved, and with which place.
    fn feed_traffic(&self, programs: &[ProgramBytes]) {
        let live = Arc::clone(&self.live.borrow());
        let namer = RemoteNamer::new(
            &live.devices,
            self.network.as_ref(),
            &self.lookups,
            Timestamp::now(),
        );
        for program in programs {
            // The address is unknown for flows beyond the number the source remembers.
            let at_home_or_beyond = matches!(
                namer.scope_of(program.remote),
                IpScope::Lan | IpScope::Internet
            );
            if program.remote.is_unspecified() || !at_home_or_beyond {
                continue;
            }
            let (kind, name) = namer.name(program.remote);
            let remote = Remote {
                name,
                kind,
                address: program.remote,
            };
            self.feed.moved(
                &program.process.display_name(),
                remote,
                program.received,
                program.sent,
            );
        }
    }

    /// Remembers what the files of newly seen programs say about themselves. Seeing none is
    /// normal: most files were read already.
    async fn read_program_files(&mut self) {
        let reader = Arc::clone(&self.reader);
        let read = blocking(move || reader.program_files()).await;
        match read {
            Ok(files) => {
                for file in &files {
                    self.program_files.record(file);
                }
            }
            Err(error) => tracing::debug!(%error, "could not read program files"),
        }
    }

    /// Loads what was saved of program files, so descriptions survive a restart. If that fails
    /// the app starts with none (fail open): they are read again.
    pub(crate) async fn load_program_files(&mut self) {
        let store = Arc::clone(&self.store);
        let loaded = blocking(move || store.program_files()).await;
        match loaded {
            Ok(rows) => self.program_files = ProgramFiles::from_saved(rows),
            Err(error) => tracing::warn!(%error, "could not read saved program files"),
        }
    }

    /// Reads how many bytes each program moved since the last reading. Not being able to is
    /// normal (no rights, ADR-021): traffic is then reported as unavailable and nothing else
    /// changes.
    async fn read_traffic(&mut self) {
        let reader = Arc::clone(&self.reader);
        let read = blocking(move || reader.program_traffic()).await;
        let now = Instant::now();
        match read {
            Ok(TrafficReading::Counters(programs)) => {
                self.record_pc_history(&programs);
                // The first reading has no start time to measure from, so it only starts the clock.
                if let Some(before) = self.traffic_read_at.replace(now) {
                    self.feed_traffic(&programs);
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
        self.history_traffic_at = None;
        self.traffic_available = false;
    }

    /// Reloads stored devices (after a rename) and republishes.
    async fn reload_devices(&mut self) {
        let store = Arc::clone(&self.store);
        let loaded = blocking(move || store.list_devices()).await;
        match loaded {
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
            DiscoveryUpdate::Elsewhere(elsewhere) => self.discovery.elsewhere = elsewhere,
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
            DiscoveryUpdate::Router(RouterReport::Hosts { hosts, first }) => {
                self.apply_router_hosts(hosts, first);
            }
            DiscoveryUpdate::Router(RouterReport::Cleared) => self.router_links.clear(),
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
                TrafficReport::Rate(speed, passed) => {
                    self.discovery.router_shares_traffic = Some(true);
                    self.discovery.home_traffic = Some(speed);
                    self.history.add_home(
                        speed.measured_at,
                        passed.elapsed,
                        passed.received,
                        passed.sent,
                    );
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

    /// Takes in the router's list of devices. Each entry is a sighting, so a device
    /// this PC never reached still appears, a hint with the name the router has for it, and
    /// (while it is connected) a live link. The router's own word is that a device is connected
    /// now, so that confirms it. Nothing here is kept as history.
    fn apply_router_hosts(&mut self, hosts: Vec<RouterHost>, first: bool) {
        let now = Timestamp::now();
        self.router_links.clear();
        for host in hosts {
            let ip = IpAddr::V4(host.ip);
            if host.online {
                self.presence.confirm(host.mac, now);
                if let Some(link) = host.link {
                    self.router_links.insert(host.mac.to_string(), link);
                }
            }
            if first || !host.online {
                self.quiet_macs.insert(host.mac);
            }
            let queued = self.swept.entry(host.mac).or_insert_with(|| Sighting {
                mac: host.mac,
                ips: Vec::new(),
                confirmed: false,
                is_this_pc: false,
            });
            queued.confirmed |= host.online;
            if !queued.ips.contains(&ip) {
                queued.ips.push(ip);
            }
            if host.name.is_some() {
                self.pending_hints.push((
                    host.mac,
                    DeviceHint {
                        ip,
                        source: HintSource::Router,
                        name: host.name,
                        model: None,
                        services: Vec::new(),
                    },
                ));
            }
        }
    }

    /// The devices as they are now, with how the router says each is connected.
    fn devices_now(&self, now: Timestamp) -> Vec<spiderred_core::api::Device> {
        let mut devices = build_devices(
            &self.stored,
            &self.sightings,
            self.network.as_ref(),
            &self.presence,
            now,
        );
        if !self.router_links.is_empty() {
            for device in &mut devices {
                device.link = std::iter::once(&device.mac)
                    .chain(&device.other_macs)
                    .find_map(|mac| self.router_links.get(mac))
                    .copied();
            }
        }
        devices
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
        self.publish_devices(self.devices_now(Timestamp::now()));
    }

    /// Publishes the live view with `devices` as they were just built.
    fn publish_devices(&self, devices: Vec<spiderred_core::api::Device>) {
        let connections = build_connections(
            &self.connections,
            &devices,
            self.network.as_ref(),
            &self.lookups,
            Timestamp::now(),
        );
        let next = LiveState {
            network: network_summary(self.network.as_ref(), &devices, &self.discovery),
            connection_about: connection_about(&connections, &self.program_files),
            connections,
            devices,
            traffic: TrafficList {
                available: self.traffic_available,
                items: self.traffic.speeds(),
            },
        };
        self.feed.observe(
            self.connections_read.then_some(next.connections.as_slice()),
            &next.devices,
        );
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

/// The time from `before` to `now`, but at most `longest`. `None` when no time passed or the
/// clock went backwards.
fn elapsed_since(before: Timestamp, now: Timestamp, longest: Duration) -> Option<Duration> {
    let passed = now.duration_since(before);
    if passed.is_positive() {
        Some(passed.unsigned_abs().min(longest))
    } else {
        None
    }
}
