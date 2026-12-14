//! The DNS sensor (ADR-027): this PC listens for name lookups on the home network, passes each
//! one on to the name server it would use itself, and counts who asked for what.
//!
//! It is a relay, not a resolver. An answer goes back byte for byte, except for the message id.
//! If nothing answers, the device gets "server failure" at once, so it moves on to its backup
//! name server. A name that a rule blocks is answered at once, without asking anyone (ADR-032).
//! Whatever goes wrong here, the rest of SpiderRed keeps working.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use spiderred_core::api::{
    AlertLink, DnsCoverage, DnsSensorChecks, DnsSensorProblem, DnsSensorState, DnsSensorStatus,
    Settings,
};
use spiderred_core::dns_sensor::{
    InFlight, LookupTally, MAX_TCP_CONNECTIONS, MAX_TCP_PER_CLIENT, SELF_TEST_NAME, backup_address,
    checks, listen_address, may_ask, upstreams,
};
use spiderred_core::lan::dns::{
    QueryType, blocked_answer, build_query, cname_targets, first_question, nxdomain_for,
    parse_header, parse_message, servfail_for, set_id,
};
use spiderred_core::live::Resource;
use spiderred_core::net_source::{DnsHost, DnsListener, HostFacts, NetReader, RawNetwork};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, interval, sleep, timeout, timeout_at};
use tokio_util::sync::CancellationToken;

use crate::alert_log::AlertLog;
use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::feed::FeedLog;
use crate::name_filter::FilterLink;
use crate::task::blocking;

/// The biggest UDP lookup that is read. Devices send 512 bytes, or about 1232 with EDNS.
const UDP_QUERY_BYTES: usize = 4096;

/// What Windows reports when a datagram does not fit the buffer (`WSAEMSGSIZE`). The datagram is
/// gone, so the next read is a new one.
const WSAEMSGSIZE: i32 = 10040;

/// A device that keeps sending datagrams that are too big is mentioned in the log this often.
const OVERSIZED_LOG_EVERY: Duration = Duration::from_secs(60);

/// The biggest answer that is read from a name server.
const ANSWER_BYTES: usize = 65_535;

/// How often the numbers on the status are refreshed. The network and the ports are looked at
/// less often (see [`ServerConfig::dns_check_interval`]).
const REFRESH: Duration = Duration::from_secs(2);

/// How long a count of lookups is kept for "lookups in the last hour".
const HOUR: Duration = Duration::from_hours(1);

/// How often a sample of the lookup count is taken for that.
const SAMPLE_EVERY: Duration = Duration::from_secs(30);

/// The longest stretch that counts as listened between two looks at the status. A longer gap
/// means the PC was asleep, and the sensor heard nothing.
const MAX_LISTEN_STEP: Duration = Duration::from_secs(10);

/// After this many self-tests in a row without an answer the ports are opened again.
const SELF_TESTS_BEFORE_RESTART: u32 = 2;

/// What the relay tasks need to know about this PC's network, kept up to date by the sensor.
struct Policy {
    net: RawNetwork,
    upstreams: Vec<Ipv4Addr>,
}

/// What every relay task shares.
struct Shared {
    policy: watch::Receiver<Arc<Policy>>,
    filter: FilterLink,
    feed: Arc<FeedLog>,
    tally: Arc<Mutex<LookupTally>>,
    in_flight: Arc<Mutex<InFlight>>,
    lookups: AtomicU64,
    clock: Clock,
    lookup_budget: Duration,
    hedge_delay: Duration,
    tcp_idle: Duration,
    upstream_addresses: Vec<SocketAddr>,
}

impl Shared {
    fn allows(&self, source: IpAddr) -> bool {
        let policy = Arc::clone(&self.policy.borrow());
        may_ask(source, &policy.net, &policy.upstreams)
    }

