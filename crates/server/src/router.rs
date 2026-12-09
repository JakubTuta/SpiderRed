//! The router connector (ADR-035): reads the list of devices from the router the person
//! connected, and only reads.
//!
//! Limits, all from the ADR:
//!
//! - It runs in the Windows Service only. The in-process backend never sends anything.
//! - A request goes only to the current default gateway, and only while the hardware address
//!   of that gateway is the one saved when the router was connected. Otherwise nothing is sent,
//!   so the password never reaches another network's router.
//! - One read a minute, 5 seconds at most, 256 KB at most.
//! - A refusal (401 or 403) stops all reading until somebody connects again, even after a
//!   restart, so the router does not lock the account. Three other failures in a row leave the
//!   router alone for ten minutes.
//! - What the router answered is never logged: other pages of a router's API carry passwords,
//!   and a wrong answer must not put them in a file.

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use spiderred_core::api::{ConnectorKind, RouterState};
use spiderred_core::discovery::allowed_tcp_target;
use spiderred_core::host::Host;
use spiderred_core::lan::http::MAX_ROUTER_BODY;
use spiderred_core::live::Resource;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{LanProbe, NetReader, RawNetwork, SecretBox, TcpLimits};
use spiderred_core::router::{self, Answer, RouterHost};
use spiderred_store::Store;
use tokio::sync::{Notify, broadcast, mpsc, watch};
use tokio::time::{Instant, MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::blocking::with_store;
use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::sweeper::{DiscoveryUpdate, RouterReport};

/// The whole of one request: connecting, sending and reading.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// The headers of an answer come on top of the body.
const HEADER_ALLOWANCE: usize = 16 * 1024;
/// After this many failed readings in a row the router is left alone for a while.
const MAX_FAILURES: u32 = 3;

/// How the connector is doing right now. Shared by the poller, which sets it, and the routes,
/// which read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RouterRuntime {
    pub(crate) state: RouterState,
    pub(crate) last_read_at: Option<Timestamp>,
    pub(crate) device_count: u32,
}

/// What the routes and the poller share.
#[derive(Clone)]
pub(crate) struct RouterHandle {
    runtime: Arc<watch::Sender<RouterRuntime>>,
    /// Wakes the poller after somebody connected or forgot the router.
    pub(crate) wake: Arc<Notify>,
}

impl RouterHandle {
    /// `in_service` is false for a backend that cannot keep a password (ADR-020).
    pub(crate) fn new(in_service: bool) -> Self {
        let state = if in_service {
            RouterState::NotConnected
        } else {
            RouterState::NeedsService
        };
        Self {
            runtime: Arc::new(
                watch::channel(RouterRuntime {
                    state,
                    last_read_at: None,
                    device_count: 0,
                })
                .0,
            ),
            wake: Arc::new(Notify::new()),
        }
    }

    pub(crate) fn current(&self) -> RouterRuntime {
        *self.runtime.borrow()
    }

    /// Replaces what is known. Returns whether it changed.
    pub(crate) fn set(&self, next: RouterRuntime) -> bool {
        self.runtime.send_if_modified(|current| {
            if *current == next {
                false
            } else {
                *current = next;
                true
            }
        })
    }
}

/// What came of one try to read the router.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// The list of devices.
    Hosts(Vec<RouterHost>),
    /// The router said no to the password.
    Refused,
    /// The saved password cannot be opened. Nothing was sent.
    SecretUnreadable,
    /// The router at the gateway is not the one that was connected. Nothing was sent.
    OtherRouter,
    /// The router did not answer, or there is no router to ask.
    Unreachable,
    /// The router answered with something that is not the list.
    NotWorking,
}

/// The router of the network this PC is on now.
pub(crate) struct Gateway {
    net: RawNetwork,
    address: Ipv4Addr,
    pub(crate) mac: MacAddress,
}

