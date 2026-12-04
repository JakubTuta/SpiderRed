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
use spiderred_core::discovery::{DeviceHint, sweep_targets};
use spiderred_core::home_traffic::Moved;
use spiderred_core::lan::upnp::WanEndpoint;
use spiderred_core::model::{IpScope, MacAddress, ip_scope};
use spiderred_core::net_source::{NetSource, NetSourceError, RawNetwork};
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinError, JoinSet};
use tokio::time::{MissedTickBehavior, interval, sleep};
use tokio_util::sync::CancellationToken;

use crate::config::ServerConfig;
use crate::namer::Namer;

/// Room for every update of one sweep (at most 1024 addresses answer) plus its start and end.
pub(crate) const UPDATE_BACKLOG: usize = 2048;

/// A sweep stops when this many probes in a row fail with an error (not just "no answer").
const MAX_ERRORS_IN_A_ROW: u32 = 5;

/// What discovery tells the monitor.
#[derive(Debug)]
pub(crate) enum DiscoveryUpdate {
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

/// What the router connector tells the monitor (ADR-035).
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
    source: Arc<dyn NetSource>,
    settings: watch::Receiver<Settings>,
    updates: mpsc::Sender<DiscoveryUpdate>,
    namer: Namer,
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
        source: Arc<dyn NetSource>,
        settings: watch::Receiver<Settings>,
        updates: mpsc::Sender<DiscoveryUpdate>,
        wan: watch::Sender<Option<WanEndpoint>>,
        config: &ServerConfig,
    ) -> Self {
        Self {
            namer: Namer::new(Arc::clone(&source), config),
            wan,
            wan_misses: 0,
            source,
            settings,
            updates,
            sweep_interval: config.sweep_interval,
            probe_spacing: config.probe_spacing,
            max_in_flight: config.max_probes_in_flight.max(1),
        }
    }

    /// Sweeps right away when the setting is switched on, then every `sweep_interval`. Runs
    /// until `shutdown` is cancelled.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = interval(self.sweep_interval);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => self.sweep_once(&shutdown).await,
                changed = self.settings.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    if self.enabled() {
                        self.sweep_once(&shutdown).await;
                        tick.reset();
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
        if !self.emit(DiscoveryUpdate::Started).await {
            return;
        }
        tracing::info!(addresses = targets.len(), "searching the network");

        let (found, completed) = self.probe_all(targets, shutdown).await;
        tracing::info!(found = found.len(), completed, "network search finished");
        if completed && self.enabled() {
            let search = self.namer.collect(&network, &found, shutdown).await;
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

    /// Hands the router's counter address to the traffic poller. A router that was found
    /// before must be missed by two searches in a row before it counts as gone, because a single
    /// lost packet should not flip the screen.
    async fn publish_wan(&mut self, wan: Option<WanEndpoint>) {
        if wan.is_some() {
            self.wan_misses = 0;
            self.wan.send_replace(wan);
            return;
        }
        self.wan_misses += 1;
        let known_before = self.wan.borrow().is_some();
        if !known_before || self.wan_misses >= 2 {
            self.wan.send_replace(None);
            self.emit(DiscoveryUpdate::Traffic(TrafficReport::Unavailable))
                .await;
        }
    }

    fn enabled(&self) -> bool {
        self.settings.borrow().discovery_enabled
    }

    /// The current network and the addresses to ask in it. `None` when the network cannot be
    /// read or this PC is offline.
    async fn targets(&self) -> Option<(RawNetwork, Vec<Ipv4Addr>)> {
        let source = Arc::clone(&self.source);
        match tokio::task::spawn_blocking(move || source.network()).await {
            Ok(Ok(Some(network))) => {
                let targets = sweep_targets(&network);
                Some((network, targets))
            }
            Ok(Ok(None)) => None,
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not read the network before searching");
                None
            }
            Err(error) => {
                tracing::warn!(%error, "network read task failed before searching");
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
                    let source = Arc::clone(&self.source);
                    in_flight.spawn_blocking(move || (target, source.arp_probe(target)));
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