    /// Counts a lookup of `name` that `client` sent, and tells the feed. The test name is not
    /// counted as a lookup. `blocked` says a rule or a list answered it with nothing.
    fn count_lookup(&self, client: IpAddr, name: &str, blocked: bool) {
        let counted = !name.eq_ignore_ascii_case(SELF_TEST_NAME);
        if counted {
            self.feed.device_lookup(client, name, blocked);
        }
        let mut tally = self.tally.lock().unwrap_or_else(PoisonError::into_inner);
        if blocked {
            tally.record_blocked(client, name, self.clock.now());
        } else {
            tally.record(client, name, self.clock.now());
        }
        drop(tally);
        if counted {
            self.lookups.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The answer for a name that is blocked, when the filter blocks it. The filter is asked
    /// first and nothing waits for it. If the answer cannot be built the lookup goes on as if
    /// nothing was blocked, so a fault here never costs a lookup.
    fn blocked_reply(&self, client: IpAddr, query: &[u8], name: &str) -> Option<Vec<u8>> {
        let verdict = self.filter.judge(client, name);
        let reply = verdict
            .is_blocked()
            .then(|| blocked_answer(query))
            .flatten();
        if verdict.is_blocked() && reply.is_none() {
            return None;
        }
        self.filter.count(&verdict);
        reply
    }

    /// The answer for a lookup whose answer, `reply`, leads through an alias (CNAME) to a blocked
    /// name: a site can hide an ad server behind a name of its own. `None` when nothing is
    /// blocked, and then `reply` goes back as it is. Like [`Shared::blocked_reply`], a fault here
    /// never costs a lookup.
    fn cloaked_reply(
        &self,
        client: IpAddr,
        query: &[u8],
        name: &str,
        reply: &[u8],
    ) -> Option<Vec<u8>> {
        if self.filter.is_idle() {
            return None;
        }
        let targets = cname_targets(reply);
        if targets.is_empty() {
            return None;
        }
        let verdict = self.filter.judge_aliases(client, name, &targets);
        let blocked = verdict
            .is_blocked()
            .then(|| blocked_answer(query))
            .flatten();
        if verdict.is_blocked() && blocked.is_none() {
            return None;
        }
        self.filter.count(&verdict);
        blocked
    }

    /// The name servers to ask, in order, each once.
    fn destinations(&self, upstreams: &[Ipv4Addr]) -> Vec<SocketAddr> {
        let wanted = if self.upstream_addresses.is_empty() {
            upstreams
                .iter()
                .map(|upstream| SocketAddr::V4(SocketAddrV4::new(*upstream, 53)))
                .collect()
        } else {
            self.upstream_addresses.clone()
        };
        let mut unique: Vec<SocketAddr> = Vec::with_capacity(wanted.len());
        for address in wanted {
            if !unique.contains(&address) {
                unique.push(address);
            }
        }
        unique
    }
}

/// The open ports and the tasks that serve them.
struct Running {
    address: Ipv4Addr,
    /// Where this PC's own ports are, for the self-test.
    udp_addr: SocketAddr,
    cancel: CancellationToken,
    tasks: JoinSet<()>,
}

/// Opens and closes the DNS sensor as the setting and the network say, and reports how it is
/// doing.
pub(crate) struct DnsSensor {
    reader: Arc<dyn NetReader>,
    /// The ports, the firewall and the facts. `None` where this backend cannot run a name server
    /// (ADR-020).
    dns: Option<Arc<dyn DnsHost>>,
    settings: watch::Receiver<Settings>,
    status: Arc<watch::Sender<DnsSensorStatus>>,
    events: broadcast::Sender<Resource>,
    alerts: AlertLog,
    clock: Clock,
    check_interval: Duration,
    self_test_interval: Duration,
    shared: Arc<Shared>,
    policy: watch::Sender<Arc<Policy>>,
    running: Option<Running>,
    firewall: Firewall,
    last_self_test: Option<Instant>,
    self_test_failures: u32,
    answering: Option<bool>,
    checked_at: Option<Timestamp>,
    upstream_failing: bool,
    /// The sensor has been running, so a stop is news.
    was_running: bool,
    samples: VecDeque<(Timestamp, u64)>,
    last_lookup_at: Option<Timestamp>,
    /// What the last check found, for the status.
    last_check: Check,
    last_problem: Option<DnsSensorProblem>,
    /// When the status was refreshed last, to measure how long the sensor listened.
    last_refresh: Instant,
}

/// Whether the firewall rules of the sensor may be there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Firewall {
    /// Nothing is known since the service started. A crash may have left the rules.
    Unknown,
    /// They were added, or an attempt may have added some.
    Open,
    /// They were removed.
    Closed,
}

/// What one look at the network found.
#[derive(Default)]
struct Check {
    address: Option<Ipv4Addr>,
    backup: Option<Ipv4Addr>,
    upstreams: Vec<Ipv4Addr>,
    checks: DnsSensorChecks,
}

impl DnsSensor {
    /// Counts a lookup as if `client` had sent it. For tests: the real sensor counts what
    /// arrives on its ports.
    pub(crate) fn count_lookup(&self, client: IpAddr, name: &str, blocked: bool) {
        self.shared.count_lookup(client, name, blocked);
    }

