//! Whole-home internet use: while "Search my network" is on and the router shares its byte
//! counters over UPnP, reads them every few seconds and reports the speed in between.
//!
//! Limited by ADR-017: only the router (the default gateway), only the standard "total bytes
//! received/sent" calls, one small request at a time, 3 seconds each.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use spiderred_core::api::{HomeTraffic, Settings};
use spiderred_core::discovery::allowed_tcp_target;
use spiderred_core::home_traffic::{Counters, Rate, moved};
use spiderred_core::lan::http;
use spiderred_core::lan::upnp::{Counter, WanEndpoint, counter_request, parse_counter};
use spiderred_core::net_source::{NetSource, TcpLimits};
use tokio::sync::{mpsc, watch};
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::sweeper::{DiscoveryUpdate, TrafficReport};

/// After this many failed readings in a row the router is treated as not sharing, until the next
/// search finds its address again.
const MAX_FAILURES: u32 = 3;
/// The whole of one request (ADR-017).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
/// A counter answer is tiny. Anything bigger is not one.
const MAX_ANSWER_BYTES: usize = 16 * 1024;

/// Reads the router's counters on a timer.
pub(crate) struct HomeTrafficPoller {
    source: Arc<dyn NetSource>,
    settings: watch::Receiver<Settings>,
    endpoint: watch::Receiver<Option<WanEndpoint>>,
    updates: mpsc::Sender<DiscoveryUpdate>,
    every: Duration,
    clock: Clock,
    previous: Option<Counters>,
    /// The speed measured last, which tells a wrap-around of a counter from a restart.
    last_rate: Option<Rate>,
    failures: u32,
    /// Too many failures: wait for the next search to find the router again.
    parked: bool,
    /// The monitor was told something other than "cleared".
    reported: bool,
}

impl HomeTrafficPoller {
    pub(crate) fn new(
        source: Arc<dyn NetSource>,
        settings: watch::Receiver<Settings>,
        endpoint: watch::Receiver<Option<WanEndpoint>>,
        updates: mpsc::Sender<DiscoveryUpdate>,
        config: &ServerConfig,
    ) -> Self {
        Self {
            source,
            settings,
            endpoint,
            updates,
            every: config.home_traffic_interval,
            clock: config.clock.clone(),
            previous: None,
            last_rate: None,
            failures: 0,
            parked: false,
            reported: false,
        }
    }

    /// Measures on every tick until `shutdown` is cancelled.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = interval(self.every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => self.measure_once().await,
                changed = self.endpoint.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    // A new search found the router again: start over.
                    self.previous = None;
                    self.last_rate = None;
                    self.failures = 0;
                    self.parked = false;
                }
            }
        }
        tracing::debug!("home traffic poller stopped");
    }

    /// Reads the counters once, if search is on and the router shares them, and tells the
    /// monitor what came of it.
    pub(crate) async fn measure_once(&mut self) {
        if !self.settings.borrow().discovery_enabled {
            self.previous = None;
            self.failures = 0;
            self.parked = false;
            if self.reported {
                self.reported = false;
                self.send(TrafficReport::Cleared).await;
            }
            return;
        }
        let endpoint = self.endpoint.borrow().clone();
        let Some(endpoint) = endpoint else {
            self.previous = None;
            return;
        };
        if self.parked {
            return;
        }

        let source = Arc::clone(&self.source);
        let read = tokio::task::spawn_blocking(move || read_counters(source.as_ref(), &endpoint))
            .await
            .unwrap_or_else(|error| Err(format!("background task failed: {error}")));
        match read {
            Ok((received, sent)) => {
                self.failures = 0;
                let counters = Counters {
                    received,
                    sent,
                    at: self.clock.now(),
                };
                let passed = self
                    .previous
                    .and_then(|before| moved(&before, &counters, self.last_rate.as_ref()));
                self.last_rate = passed.map(|passed| passed.rate());
                let report = match (passed, self.last_rate) {
                    (Some(passed), Some(speed)) => TrafficReport::Rate(
                        HomeTraffic {
                            download_bytes_per_sec: speed.download_bytes_per_sec,
                            upload_bytes_per_sec: speed.upload_bytes_per_sec,
                            measured_at: counters.at,
                        },
                        passed,
                    ),
                    _ => TrafficReport::Working,
                };
                self.previous = Some(counters);
                self.reported = true;
                self.send(report).await;
            }
            Err(error) => {
                self.failures += 1;
                tracing::debug!(%error, failures = self.failures, "could not read the router counters");
                if self.failures >= MAX_FAILURES {
                    tracing::info!(
                        "the router does not answer counter requests; giving up for now"
                    );
                    self.parked = true;
                    self.previous = None;
                    self.reported = true;
                    self.send(TrafficReport::Unavailable).await;
                }
            }
        }
    }

    async fn send(&self, report: TrafficReport) {
        // The monitor being gone means the server is shutting down.
        let _ = self.updates.send(DiscoveryUpdate::Traffic(report)).await;
    }
}

/// Reads both counters from the router. Blocks.
///
/// The address is checked against the current network again, so a router that changed since the
/// search (or a description that lied) never gets a request.
fn read_counters(source: &dyn NetSource, endpoint: &WanEndpoint) -> Result<(u64, u64), String> {
    let net = source
        .network()
        .map_err(|error| error.to_string())?
        .ok_or("this PC is offline")?;
    let target = endpoint.url.address();
    if !net.gateways.contains(&IpAddr::V4(endpoint.url.host)) || !allowed_tcp_target(target, &net) {
        return Err("the counter address is not the router".to_owned());
    }

    let limits = TcpLimits {
        timeout: REQUEST_TIMEOUT,
        max_bytes: MAX_ANSWER_BYTES,
    };
    let read = |counter: Counter| -> Result<u64, String> {
        let answer = source
            .tcp_exchange(target, &counter_request(endpoint, counter), limits)
            .map_err(|error| error.to_string())?;
        let response = http::parse_response(&answer).ok_or("the answer is not HTTP")?;
        parse_counter(&response, counter).ok_or_else(|| "the answer has no counter".to_owned())
    };
    Ok((read(Counter::Received)?, read(Counter::Sent)?))
}
