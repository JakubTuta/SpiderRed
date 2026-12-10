//! The sweeper: while "Search my network" is on, asks every address of the local subnet who is
//! there, then asks the devices that answered what they are called, and reports everything to
//! the monitor.
//!
//! Active discovery is limited by ADR-015: only addresses of this PC's own private subnet, at
//! most `max_probes_in_flight` probes at once, `probe_spacing` between probes, one sweep per
//! `sweep_interval`.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use spiderred_core::api::{HomeTraffic, Settings};
use spiderred_core::devices::Sighting;
use spiderred_core::discovery::{DeviceHint, HomeCheck, sweep_is_cut, sweep_targets};
use spiderred_core::home_traffic::Moved;
use spiderred_core::lan::upnp::WanEndpoint;
use spiderred_core::model::{IpScope, MacAddress, ip_scope};
use spiderred_core::net_source::{LanProbe, NetReader, NetSourceError, RawNetwork};
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinError, JoinSet};
use tokio::time::{MissedTickBehavior, interval, sleep};
use tokio_util::sync::CancellationToken;

use crate::config::ServerConfig;
use crate::home_network::HomeNetwork;
use crate::namer::{NameSearch, Namer};
use crate::task::blocking;

/// Room for every update of one sweep (at most 1024 addresses answer) plus its start and end.
pub(crate) const UPDATE_BACKLOG: usize = 2048;

/// A sweep stops when this many probes in a row fail with an error (not just "no answer").
const MAX_ERRORS_IN_A_ROW: u32 = 5;

/// What discovery tells the monitor.
#[derive(Debug)]
pub(crate) enum DiscoveryUpdate {
    /// Whether the network is not the home network, so it is not searched. Sent before every
    /// sweep that gets that far.
    Elsewhere(bool),
    /// A sweep began.
    Started,
    /// An address answered with this hardware address.
    Found(Sighting),
    /// Devices said what they are called, which model they are and what they offer.
    Hints(Vec<DeviceHint>),
    /// What the router says about the whole home's internet use.
    Traffic(TrafficReport),
    /// What the router connector read from the router (ADR-035).
    Router(RouterReport),
    /// The sweep is over. `completed` is `false` when it was cut short (switched off, shut down
    /// or too many errors).
    Ended { completed: bool, at: Timestamp },
}

/// What the router connector tells the monitor.
#[derive(Debug)]
pub(crate) enum RouterReport {
    /// The router's list of devices. `first` is the first list since the router was connected
    /// or the service started: the devices in it are not news.
    Hosts {
        hosts: Vec<spiderred_core::router::RouterHost>,
        first: bool,
    },
    /// The list cannot be read any more: the live links of devices are forgotten.
    Cleared,
}

/// What is known about the whole home's internet use.
#[derive(Debug)]
pub(crate) enum TrafficReport {
    /// Not measuring: search is off.
    Cleared,
    /// The router does not share its byte counters, or stopped answering.
    Unavailable,
    /// The router answers. A speed needs one more reading.
    Working,
    /// The speed between the last two readings, and the bytes behind it (for the history).
    Rate(HomeTraffic, Moved),
}

type ProbeResult = (Ipv4Addr, Result<Option<MacAddress>, NetSourceError>);

/// What one sweep found. Only counts are logged, never addresses (CLAUDE.md, section 5).
#[derive(Default)]
struct Tally {
    /// Addresses that answered.
    found: Vec<Ipv4Addr>,
    errors_in_a_row: u32,
}

/// Runs sweeps when the setting is on.
pub(crate) struct Sweeper {
    reader: Arc<dyn NetReader>,
    probe: Arc<dyn LanProbe>,
    settings: watch::Receiver<Settings>,
    updates: mpsc::Sender<DiscoveryUpdate>,
    namer: Namer,
    /// Tells the home network from another one.
    home: Arc<HomeNetwork>,
    /// Where the router answers counter requests, as found by the last searches.
    wan: watch::Sender<Option<WanEndpoint>>,
    /// Searches in a row that did not find the router's counters.
    wan_misses: u32,
    sweep_interval: Duration,
    probe_spacing: Duration,
    max_in_flight: usize,
}