    /// What the relay counted since the monitor took it last. The monitor saves it with the
    /// history.
    pub(crate) fn tally(&self) -> Arc<Mutex<LookupTally>> {
        Arc::clone(&self.shared.tally)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the name server is wired to every channel of the app in one place"
    )]
    pub(crate) fn new(
        reader: Arc<dyn NetReader>,
        dns: Option<Arc<dyn DnsHost>>,
        settings: watch::Receiver<Settings>,
        events: broadcast::Sender<Resource>,
        alerts: AlertLog,
        filter: FilterLink,
        feed: Arc<FeedLog>,
        config: &ServerConfig,
    ) -> (Self, watch::Receiver<DnsSensorStatus>) {
        let empty = Arc::new(Policy {
            net: empty_network(),
            upstreams: Vec::new(),
        });
        let (policy, policy_rx) = watch::channel(empty);
        let shared = Arc::new(Shared {
            policy: policy_rx,
            filter,
            feed,
            tally: Arc::new(Mutex::new(LookupTally::new())),
            in_flight: Arc::new(Mutex::new(InFlight::new())),
            lookups: AtomicU64::new(0),
            clock: config.clock.clone(),
            lookup_budget: config.dns_lookup_budget,
            hedge_delay: config.dns_hedge_delay,
            tcp_idle: config.dns_tcp_idle,
            upstream_addresses: config.dns_upstream_addresses.clone(),
        });
        let (status, status_rx) = watch::channel(DnsSensorStatus::default());
        let sensor = Self {
            reader,
            dns,
            settings,
            status: Arc::new(status),
            events,
            alerts,
            clock: config.clock.clone(),
            check_interval: config.dns_check_interval,
            self_test_interval: config.dns_self_test_interval,
            shared,
            policy,
            running: None,
            firewall: Firewall::Unknown,
            last_self_test: None,
            self_test_failures: 0,
            answering: None,
            checked_at: None,
            upstream_failing: false,
            was_running: false,
            samples: VecDeque::new(),
            last_lookup_at: None,
            last_check: Check::default(),
            last_problem: None,
            last_refresh: Instant::now(),
        };
        (sensor, status_rx)
    }