/// Finds the default gateway and its hardware address. Blocks.
pub(crate) fn find_gateway(reader: &dyn NetReader, probe: &dyn LanProbe) -> Option<Gateway> {
    let net = reader.network().ok()??;
    let address = net.gateway_v4()?;
    let mac = probe.arp_probe(address).ok()??;
    Some(Gateway { net, address, mac })
}

/// Asks the router for its list of devices once. Blocks. Never logs the answer.
pub(crate) fn ask(
    probe: &dyn LanProbe,
    gateway: &Gateway,
    kind: ConnectorKind,
    user: &str,
    password: &str,
) -> Outcome {
    let target = router::target(kind, gateway.address).address();
    if !allowed_tcp_target(target, &gateway.net) {
        return Outcome::Unreachable;
    }
    let request = router::request(kind, gateway.address, user, password);
    let limits = TcpLimits {
        timeout: REQUEST_TIMEOUT,
        max_bytes: MAX_ROUTER_BODY + HEADER_ALLOWANCE,
    };
    match probe.tcp_exchange(target, &request, limits) {
        Ok(bytes) => match router::read_answer(kind, &bytes) {
            Answer::Hosts(hosts) => Outcome::Hosts(hosts),
            Answer::Refused => Outcome::Refused,
            Answer::Unreadable => Outcome::NotWorking,
        },
        Err(error) => {
            tracing::debug!(%error, "the router did not answer");
            Outcome::Unreachable
        }
    }
}

/// Opens the saved password. Blocks.
fn open_password(secrets: &dyn SecretBox, sealed: &[u8]) -> Option<String> {
    String::from_utf8(secrets.unprotect_secret(sealed).ok()?).ok()
}

/// Reads the connected router's list on a timer.
pub(crate) struct RouterPoller {
    reader: Arc<dyn NetReader>,
    probe: Arc<dyn LanProbe>,
    /// `None` where this backend cannot keep a password: nothing is read (ADR-020).
    secrets: Option<Arc<dyn SecretBox>>,
    store: Arc<Store>,
    handle: RouterHandle,
    events: broadcast::Sender<Resource>,
    updates: mpsc::Sender<DiscoveryUpdate>,
    every: Duration,
    backoff: Duration,
    clock: Clock,
    failures: u32,
    parked_until: Option<Instant>,
    /// The monitor was told a list, and not yet told that it is gone.
    reported: bool,
    /// When the connection that is being read was made. A new one starts over.
    connected_at: Option<Timestamp>,
}

impl RouterPoller {
    pub(crate) fn new(
        host: &Host,
        store: Arc<Store>,
        handle: RouterHandle,
        events: broadcast::Sender<Resource>,
        updates: mpsc::Sender<DiscoveryUpdate>,
        config: &ServerConfig,
    ) -> Self {
        Self {
            reader: Arc::clone(&host.reader),
            probe: Arc::clone(&host.probe),
            secrets: host
                .service
                .as_ref()
                .map(|service| Arc::clone(&service.secrets)),
            store,
            handle,
            events,
            updates,
            every: config.router_interval,
            backoff: config.router_backoff,
            clock: config.clock.clone(),
            failures: 0,
            parked_until: None,
            reported: false,
            connected_at: None,
        }
    }