impl Sweeper {
    pub(crate) fn new(
        reader: Arc<dyn NetReader>,
        probe: Arc<dyn LanProbe>,
        settings: watch::Receiver<Settings>,
        updates: mpsc::Sender<DiscoveryUpdate>,
        wan: watch::Sender<Option<WanEndpoint>>,
        home: Arc<HomeNetwork>,
        config: &ServerConfig,
    ) -> Self {
        Self {
            namer: Namer::new(Arc::clone(&probe), config),
            home,
            wan,
            wan_misses: 0,
            reader,
            probe,
            settings,
            updates,
            sweep_interval: config.sweep_interval,
            probe_spacing: config.probe_spacing,
            max_in_flight: config.max_probes_in_flight.max(1),
        }
    }

    /// Sweeps right away when the setting is switched on, then every `sweep_interval`. Other
    /// settings changing does not start a sweep. Runs until `shutdown` is cancelled.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = interval(self.sweep_interval);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut was_on = false;
        let home = Arc::clone(&self.home);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => {
                    self.sweep_once(&shutdown).await;
                    was_on = self.enabled();
                }
                () = home.search_now.asked() => {
                    self.sweep_once(&shutdown).await;
                    tick.reset();
                    was_on = self.enabled();
                }
                () = home.accepted.notified() => {
                    // The person said this network is theirs: it is home now, searched or not.
                    self.emit(DiscoveryUpdate::Elsewhere(false)).await;
                    self.sweep_once(&shutdown).await;
                    tick.reset();
                    was_on = self.enabled();
                }
                changed = self.settings.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let on = self.settings.borrow_and_update().discovery_enabled;
                    if on && !was_on {
                        self.sweep_once(&shutdown).await;
                        tick.reset();
                        was_on = self.enabled();
                    } else {
                        was_on = on;
                    }
                }
            }
        }
        tracing::debug!("sweeper stopped");
    }

    /// Runs one sweep if the setting is on. Returns when it ends or is cut short.
    pub(crate) async fn sweep_once(&mut self, shutdown: &CancellationToken) {
        // Mark the current setting as seen: only later changes should start another sweep.
        self.settings.borrow_and_update();
        if !self.enabled() {
            return;
        }
        let Some((network, targets)) = self.targets().await else {
            return;
        };
        if targets.is_empty() {
            tracing::debug!("no addresses to search on this network");
            return;
        }
        match self.home.check(&network).await {
            HomeCheck::Home | HomeCheck::Remember(_) => {
                if !self.emit(DiscoveryUpdate::Elsewhere(false)).await {
                    return;
                }
            }
            HomeCheck::Elsewhere => {
                tracing::info!("this is not the home network, so it is not searched");
                self.emit(DiscoveryUpdate::Elsewhere(true)).await;
                self.forget_wan().await;
                return;
            }
            HomeCheck::Unsure => {
                tracing::debug!("the router did not answer, so the network is not searched now");
                self.forget_wan().await;
                return;
            }
        }
        if !self.emit(DiscoveryUpdate::Started).await {
            return;
        }
        tracing::info!(
            addresses = targets.len(),
            cut = sweep_is_cut(&network),
            "searching the network"
        );

        let (found, completed) = self.probe_all(targets, shutdown).await;
        tracing::info!(found = found.len(), completed, "network search finished");
        if completed && self.enabled() {
            let search = self.collect_names(&network, &found, shutdown).await;
            self.publish_wan(search.wan).await;
            if !search.hints.is_empty() {
                self.emit(DiscoveryUpdate::Hints(search.hints)).await;
            }
        }
        self.emit(DiscoveryUpdate::Ended {
            completed,
            at: Timestamp::now(),
        })
        .await;
    }

    /// Asks the devices that answered for their names. Stops asking as soon as the setting is
    /// switched off, and keeps what was found until then.
    async fn collect_names(
        &self,
        network: &RawNetwork,
        found: &[Ipv4Addr],
        shutdown: &CancellationToken,
    ) -> NameSearch {
        let stop = shutdown.child_token();
        let mut settings = self.settings.clone();
        let switched_off = async move {
            // An error means the setting is gone, which ends the sweeper as well.
            let _ = settings
                .wait_for(|settings| !settings.discovery_enabled)
                .await;
        };
        let names = self.namer.collect(network, found, &stop);
        tokio::pin!(names, switched_off);
        let mut stopped = false;
        loop {
            tokio::select! {
                search = &mut names => break search,
                () = &mut switched_off, if !stopped => {
                    stop.cancel();
                    stopped = true;
                }
            }
        }
    }

    /// Hands the router's counter address to the traffic poller. A router that was found
    /// before must be missed by two searches in a row before it counts as gone, because a single
    /// lost packet should not flip the screen. The poller starts over whenever the address
    /// changes, so the same address is not sent again.
    async fn publish_wan(&mut self, wan: Option<WanEndpoint>) {
        if wan.is_some() {
            self.wan_misses = 0;
            self.wan.send_if_modified(|current| {
                let changed = *current != wan;
                if changed {
                    *current = wan;
                }
                changed
            });
            return;
        }
        self.wan_misses += 1;
        let known_before = self.wan.borrow().is_some();
        if !known_before || self.wan_misses >= 2 {
            self.wan
                .send_if_modified(|current| current.take().is_some());
            self.emit(DiscoveryUpdate::Traffic(TrafficReport::Unavailable))
                .await;
        }
    }

    /// Stops the traffic poller: the router it was reading may belong to another network.
    async fn forget_wan(&mut self) {
        self.wan_misses = 0;
        if self
            .wan
            .send_if_modified(|current| current.take().is_some())
        {
            self.emit(DiscoveryUpdate::Traffic(TrafficReport::Cleared))
                .await;
        }
    }

    fn enabled(&self) -> bool {
        self.settings.borrow().discovery_enabled
    }

    /// The current network and the addresses to ask in it. `None` when the network cannot be
    /// read or this PC is offline.
    async fn targets(&self) -> Option<(RawNetwork, Vec<Ipv4Addr>)> {
        let reader = Arc::clone(&self.reader);
        match blocking(move || reader.network()).await {
            Ok(Some(network)) => {
                let targets = sweep_targets(&network);
                Some((network, targets))
            }
            Ok(None) => None,
            Err(error) => {
                tracing::warn!(%error, "could not read the network before searching");
                None
            }
        }
    }

    /// Probes every target with the limits of ADR-015. Returns the addresses that answered and
    /// whether the sweep went through every address.
    async fn probe_all(
        &self,
        targets: Vec<Ipv4Addr>,
        shutdown: &CancellationToken,
    ) -> (Vec<Ipv4Addr>, bool) {
        let mut pending = targets.into_iter();
        let mut in_flight: JoinSet<ProbeResult> = JoinSet::new();
        let mut tally = Tally::default();

        let completed = loop {
            if shutdown.is_cancelled() || !self.enabled() {
                break false;
            }
            if in_flight.len() < self.max_in_flight {
                if let Some(target) = pending.next() {
                    // Defence in depth: `sweep_targets` already limits targets to the LAN.
                    if ip_scope(IpAddr::V4(target)) != IpScope::Lan {
                        continue;
                    }
                    let probe = Arc::clone(&self.probe);
                    in_flight.spawn_blocking(move || (target, probe.arp_probe(target)));
                    if !self.pause(shutdown).await {
                        break false;
                    }
                    // Take the answers that are already in without waiting for more.
                    let mut keep_going = true;
                    while keep_going && let Some(joined) = in_flight.try_join_next() {
                        keep_going = self.record(joined, &mut tally).await;
                    }
                    if !keep_going {
                        break false;
                    }
                    continue;
                }
                if in_flight.is_empty() {
                    break true;
                }
            }
            // At the limit, or nothing left to start: wait for one probe to finish.
            let joined = tokio::select! {
                () = shutdown.cancelled() => break false,
                joined = in_flight.join_next() => joined,
            };
            match joined {
                Some(joined) => {
                    if !self.record(joined, &mut tally).await {
                        break false;
                    }
                }
                None => break true,
            }
        };
        (tally.found, completed)
    }

    /// Waits `probe_spacing` between probes. `false` means the server is shutting down.
    async fn pause(&self, shutdown: &CancellationToken) -> bool {
        if self.probe_spacing.is_zero() {
            return !shutdown.is_cancelled();
        }
        tokio::select! {
            () = shutdown.cancelled() => false,
            () = sleep(self.probe_spacing) => true,
        }
    }

    /// Handles one finished probe. `false` means the sweep should stop.
    async fn record(&self, joined: Result<ProbeResult, JoinError>, tally: &mut Tally) -> bool {
        match joined {
            Ok((target, Ok(Some(mac)))) => {
                tally.errors_in_a_row = 0;
                tally.found.push(target);
                self.emit(DiscoveryUpdate::Found(Sighting {
                    mac,
                    ips: vec![IpAddr::V4(target)],
                    confirmed: true,
                    is_this_pc: false,
                }))
                .await
            }
            Ok((_, Ok(None))) => {
                tally.errors_in_a_row = 0;
                true
            }
            Ok((_, Err(error))) => Self::note_error(tally, &error),
            Err(error) => Self::note_error(tally, &error),
        }
    }

    /// Counts a failed probe. `false` once too many failed in a row.
    fn note_error(tally: &mut Tally, error: &dyn std::fmt::Display) -> bool {
        tally.errors_in_a_row += 1;
        tracing::debug!(%error, "address probe failed");
        if tally.errors_in_a_row >= MAX_ERRORS_IN_A_ROW {
            tracing::warn!(%error, "network search stopped: probes keep failing");
            false
        } else {
            true
        }
    }

    /// Sends an update to the monitor. `false` when the monitor is gone.
    async fn emit(&self, update: DiscoveryUpdate) -> bool {
        self.updates.send(update).await.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use spiderred_core::api::AdapterKind;
    use spiderred_core::fake::FakeNetSource;
    use spiderred_core::host::Host;
    use spiderred_core::lan::http::HttpUrl;
    use spiderred_store::Store;

    use super::*;
    use crate::auth::ApiToken;
    use crate::clock::Clock;
    use crate::home_network::Accepted;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn config() -> ServerConfig {
        ServerConfig {
            sweep_interval: Duration::from_hours(1),
            probe_spacing: Duration::ZERO,
            ..ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap())
        }
    }

    fn network() -> RawNetwork {
        RawNetwork {
            interface_index: 16,
            adapter_name: "Ethernet".into(),
            adapter_description: "Test adapter".into(),
            kind: AdapterKind::Ethernet,
            mac: MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]),
            local_ips: vec!["192.168.1.57".parse().unwrap()],
            ipv4_prefix_len: Some(24),
            gateways: vec!["192.168.1.1".parse().unwrap()],
            dns_servers: vec!["192.168.1.1".parse().unwrap()],
            ipv6_prefixes: Vec::new(),
        }
    }

    fn endpoint() -> WanEndpoint {
        WanEndpoint {
            url: HttpUrl {
                host: "192.168.1.1".parse().unwrap(),
                port: 5000,
                path: "/ctl/IPConn".into(),
            },
            service_type: "urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1".into(),
        }
    }

    const HOME_ROUTER: MacAddress = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
    const OTHER_ROUTER: MacAddress = MacAddress::new([0x10, 0x20, 0x30, 0x40, 0x50, 0x60]);

    struct Rig {
        source: Arc<FakeNetSource>,
        store: Arc<Store>,
        home: Arc<HomeNetwork>,
        sweeper: Sweeper,
        settings: watch::Sender<Settings>,
        wan: watch::Receiver<Option<WanEndpoint>>,
        updates: mpsc::Receiver<DiscoveryUpdate>,
    }

    fn rig(discovery_enabled: bool) -> Rig {
        let source = Arc::new(FakeNetSource::new());
        source.set_network(Some(network()));
        let (settings_tx, settings_rx) = watch::channel(Settings {
            discovery_enabled,
            ..Settings::default()
        });
        let (updates_tx, updates_rx) = mpsc::channel(UPDATE_BACKLOG);
        let (wan_tx, wan_rx) = watch::channel(None);
        let store = Arc::new(Store::open_in_memory().unwrap());
        let home = Arc::new(HomeNetwork::new(
            &Host::in_process(Arc::clone(&source)),
            Arc::clone(&store),
            Clock::system(),
        ));
        let sweeper = Sweeper::new(
            Arc::clone(&source) as _,
            Arc::clone(&source) as _,
            settings_rx,
            updates_tx,
            wan_tx,
            Arc::clone(&home),
            &config(),
        );
        Rig {
            source,
            store,
            home,
            sweeper,
            settings: settings_tx,
            wan: wan_rx,
            updates: updates_rx,
        }
    }

    #[tokio::test]
    async fn does_not_wake_the_traffic_poller_when_the_router_is_found_again() {
        let mut rig = rig(true);
        rig.sweeper.publish_wan(Some(endpoint())).await;
        assert!(rig.wan.has_changed().unwrap());
        rig.wan.borrow_and_update();

        rig.sweeper.publish_wan(Some(endpoint())).await;

        assert!(
            !rig.wan.has_changed().unwrap(),
            "the same router must not look like a new one"
        );
    }

    #[tokio::test]
    async fn tells_the_traffic_poller_when_the_router_changes() {
        let mut rig = rig(true);
        rig.sweeper.publish_wan(Some(endpoint())).await;
        rig.wan.borrow_and_update();
        let mut other = endpoint();
        other.url.port = 5001;

        rig.sweeper.publish_wan(Some(other.clone())).await;

        assert!(rig.wan.has_changed().unwrap());
        assert_eq!(*rig.wan.borrow(), Some(other));
    }

    /// Waits for the next update that is not about the home network, or `None` if nothing comes
    /// in a short while.
    async fn next(updates: &mut mpsc::Receiver<DiscoveryUpdate>) -> Option<DiscoveryUpdate> {
        loop {
            let update = tokio::time::timeout(Duration::from_millis(300), updates.recv())
                .await
                .ok()
                .flatten();
            if !matches!(update, Some(DiscoveryUpdate::Elsewhere(_))) {
                return update;
            }
        }
    }

    /// Everything the sweeper has sent so far.
    fn sent(updates: &mut mpsc::Receiver<DiscoveryUpdate>) -> Vec<DiscoveryUpdate> {
        std::iter::from_fn(|| updates.try_recv().ok()).collect()
    }

    fn router_answers_with(source: &FakeNetSource, mac: MacAddress) {
        source.set_arp_replies(std::collections::HashMap::from([(
            "192.168.1.1".parse().unwrap(),
            mac,
        )]));
    }

    #[tokio::test]
    async fn remembers_the_router_of_the_first_network_it_searches() {
        let mut rig = rig(true);
        router_answers_with(&rig.source, HOME_ROUTER);

        rig.sweeper.sweep_once(&CancellationToken::new()).await;

        assert_eq!(rig.store.home_gateway().unwrap(), Some(HOME_ROUTER));
        let updates = sent(&mut rig.updates);
        assert!(
            updates
                .iter()
                .any(|update| matches!(update, DiscoveryUpdate::Started)),
            "the first network is searched"
        );
        assert!(matches!(updates[0], DiscoveryUpdate::Elsewhere(false)));
    }

    #[tokio::test]
    async fn searches_a_network_whose_router_cannot_be_asked_when_no_home_is_remembered_yet() {
        let mut rig = rig(true);

        rig.sweeper.sweep_once(&CancellationToken::new()).await;

        assert_eq!(
            rig.store.home_gateway().unwrap(),
            None,
            "nothing to remember"
        );
        assert!(
            sent(&mut rig.updates)
                .iter()
                .any(|update| matches!(update, DiscoveryUpdate::Started))
        );
    }

    #[tokio::test]
    async fn does_not_search_a_network_with_another_router_than_home() {
        let mut rig = rig(true);
        rig.store
            .set_home_gateway(HOME_ROUTER, Timestamp::now())
            .unwrap();
        router_answers_with(&rig.source, OTHER_ROUTER);
        rig.sweeper.publish_wan(Some(endpoint())).await;
        rig.wan.borrow_and_update();

        rig.sweeper.sweep_once(&CancellationToken::new()).await;

        let updates = sent(&mut rig.updates);
        assert!(
            matches!(updates.first(), Some(DiscoveryUpdate::Elsewhere(true))),
            "the screen is told: {updates:?}"
        );
        assert!(
            !updates
                .iter()
                .any(|update| matches!(update, DiscoveryUpdate::Started)),
            "no search starts"
        );
        assert_eq!(
            rig.source.probed(),
            vec!["192.168.1.1".parse::<Ipv4Addr>().unwrap()],
            "only the router is asked who it is"
        );
        assert_eq!(
            *rig.wan.borrow(),
            None,
            "the router of the other network is left alone"
        );
        assert_eq!(rig.store.home_gateway().unwrap(), Some(HOME_ROUTER));
    }

    #[tokio::test]
    async fn waits_when_the_router_does_not_answer_and_a_home_is_remembered() {
        let mut rig = rig(true);
        rig.store
            .set_home_gateway(HOME_ROUTER, Timestamp::now())
            .unwrap();

        rig.sweeper.sweep_once(&CancellationToken::new()).await;

        assert!(
            sent(&mut rig.updates).is_empty(),
            "nothing is said and nothing is searched"
        );
    }

    #[tokio::test]
    async fn searches_again_once_the_person_says_the_network_is_theirs() {
        let rig = rig(true);
        rig.store
            .set_home_gateway(HOME_ROUTER, Timestamp::now())
            .unwrap();
        router_answers_with(&rig.source, OTHER_ROUTER);
        let Rig {
            home,
            store,
            sweeper,
            mut updates,
            ..
        } = rig;
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(sweeper.run(shutdown.clone()));
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(2), updates.recv()).await,
            Ok(Some(DiscoveryUpdate::Elsewhere(true)))
        ));

        assert_eq!(home.accept().await.unwrap(), Accepted::Done);

        assert_eq!(store.home_gateway().unwrap(), Some(OTHER_ROUTER));
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(2), updates.recv()).await,
            Ok(Some(DiscoveryUpdate::Elsewhere(false)))
        ));
        assert!(matches!(
            next(&mut updates).await,
            Some(DiscoveryUpdate::Started)
        ));
        shutdown.cancel();
        task.await.unwrap();
    }

    #[tokio::test]
    async fn searches_again_when_the_person_presses_search_now() {
        let rig = rig(true);
        let Rig {
            home,
            sweeper,
            mut updates,
            ..
        } = rig;
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(sweeper.run(shutdown.clone()));
        // The first search starts at once. The next one is an hour away.
        while !matches!(
            next(&mut updates).await,
            Some(DiscoveryUpdate::Ended { .. }) | None
        ) {}
        assert!(
            next(&mut updates).await.is_none(),
            "nothing starts a search by itself"
        );

        assert_eq!(home.search_now.ask(), Ok(()));

        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(2), updates.recv()).await,
            Ok(Some(DiscoveryUpdate::Elsewhere(false)))
        ));
        assert!(matches!(
            next(&mut updates).await,
            Some(DiscoveryUpdate::Started)
        ));
        shutdown.cancel();
        task.await.unwrap();
    }

    #[tokio::test]
    async fn cannot_make_a_network_home_when_its_router_does_not_answer() {
        let rig = rig(true);

        assert_eq!(rig.home.accept().await.unwrap(), Accepted::RouterUnknown);

        assert_eq!(rig.store.home_gateway().unwrap(), None);
    }

    #[tokio::test]
    async fn does_not_search_again_when_another_setting_changes() {
        let rig = rig(true);
        let Rig {
            sweeper,
            settings,
            mut updates,
            ..
        } = rig;
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(sweeper.run(shutdown.clone()));
        // The first search starts at once, because search is on.
        assert!(matches!(
            next(&mut updates).await,
            Some(DiscoveryUpdate::Started)
        ));
        while !matches!(
            next(&mut updates).await,
            Some(DiscoveryUpdate::Ended { .. }) | None
        ) {}

        settings.send_modify(|settings| settings.notify_new_devices = false);

        assert!(
            next(&mut updates).await.is_none(),
            "an unrelated setting must not start a sweep"
        );
        shutdown.cancel();
        task.await.unwrap();
    }

    #[tokio::test]
    async fn stops_asking_for_names_when_search_is_switched_off_during_the_search() {
        let rig = rig(true);
        let Rig {
            source,
            sweeper,
            settings,
            mut updates,
            ..
        } = rig;
        // One device answers, so it would be asked for its name over NetBIOS and DNS too.
        source.set_arp_replies(std::collections::HashMap::from([(
            "192.168.1.20".parse().unwrap(),
            MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]),
        )]));
        // Every question takes a while to be answered, like on a real network.
        let asked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = Arc::clone(&asked);
        source.set_udp_responder(move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(300));
            Vec::new()
        });
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(sweeper.run(shutdown.clone()));
        while !asked.load(std::sync::atomic::Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        settings.send_modify(|settings| settings.discovery_enabled = false);

        let ended = tokio::time::timeout(Duration::from_secs(1), async {
            while let Some(update) = updates.recv().await {
                if matches!(update, DiscoveryUpdate::Ended { .. }) {
                    return true;
                }
            }
            false
        })
        .await;
        assert_eq!(ended, Ok(true), "the search must end at once");
        let asked_later = source
            .udp_sent()
            .iter()
            .any(|query| matches!(query.target.port(), 137 | 53));
        assert!(!asked_later, "no more names are asked for");
        shutdown.cancel();
        task.await.unwrap();
    }

    /// The router answers and is the home router, so a search starts.
    fn at_home(rig: &Rig) {
        router_answers_with(&rig.source, HOME_ROUTER);
        rig.store
            .set_home_gateway(HOME_ROUTER, Timestamp::now())
            .unwrap();
    }

    #[tokio::test]
    async fn gives_up_when_five_probes_in_a_row_fail() {
        let mut rig = rig(true);
        at_home(&rig);
        // The router answers (the first probe), then the adapter is gone.
        rig.source.fail_arp_probes_after(1);

        rig.sweeper.sweep_once(&CancellationToken::new()).await;

        let probed = rig.source.probed().len();
        assert!(
            probed < 30,
            "the search must stop after a few failures, not go through all 254 addresses: {probed}"
        );
        let ended = sent(&mut rig.updates)
            .into_iter()
            .filter_map(|update| match update {
                DiscoveryUpdate::Ended { completed, .. } => Some(completed),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(ended, [false], "the search ended and says it was cut short");
    }

    #[tokio::test]
    async fn stops_between_two_probes_when_the_server_shuts_down() {
        let mut rig = rig(true);
        at_home(&rig);
        rig.sweeper.probe_spacing = Duration::from_millis(40);
        let shutdown = CancellationToken::new();
        let token = shutdown.clone();
        let mut updates = rig.updates;
        let source = Arc::clone(&rig.source);
        let mut sweeper = rig.sweeper;
        let task = tokio::spawn(async move { sweeper.sweep_once(&token).await });
        while !matches!(updates.recv().await, Some(DiscoveryUpdate::Started)) {}

        shutdown.cancel();

        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("the search must stop at once")
            .unwrap();
        assert!(
            source.probed().len() < 100,
            "most of the 254 addresses were not asked"
        );
        let last = std::iter::from_fn(|| updates.try_recv().ok()).last();
        assert!(matches!(
            last,
            Some(DiscoveryUpdate::Ended {
                completed: false,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn does_not_search_when_the_network_cannot_be_read_or_is_not_there() {
        let mut rig = rig(true);
        at_home(&rig);

        rig.source.set_failing(true);
        rig.sweeper.sweep_once(&CancellationToken::new()).await;
        rig.source.set_failing(false);
        rig.source.set_network(None);
        rig.sweeper.sweep_once(&CancellationToken::new()).await;

        assert!(sent(&mut rig.updates).is_empty());
        assert!(rig.source.probed().is_empty());
    }

    #[tokio::test]
    async fn says_the_router_does_not_share_at_once_when_it_never_did() {
        let mut rig = rig(true);

        rig.sweeper.publish_wan(None).await;

        assert!(matches!(
            sent(&mut rig.updates).as_slice(),
            [DiscoveryUpdate::Traffic(TrafficReport::Unavailable)]
        ));
        assert!(rig.wan.borrow().is_none());
    }

    #[tokio::test]
    async fn needs_two_searches_without_the_router_before_it_counts_as_gone() {
        let mut rig = rig(true);
        rig.sweeper.publish_wan(Some(endpoint())).await;

        rig.sweeper.publish_wan(None).await;
        assert!(
            rig.wan.borrow().is_some(),
            "one lost answer does not flip the screen"
        );
        rig.sweeper.publish_wan(Some(endpoint())).await;
        rig.sweeper.publish_wan(None).await;
        assert!(
            rig.wan.borrow().is_some(),
            "the count starts again after the router answered"
        );

        rig.sweeper.publish_wan(None).await;

        assert!(rig.wan.borrow().is_none());
        assert!(
            sent(&mut rig.updates).iter().any(|update| matches!(
                update,
                DiscoveryUpdate::Traffic(TrafficReport::Unavailable)
            ))
        );
    }

    #[tokio::test]
    async fn searches_when_search_is_switched_on() {
        let rig = rig(false);
        let Rig {
            sweeper,
            settings,
            mut updates,
            ..
        } = rig;
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(sweeper.run(shutdown.clone()));
        assert!(next(&mut updates).await.is_none());

        settings.send_modify(|settings| settings.discovery_enabled = true);

        assert!(matches!(
            next(&mut updates).await,
            Some(DiscoveryUpdate::Started)
        ));
        shutdown.cancel();
        task.await.unwrap();
    }
}