    /// Runs until `shutdown`: follows the setting and the network, and closes everything at
    /// the end.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut check = interval(self.check_interval);
        check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut refresh = interval(REFRESH.min(self.check_interval));
        refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = check.tick() => self.reconcile(&shutdown).await,
                _ = refresh.tick() => self.refresh_status(),
                changed = self.settings.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    self.reconcile(&shutdown).await;
                    check.reset();
                }
            }
        }
        self.stop().await;
        self.close_firewall().await;
    }

    /// Looks at the setting and the network once, opens or closes the ports to match, and runs
    /// the self-test when it is due. For tests: the real server does this in the background.
    pub(crate) async fn reconcile(&mut self, shutdown: &CancellationToken) {
        self.settings.borrow_and_update();
        let wanted = self.settings.borrow().dns_sensor;
        if self.dns.is_none() {
            self.stop().await;
            self.set_state(if wanted {
                DnsSensorState::NeedsService
            } else {
                DnsSensorState::Off
            });
            return;
        }
        if !wanted {
            self.stop().await;
            // Also removes rules that a crash left behind.
            self.close_firewall().await;
            self.set_state(DnsSensorState::Off);
            return;
        }

        let (net, facts) = self.read_host().await;
        let check = Check {
            address: net.as_ref().and_then(listen_address),
            backup: net.as_ref().and_then(backup_address),
            upstreams: net.as_ref().map(upstreams).unwrap_or_default(),
            checks: checks(net.as_ref(), &facts),
        };
        if let Some(net) = net {
            let policy = Policy {
                net,
                upstreams: check.upstreams.clone(),
            };
            self.policy.send_replace(Arc::new(policy));
        }
        self.last_check = check;

        let Some(address) = self.last_check.address else {
            self.stop().await;
            self.stopped(DnsSensorProblem::NoNetwork);
            return;
        };
        if self.last_check.upstreams.is_empty() {
            self.stop().await;
            self.stopped(DnsSensorProblem::NoUpstream);
            return;
        }

        self.reap_finished_tasks();
        if self
            .running
            .as_ref()
            .is_none_or(|running| running.address != address)
        {
            self.stop().await;
            if let Err(problem) = self.start(address).await {
                self.stopped(problem);
                return;
            }
        }
        self.run_self_test_if_due(shutdown).await;
        self.refresh_status();
    }

    /// Opens the firewall and the ports and starts serving.
    async fn start(&mut self, address: Ipv4Addr) -> Result<(), DnsSensorProblem> {
        let Some(dns) = self.dns.clone() else {
            return Err(DnsSensorProblem::CannotListen);
        };
        // Some rules may be there even if this fails, so they are closed later.
        self.firewall = Firewall::Open;
        let opened = {
            let dns = Arc::clone(&dns);
            blocking(move || dns.set_dns_firewall(true)).await
        };
        if let Err(error) = opened {
            tracing::warn!(%error, "the DNS sensor could not open its firewall rules");
            return Err(DnsSensorProblem::Firewall);
        }

        let listener = match blocking(move || dns.open_dns_listener(address)).await {
            Ok(listener) => listener,
            Err(error) => {
                let problem = if error.is_port_in_use() {
                    DnsSensorProblem::PortInUse
                } else {
                    DnsSensorProblem::CannotListen
                };
                tracing::warn!(%error, "the DNS sensor could not open port 53");
                self.close_firewall().await;
                return Err(problem);
            }
        };
        let running = match serve(listener, address, &self.shared) {
            Ok(running) => running,
            Err(error) => {
                tracing::warn!(%error, "the DNS sensor could not use its ports");
                self.close_firewall().await;
                return Err(DnsSensorProblem::CannotListen);
            }
        };
        tracing::info!("the DNS sensor is listening");
        self.running = Some(running);
        self.last_self_test = None;
        self.self_test_failures = 0;
        self.answering = None;
        self.checked_at = None;
        self.upstream_failing = false;
        Ok(())
    }

    /// Closes the ports. The tasks end, and lookups that wait are dropped.
    async fn stop(&mut self) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        running.cancel.cancel();
        // The loops end at once. A relay that waits on a name server is cut off.
        running.tasks.abort_all();
        while running.tasks.join_next().await.is_some() {}
        tracing::info!("the DNS sensor stopped listening");
        self.close_firewall().await;
    }

    async fn close_firewall(&mut self) {
        if self.firewall == Firewall::Closed {
            return;
        }
        let Some(dns) = self.dns.clone() else {
            self.firewall = Firewall::Closed;
            return;
        };
        match blocking(move || dns.set_dns_firewall(false)).await {
            Ok(()) => self.firewall = Firewall::Closed,
            Err(error) => {
                // Tried again on the next look, as long as the sensor is switched off.
                self.firewall = Firewall::Open;
                tracing::warn!(%error, "could not remove the DNS sensor's firewall rules");
            }
        }
    }

    /// If one of the two loops (UDP and TCP) ended by itself, the ports are opened again on the
    /// next look.
    fn reap_finished_tasks(&mut self) {
        let Some(running) = &mut self.running else {
            return;
        };
        while running.tasks.try_join_next().is_some() {}
        if running.tasks.len() < LOOPS {
            running.cancel.cancel();
            self.running = None;
        }
    }

    async fn run_self_test_if_due(&mut self, shutdown: &CancellationToken) {
        let Some(running) = &self.running else {
            return;
        };
        let due = self
            .last_self_test
            .is_none_or(|at| at.elapsed() >= self.self_test_interval);
        if !due {
            return;
        }
        let target = running.udp_addr;
        // The relay answers "server failure" after its budget, so wait a little longer than that.
        let wait = self.shared.lookup_budget + Duration::from_millis(500);
        let result = tokio::select! {
            () = shutdown.cancelled() => return,
            result = self_test(target, wait.max(Duration::from_secs(1))) => result,
        };
        self.last_self_test = Some(Instant::now());
        self.checked_at = Some(self.clock.now());
        self.answering = Some(result.is_some());
        // 2 is the relay's own "server failure": no name server answered.
        self.upstream_failing = result == Some(2);
        if result.is_some() {
            self.self_test_failures = 0;
        } else {
            self.self_test_failures += 1;
            if self.self_test_failures >= SELF_TESTS_BEFORE_RESTART {
                tracing::warn!("the DNS sensor does not answer itself; opening its ports again");
                self.stop().await;
            }
        }
    }

    /// The numbers that change often, and the status they make.
    fn refresh_status(&mut self) {
        let now = self.clock.now();
        self.take_sample(now);
        let policy = Arc::clone(&self.shared.policy.borrow());
        let moment = Instant::now();
        let listened = moment
            .duration_since(self.last_refresh)
            .min(MAX_LISTEN_STEP);
        self.last_refresh = moment;
        {
            let mut tally = self
                .shared
                .tally
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.running.is_some() {
                tally.add_measured(listened);
            }
            self.last_lookup_at = tally
                .recent_clients()
                .into_iter()
                .find(|(client, _)| !is_this_pc(*client, &policy.net))
                .map(|(_, at)| at);
        }

        let wanted = self.settings.borrow().dns_sensor;
        let state = if self.dns.is_none() {
            if wanted {
                DnsSensorState::NeedsService
            } else {
                DnsSensorState::Off
            }
        } else if !wanted {
            DnsSensorState::Off
        } else if self.running.is_none() {
            if self.last_problem.is_some() {
                DnsSensorState::Stopped
            } else {
                DnsSensorState::Starting
            }
        } else if self.answering.is_none() {
            DnsSensorState::Starting
        } else {
            DnsSensorState::Running
        };
        let problem = if state == DnsSensorState::Stopped {
            self.last_problem
        } else if state == DnsSensorState::Running && self.upstream_failing {
            Some(DnsSensorProblem::UpstreamFailing)
        } else {
            None
        };
        self.publish(state, problem);
    }

    fn set_state(&mut self, state: DnsSensorState) {
        if state == DnsSensorState::Off || state == DnsSensorState::NeedsService {
            self.last_problem = None;
            self.was_running = false;
        }
        self.refresh_status();
    }

    /// The sensor is switched on but not listening, and `problem` says why.
    fn stopped(&mut self, problem: DnsSensorProblem) {
        let first_time = self.last_problem != Some(problem);
        self.last_problem = Some(problem);
        if first_time && self.was_running {
            self.alerts.push(
                "Name lookups stopped".to_owned(),
                format!(
                    "The home name server is not working. {} Devices use their backup name server.",
                    describe(problem)
                ),
                Some(AlertLink::Blocking),
            );
        }
        self.refresh_status();
    }

    fn publish(&mut self, state: DnsSensorState, problem: Option<DnsSensorProblem>) {
        if state == DnsSensorState::Running {
            self.was_running = true;
            self.last_problem = None;
        }
        let new = DnsSensorStatus {
            state,
            problem,
            address: self.last_check.address.map(|ip| ip.to_string()),
            backup: self.last_check.backup.map(|ip| ip.to_string()),
            upstreams: self
                .last_check
                .upstreams
                .iter()
                .map(ToString::to_string)
                .collect(),
            answering: self.answering,
            checked_at: self.checked_at,
            lookups_last_hour: self.lookups_last_hour(),
            last_lookup_at: self.last_lookup_at,
            checks: self.last_check.checks,
            // The route fills it in from the history.
            coverage: DnsCoverage::default(),
        };
        let changed = self.status.send_if_modified(|current| {
            if *current == new {
                false
            } else {
                *current = new;
                true
            }
        });
        if changed {
            let _ = self.events.send(Resource::Lookups);
        }
    }

    fn take_sample(&mut self, now: Timestamp) {
        let total = self.shared.lookups.load(Ordering::Relaxed);
        let due = self.samples.back().is_none_or(|(at, _)| {
            now.duration_since(*at).as_secs_f64() >= SAMPLE_EVERY.as_secs_f64()
        });
        if due {
            self.samples.push_back((now, total));
        }
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at).as_secs_f64() > HOUR.as_secs_f64())
        {
            self.samples.pop_front();
        }
    }

    fn lookups_last_hour(&self) -> u64 {
        let total = self.shared.lookups.load(Ordering::Relaxed);
        self.samples
            .front()
            .map_or(total, |(_, then)| total.saturating_sub(*then))
    }

    async fn read_host(&self) -> (Option<RawNetwork>, HostFacts) {
        let reader = Arc::clone(&self.reader);
        let net = blocking(move || reader.network())
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "the DNS sensor could not read the network");
                None
            });
        let Some(dns) = self.dns.clone() else {
            return (net, HostFacts::default());
        };
        let facts = blocking(move || dns.host_facts()).await.unwrap_or_default();
        (net, facts)
    }
}

