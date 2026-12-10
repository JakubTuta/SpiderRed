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
use spiderred_core::net_source::{LanProbe, NetReader, NetSourceError, TcpLimits};
use tokio::sync::{mpsc, watch};
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::sweeper::{DiscoveryUpdate, TrafficReport};
use crate::task::{TaskFailure, blocking};

/// After this many failed readings in a row the router is treated as not sharing, until the next
/// search finds its address again.
const MAX_FAILURES: u32 = 3;
/// The whole of one request (ADR-017).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
/// A counter answer is tiny. Anything bigger is not one.
const MAX_ANSWER_BYTES: usize = 16 * 1024;

/// Reads the router's counters on a timer.
pub(crate) struct HomeTrafficPoller {
    reader: Arc<dyn NetReader>,
    probe: Arc<dyn LanProbe>,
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
        reader: Arc<dyn NetReader>,
        probe: Arc<dyn LanProbe>,
        settings: watch::Receiver<Settings>,
        endpoint: watch::Receiver<Option<WanEndpoint>>,
        updates: mpsc::Sender<DiscoveryUpdate>,
        config: &ServerConfig,
    ) -> Self {
        Self {
            reader,
            probe,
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

        let reader = Arc::clone(&self.reader);
        let probe = Arc::clone(&self.probe);
        let read =
            blocking(move || read_counters(reader.as_ref(), probe.as_ref(), &endpoint)).await;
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
                let report = if let Some(passed) = passed {
                    let speed = passed.rate();
                    self.last_rate = Some(speed);
                    TrafficReport::Rate(
                        HomeTraffic {
                            download_bytes_per_sec: speed.download_bytes_per_sec,
                            upload_bytes_per_sec: speed.upload_bytes_per_sec,
                            measured_at: counters.at,
                        },
                        passed,
                    )
                } else {
                    self.last_rate = None;
                    TrafficReport::Working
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

/// Why the router's counters could not be read.
#[derive(Debug, thiserror::Error)]
enum CounterError {
    #[error(transparent)]
    Source(#[from] NetSourceError),
    #[error("the counter address is not the router")]
    NotTheRouter,
    #[error("the answer is not HTTP")]
    NotHttp,
    #[error("the answer has no counter")]
    NoCounter,
}

impl TaskFailure for CounterError {
    fn task_failed() -> Self {
        Self::Source(NetSourceError::TaskFailed)
    }
}

/// Reads both counters from the router. Blocks.
///
/// The address is checked against the current network again, so a router that changed since the
/// search (or a description that lied) never gets a request.
fn read_counters(
    reader: &dyn NetReader,
    probe: &dyn LanProbe,
    endpoint: &WanEndpoint,
) -> Result<(u64, u64), CounterError> {
    let net = reader.network()?.ok_or(NetSourceError::Offline)?;
    let target = endpoint.url.address();
    if !net.gateways.contains(&IpAddr::V4(endpoint.url.host)) || !allowed_tcp_target(target, &net) {
        return Err(CounterError::NotTheRouter);
    }

    let limits = TcpLimits {
        timeout: REQUEST_TIMEOUT,
        max_bytes: MAX_ANSWER_BYTES,
    };
    let read = |counter: Counter| -> Result<u64, CounterError> {
        let answer = probe.tcp_exchange(target, &counter_request(endpoint, counter), limits)?;
        let response = http::parse_response(&answer).ok_or(CounterError::NotHttp)?;
        parse_counter(&response, counter).ok_or(CounterError::NoCounter)
    };
    Ok((read(Counter::Received)?, read(Counter::Sent)?))
}

#[cfg(test)]
mod tests {
    use spiderred_core::api::AdapterKind;
    use spiderred_core::fake::FakeNetSource;
    use spiderred_core::lan::http::HttpUrl;
    use spiderred_core::model::MacAddress;
    use spiderred_core::net_source::RawNetwork;

    use super::*;

    const ROUTER: &str = "192.168.1.1";

    fn network() -> RawNetwork {
        RawNetwork {
            interface_index: 16,
            adapter_name: "Ethernet".into(),
            adapter_description: "Test adapter".into(),
            kind: AdapterKind::Ethernet,
            mac: MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]),
            local_ips: vec!["192.168.1.57".parse().unwrap()],
            ipv4_prefix_len: Some(24),
            gateways: vec![ROUTER.parse().unwrap()],
            dns_servers: vec![ROUTER.parse().unwrap()],
            ipv6_prefixes: Vec::new(),
        }
    }

    fn endpoint(host: &str) -> WanEndpoint {
        WanEndpoint {
            url: HttpUrl {
                host: host.parse().unwrap(),
                port: 5000,
                path: "/ctl/IPConn".into(),
            },
            service_type: "urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1".into(),
        }
    }

    fn source_with(answer: Option<&'static str>) -> FakeNetSource {
        let source = FakeNetSource::new();
        source.set_network(Some(network()));
        source.set_tcp_responder(move |_, _| answer.map(|text| text.as_bytes().to_vec()));
        source
    }

    #[test]
    fn says_the_pc_is_offline_when_there_is_no_network() {
        let source = FakeNetSource::new();
        let error = read_counters(&source, &source, &endpoint(ROUTER)).unwrap_err();
        assert!(
            matches!(error, CounterError::Source(NetSourceError::Offline)),
            "{error:?}"
        );
    }

    #[test]
    fn refuses_an_address_that_is_not_the_router() {
        let source = source_with(Some("HTTP/1.1 200 OK\r\n\r\n"));
        let error = read_counters(&source, &source, &endpoint("192.168.1.99")).unwrap_err();
        assert!(matches!(error, CounterError::NotTheRouter), "{error:?}");
        assert!(source.tcp_sent().is_empty());
    }

    #[test]
    fn says_so_when_the_answer_is_not_http() {
        let source = source_with(Some("not http at all"));
        let error = read_counters(&source, &source, &endpoint(ROUTER)).unwrap_err();
        assert!(matches!(error, CounterError::NotHttp), "{error:?}");
    }

    #[test]
    fn says_so_when_the_answer_has_no_counter() {
        let source = source_with(Some("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"));
        let error = read_counters(&source, &source, &endpoint(ROUTER)).unwrap_err();
        assert!(matches!(error, CounterError::NoCounter), "{error:?}");
    }

    #[test]
    fn passes_on_the_error_when_the_router_does_not_answer() {
        let source = source_with(None);
        let error = read_counters(&source, &source, &endpoint(ROUTER)).unwrap_err();
        assert!(
            matches!(error, CounterError::Source(NetSourceError::NoAnswer { .. })),
            "{error:?}"
        );
    }
}