    /// Reads on every tick, and right away when somebody connects or forgets the router, until
    /// `shutdown` is cancelled.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = interval(self.every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let wake = Arc::clone(&self.handle.wake);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => self.poll_once().await,
                () = wake.notified() => self.poll_once().await,
            }
        }
        tracing::debug!("router poller stopped");
    }

    /// Reads the router once, if one is connected and it is safe to, and tells the monitor and
    /// the routes what came of it.
    pub(crate) async fn poll_once(&mut self) {
        let Some(secrets) = self.secrets.clone() else {
            self.set(RouterState::NeedsService, None, 0);
            return;
        };
        let loaded = with_store(&self.store, |store| {
            Ok((store.router_connection()?, store.router_password_sealed()?))
        })
        .await;
        let (connection, sealed) = match loaded {
            Ok((Some(connection), Some(sealed))) => (connection, sealed),
            Ok(_) => {
                self.connected_at = None;
                self.drop_list().await;
                self.set(RouterState::NotConnected, None, 0);
                return;
            }
            Err(error) => {
                tracing::debug!(%error, "could not read the saved router");
                return;
            }
        };
        if self.connected_at != Some(connection.created) {
            // A router was connected, or another one: start over.
            self.connected_at = Some(connection.created);
            self.failures = 0;
            self.parked_until = None;
            self.drop_list().await;
        }
        if connection.refused {
            self.drop_list().await;
            self.set(RouterState::WrongPassword, None, 0);
            return;
        }
        if self
            .parked_until
            .is_some_and(|until| Instant::now() < until)
        {
            return;
        }

        let reader = Arc::clone(&self.reader);
        let probe = Arc::clone(&self.probe);
        let outcome = tokio::task::spawn_blocking(move || {
            let Some(gateway) = find_gateway(reader.as_ref(), probe.as_ref()) else {
                return Outcome::Unreachable;
            };
            if gateway.mac != connection.router_mac {
                return Outcome::OtherRouter;
            }
            let Some(password) = open_password(secrets.as_ref(), &sealed) else {
                return Outcome::SecretUnreadable;
            };
            ask(
                probe.as_ref(),
                &gateway,
                connection.connector,
                &connection.user,
                &password,
            )
        })
        .await
        .unwrap_or(Outcome::NotWorking);
        self.apply(outcome).await;
    }

    async fn apply(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Hosts(hosts) => {
                self.failures = 0;
                self.parked_until = None;
                let count = u32::try_from(hosts.len()).unwrap_or(u32::MAX);
                let first = !self.reported;
                self.reported = true;
                self.send(RouterReport::Hosts { hosts, first }).await;
                self.set(RouterState::Working, Some(self.clock.now()), count);
            }
            Outcome::Refused => {
                // No more tries until somebody connects again, even after a restart.
                match with_store(&self.store, Store::mark_router_refused).await {
                    Ok(()) => {}
                    Err(error) => tracing::warn!(%error, "could not note that the router said no"),
                }
                tracing::info!("the router did not accept the saved password; not asking again");
                self.drop_list().await;
                self.set(RouterState::WrongPassword, None, 0);
            }
            Outcome::OtherRouter => {
                self.drop_list().await;
                self.set(RouterState::OtherRouter, None, 0);
            }
            // Not the router's doing, so nothing is parked for good: the password may open again.
            // Asking costs nothing, because nothing is sent to the router.
            Outcome::SecretUnreadable => {
                self.drop_list().await;
                self.set(RouterState::SecretUnreadable, None, 0);
            }
            Outcome::Unreachable | Outcome::NotWorking => {
                let state = if matches!(outcome, Outcome::NotWorking) {
                    RouterState::NotWorking
                } else {
                    RouterState::Unreachable
                };
                self.failures += 1;
                if self.failures >= MAX_FAILURES {
                    tracing::info!("the router does not answer; leaving it alone for a while");
                    self.parked_until = Some(Instant::now() + self.backoff);
                    self.drop_list().await;
                }
                let before = self.handle.current();
                self.set(state, before.last_read_at, before.device_count);
            }
        }
    }

    /// Tells the monitor that the list is gone, if it was told one.
    async fn drop_list(&mut self) {
        if self.reported {
            self.reported = false;
            self.send(RouterReport::Cleared).await;
        }
    }

    fn set(&self, state: RouterState, last_read_at: Option<Timestamp>, device_count: u32) {
        let next = RouterRuntime {
            state,
            last_read_at,
            device_count,
        };
        if self.handle.set(next) {
            // Nobody listening is normal.
            let _ = self.events.send(Resource::Router);
        }
    }

    async fn send(&self, report: RouterReport) {
        // The monitor being gone means the server is shutting down.
        let _ = self.updates.send(DiscoveryUpdate::Router(report)).await;
    }
}