/// The UDP loop and the TCP loop.
const LOOPS: usize = 2;

/// Starts the two loops on the opened ports.
fn serve(
    listener: DnsListener,
    address: Ipv4Addr,
    shared: &Arc<Shared>,
) -> std::io::Result<Running> {
    listener.udp.set_nonblocking(true)?;
    listener.tcp.set_nonblocking(true)?;
    let udp = Arc::new(UdpSocket::from_std(listener.udp)?);
    let tcp = TcpListener::from_std(listener.tcp)?;
    let udp_addr = udp.local_addr()?;
    let cancel = CancellationToken::new();
    let mut tasks = JoinSet::new();
    tasks.spawn(udp_loop(udp, Arc::clone(shared), cancel.clone()));
    tasks.spawn(tcp_loop(tcp, Arc::clone(shared), cancel.clone()));
    Ok(Running {
        address,
        udp_addr,
        cancel,
        tasks,
    })
}

async fn udp_loop(socket: Arc<UdpSocket>, shared: Arc<Shared>, cancel: CancellationToken) {
    let mut buffer = vec![0_u8; UDP_QUERY_BYTES];
    let mut tasks = JoinSet::new();
    let mut oversized = 0_u64;
    let mut oversized_logged: Option<Instant> = None;
    loop {
        tokio::select! {
            () = cancel.cancelled() => break,
            received = socket.recv_from(&mut buffer) => match received {
                Ok((length, from)) => {
                    // A source that may not ask gets no answer at all.
                    if !shared.allows(from.ip()) {
                        continue;
                    }
                    let query = buffer[..length].to_vec();
                    let (shared, socket) = (Arc::clone(&shared), Arc::clone(&socket));
                    tasks.spawn(async move {
                        if let Some(answer) = answer(&shared, from.ip(), &query, false).await {
                            let _ = socket.send_to(&answer, from).await;
                        }
                    });
                }
                // Windows reports an earlier "port unreachable" on the next read. Not a failure.
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {}
                // A datagram too big for any lookup. It is dropped, and the next read is not delayed:
                // one device must not slow the others down.
                Err(error) if error.raw_os_error() == Some(WSAEMSGSIZE) => {
                    oversized += 1;
                    if oversized_logged.is_none_or(|at| at.elapsed() >= OVERSIZED_LOG_EVERY) {
                        tracing::warn!(oversized, "the DNS sensor dropped datagrams that were too big");
                        oversized_logged = Some(Instant::now());
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "the DNS sensor could not read a lookup");
                    sleep(Duration::from_millis(100)).await;
                }
            },
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
        }
    }
    tasks.abort_all();
}

async fn tcp_loop(listener: TcpListener, shared: Arc<Shared>, cancel: CancellationToken) {
    let open = Arc::new(Mutex::new(InFlight::with_limits(
        MAX_TCP_CONNECTIONS,
        MAX_TCP_PER_CLIENT,
    )));
    let mut tasks = JoinSet::new();
    loop {
        tokio::select! {
            () = cancel.cancelled() => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    // Closed at once: the peer may not ask, or it or the sensor has too many
                    // connections open.
                    if !shared.allows(peer.ip()) {
                        continue;
                    }
                    let Some(place) = Place::take(&open, peer.ip()) else {
                        continue;
                    };
                    let shared = Arc::clone(&shared);
                    tasks.spawn(async move {
                        serve_tcp(stream, peer.ip(), &shared).await;
                        drop(place);
                    });
                }
                Err(error) => {
                    tracing::warn!(%error, "the DNS sensor could not accept a connection");
                    sleep(Duration::from_millis(100)).await;
                }
            },
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
        }
    }
    tasks.abort_all();
}

/// Answers the lookups of one TCP connection, one after the other, until it goes quiet.
async fn serve_tcp(mut stream: TcpStream, client: IpAddr, shared: &Shared) {
    loop {
        let Some(query) = read_framed(&mut stream, shared.tcp_idle).await else {
            return;
        };
        let Some(reply) = answer(shared, client, &query, true).await else {
            return;
        };
        if write_framed(&mut stream, &reply, shared.tcp_idle)
            .await
            .is_none()
        {
            return;
        }
    }
}

/// Reads one length-prefixed message (RFC 1035, section 4.2.2).
async fn read_framed(stream: &mut TcpStream, limit: Duration) -> Option<Vec<u8>> {
    let mut length = [0_u8; 2];
    timeout(limit, stream.read_exact(&mut length))
        .await
        .ok()?
        .ok()?;
    let length = usize::from(u16::from_be_bytes(length));
    let mut message = vec![0_u8; length];
    timeout(limit, stream.read_exact(&mut message))
        .await
        .ok()?
        .ok()?;
    Some(message)
}

async fn write_framed(stream: &mut TcpStream, message: &[u8], limit: Duration) -> Option<()> {
    let length = u16::try_from(message.len()).ok()?.to_be_bytes();
    let mut frame = Vec::with_capacity(message.len() + 2);
    frame.extend_from_slice(&length);
    frame.extend_from_slice(message);
    timeout(limit, stream.write_all(&frame)).await.ok()?.ok()?;
    Some(())
}

/// What goes back to a device that asked `query`. `None` when it is not a lookup that is
/// answered at all (it is dropped).
async fn answer(shared: &Shared, client: IpAddr, query: &[u8], over_tcp: bool) -> Option<Vec<u8>> {
    let header = parse_header(query)?;
    if header.is_response || header.opcode != 0 || header.question_count != 1 {
        return None;
    }
    let wanted = first_question(query)?.to_vec();
    let name = parse_message(query)
        .and_then(|message| {
            message
                .questions
                .first()
                .map(|question| question.name.text())
        })
        .unwrap_or_default();

    // A blocked name is answered here, takes no place in the queue and asks nobody. It is still
    // a lookup of this device, so the lookups page shows what was asked.
    if shared.filter.answers_canary(client, &name)
        && let Some(reply) = nxdomain_for(query)
    {
        shared.count_lookup(client, &name, false);
        return Some(reply);
    }
    if let Some(reply) = shared.blocked_reply(client, query, &name) {
        shared.count_lookup(client, &name, true);
        return Some(reply);
    }

    let Some(_place) = Place::take(&shared.in_flight, client) else {
        return servfail_for(query);
    };

    let destinations = shared.destinations(&Arc::clone(&shared.policy.borrow()).upstreams);
    let relayed = if over_tcp {
        relay_tcp(shared, query, &wanted, &destinations).await
    } else {
        relay_udp(shared, query, &wanted, &destinations).await
    };
    if let Some(reply) = &relayed
        && let Some(blocked) = shared.cloaked_reply(client, query, &name, reply)
    {
        shared.count_lookup(client, &name, true);
        return Some(blocked);
    }
    shared.count_lookup(client, &name, false);
    // Nothing answered: say so, so the device tries its backup now and not after a long wait.
    relayed.or_else(|| servfail_for(query))
}

/// A place among the lookups that wait for an answer, or among the open TCP connections. Given
/// back when it is dropped, also when the lookup is cut off.
struct Place {
    slots: Arc<Mutex<InFlight>>,
    client: IpAddr,
}

impl Place {
    /// `None` when too many are taken, in total or by this device.
    fn take(slots: &Arc<Mutex<InFlight>>, client: IpAddr) -> Option<Self> {
        let started = slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .try_start(client);
        started.then(|| Self {
            slots: Arc::clone(slots),
            client,
        })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .finish(self.client);
    }
}

/// How many read errors a lookup puts up with. On Windows an earlier send that met a closed port
/// shows up as a read error on the socket.
const MAX_READ_ERRORS: u32 = 8;

/// Asks the name servers over UDP with a new id. The first is asked at once, and each next one
/// when the ones before it were quiet for the hedge delay or failed. The first real answer wins
/// and goes back with the id the device used, otherwise untouched. A name server that answers
/// "server failure" is only used when no other answers, and the lookup ends at the budget.
async fn relay_udp(
    shared: &Shared,
    query: &[u8],
    wanted: &[u8],
    destinations: &[SocketAddr],
) -> Option<Vec<u8>> {
    let original = parse_header(query)?.id;
    let id = random_id();
    let mut packet = query.to_vec();
    set_id(&mut packet, id);
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    // Room for the biggest answer, not filled with zeros first: most answers are small.
    let mut buffer: Vec<u8> = Vec::with_capacity(ANSWER_BYTES);

    let deadline = Instant::now() + shared.lookup_budget;
    let mut asked = 0_usize;
    let mut ask_next_at = Instant::now();
    let mut failed: Vec<SocketAddr> = Vec::new();
    let mut failure: Option<Vec<u8>> = None;
    let mut read_errors = 0_u32;
    while Instant::now() < deadline {
        if let Some(next) = destinations
            .get(asked)
            .filter(|_| Instant::now() >= ask_next_at)
        {
            // A send that fails counts as asked, so that the next name server goes out at once.
            let sent = socket.send_to(&packet, next).await.is_ok();
            asked += 1;
            ask_next_at = if sent {
                Instant::now() + shared.hedge_delay
            } else {
                Instant::now()
            };
            continue;
        }
        let wake = if asked < destinations.len() {
            ask_next_at.min(deadline)
        } else {
            deadline
        };
        buffer.clear();
        match timeout_at(wake, socket.recv_buf_from(&mut buffer)).await {
            Err(_) if Instant::now() >= deadline => break,
            Err(_) => {}
            Ok(Err(_)) => {
                read_errors += 1;
                if read_errors > MAX_READ_ERRORS {
                    break;
                }
                // That name server is not there: do not wait for it.
                ask_next_at = Instant::now();
            }
            Ok(Ok((_, from))) => {
                let reply = &mut buffer[..];
                let Some(header) = parse_header(reply) else {
                    continue;
                };
                let genuine = destinations[..asked].contains(&from)
                    && header.is_response
                    && header.id == id
                    && first_question(reply) == Some(wanted);
                if !genuine {
                    continue;
                }
                if header.rcode != 2 {
                    set_id(reply, original);
                    return Some(reply.to_vec());
                }
                if !failed.contains(&from) {
                    failed.push(from);
                }
                failure.get_or_insert_with(|| reply.to_vec());
                if failed.len() == destinations.len() {
                    break;
                }
                ask_next_at = Instant::now();
            }
        }
    }
    failure.map(|mut reply| {
        set_id(&mut reply, original);
        reply
    })
}

/// Asks the name servers one after the other over TCP, for a device that was told to come back
/// over TCP. Each gets an equal share of the time that is left.
async fn relay_tcp(
    shared: &Shared,
    query: &[u8],
    wanted: &[u8],
    destinations: &[SocketAddr],
) -> Option<Vec<u8>> {
    let id = parse_header(query)?.id;
    let deadline = Instant::now() + shared.lookup_budget;
    for (index, destination) in destinations.iter().enumerate() {
        let share = deadline.saturating_duration_since(Instant::now())
            / u32::try_from(destinations.len() - index).unwrap_or(1);
        let attempt = async {
            let mut stream = timeout(share, TcpStream::connect(destination))
                .await
                .ok()?
                .ok()?;
            write_framed(&mut stream, query, share).await?;
            read_framed(&mut stream, share).await
        };
        let Ok(Some(reply)) = timeout(share, attempt).await else {
            continue;
        };
        let genuine = parse_header(&reply)
            .is_some_and(|header| header.is_response && header.id == id)
            && first_question(&reply) == Some(wanted);
        if genuine {
            return Some(reply);
        }
    }
    None
}

/// Asks the sensor's own port a question no website uses. Returns the answer code, or `None`
/// when nothing answered.
async fn self_test(target: SocketAddr, wait: Duration) -> Option<u8> {
    let id = random_id();
    let mut query = build_query(id, SELF_TEST_NAME, QueryType::A, false)?;
    // A real lookup asks the name server to do the work. So does this one.
    *query.get_mut(2)? |= 0x01;
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    socket.send_to(&query, target).await.ok()?;
    let deadline = Instant::now() + wait;
    let mut buffer = vec![0_u8; ANSWER_BYTES];
    while let Ok(Ok((length, from))) = timeout_at(deadline, socket.recv_from(&mut buffer)).await {
        if from != target {
            continue;
        }
        // Something that is no message is not the answer. Keep waiting for it.
        let Some(header) = parse_header(&buffer[..length]) else {
            continue;
        };
        if header.is_response && header.id == id {
            return Some(header.rcode);
        }
    }
    None
}

/// Whether `address` belongs to this PC, so a lookup from it is not another device.
fn is_this_pc(address: IpAddr, net: &RawNetwork) -> bool {
    let address = address.to_canonical();
    address.is_loopback()
        || net
            .local_ips
            .iter()
            .any(|own| own.to_canonical() == address)
}

fn random_id() -> u16 {
    let mut bytes = [0_u8; 2];
    if getrandom::fill(&mut bytes).is_err() {
        // The checks on the sender and on the question still apply.
        let nanos = Timestamp::now().subsec_nanosecond();
        bytes = u16::try_from(nanos.rem_euclid(65_536))
            .unwrap_or(0)
            .to_be_bytes();
    }
    u16::from_be_bytes(bytes)
}

/// A plain sentence for each problem.
fn describe(problem: DnsSensorProblem) -> &'static str {
    match problem {
        DnsSensorProblem::PortInUse => "Another program on this PC uses the name lookup port.",
        DnsSensorProblem::NoNetwork => "This PC is not on a home network.",
        DnsSensorProblem::Firewall => "Windows Firewall would not let SpiderRed open its port.",
        DnsSensorProblem::CannotListen => "SpiderRed could not open its port.",
        DnsSensorProblem::NoUpstream => "This PC has no name server to pass lookups on to.",
        DnsSensorProblem::UpstreamFailing => "No name server answers.",
    }
}

/// A network with nothing in it, for the time before the first look.
fn empty_network() -> RawNetwork {
    use spiderred_core::api::AdapterKind;
    use spiderred_core::model::MacAddress;
    RawNetwork {
        interface_index: 0,
        adapter_name: String::new(),
        adapter_description: String::new(),
        kind: AdapterKind::Other,
        mac: MacAddress::new([0; 6]),
        local_ips: Vec::new(),
        ipv4_prefix_len: None,
        gateways: Vec::new(),
        dns_servers: Vec::new(),
        ipv6_prefixes: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the sensor: it answers the first question with a packet that is no message
    /// at all, and then properly.
    #[tokio::test]
    async fn waits_for_the_real_answer_after_a_packet_it_cannot_read() {
        let fake = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let target = fake.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buffer = [0_u8; 512];
            let (length, from) = fake.recv_from(&mut buffer).await.unwrap();
            let mut reply = buffer[..length].to_vec();
            reply[2] |= 0x80; // "this is an answer"
            fake.send_to(&[1, 2, 3], from).await.unwrap();
            fake.send_to(&reply, from).await.unwrap();
        });

        let code = self_test(target, Duration::from_secs(2)).await;

        assert_eq!(code, Some(0));
    }
}
