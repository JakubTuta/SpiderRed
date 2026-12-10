//! A scriptable in-memory source of everything the backend reads from Windows, for tests.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, UdpSocket};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::api::BackendMode;
use crate::etw::dns_client::DnsAnswer;
use crate::host::Host;
use crate::https_fetch::{FetchError, HttpsFetch, HttpsUrl};
use crate::model::MacAddress;
use crate::net_source::{
    AdapterCounters, CallerCheck, CallerRights, DnsHost, DnsListener, EchoProbe, HostFacts,
    LanProbe, NetReader, NetSourceError, ProgramBlockOutcome, ProgramBlockReport,
    ProgramBlockStatus, ProgramBlocker, ProgramBytes, ProgramFile, ProgramPath, RawConnection,
    RawNeighbor, RawNetwork, SecretBox, TcpLimits, TrafficReading, UdpQuery, UdpReply,
};

/// Answers a UDP query the way the network would.
pub(crate) type UdpResponder = Box<dyn Fn(&UdpQuery) -> Vec<UdpReply> + Send + Sync>;

/// Answers a TCP request the way the other device would. `None` means the connection fails.
pub(crate) type TcpResponder = Box<dyn Fn(SocketAddrV4, &[u8]) -> Option<Vec<u8>> + Send + Sync>;

#[derive(Default)]
struct State {
    network: Option<RawNetwork>,
    neighbors: Vec<RawNeighbor>,
    connections: Vec<RawConnection>,
    traffic: Option<Vec<ProgramBytes>>,
    dns_answers: Vec<DnsAnswer>,
    program_files: Vec<ProgramFile>,
    adapter_counters: Option<AdapterCounters>,
    echo_replies: HashMap<Ipv4Addr, Duration>,
    echoed: Vec<Ipv4Addr>,
    arp_replies: HashMap<Ipv4Addr, MacAddress>,
    probed: Vec<Ipv4Addr>,
    arp_fails_after: Option<usize>,
    udp_responder: Option<UdpResponder>,
    udp_sent: Vec<UdpQuery>,
    tcp_responder: Option<TcpResponder>,
    tcp_sent: Vec<(SocketAddrV4, Vec<u8>)>,
    dns_listener_requests: Vec<Ipv4Addr>,
    dns_listener_addrs: Vec<std::net::SocketAddr>,
    dns_listener_error: Option<u32>,
    firewall_calls: Vec<bool>,
    firewall_failing: bool,
    host_facts: HostFacts,
    caller_rights: Option<CallerRights>,
    program_paths: Vec<ProgramPath>,
    block_calls: Vec<Vec<String>>,
    block_statuses: HashMap<String, ProgramBlockStatus>,
    blocks_failing: bool,
    fail: bool,
}

/// Returns whatever the test last set. Can also be told to fail.
#[derive(Default)]
pub struct FakeNetSource {
    state: Mutex<State>,
}

impl FakeNetSource {
    /// The host a backend of `mode` has, built from this source. Starts with no downloads.
    #[must_use]
    pub fn host(source: &Arc<Self>, mode: BackendMode) -> Host {
        match mode {
            BackendMode::Service => Host::service(Arc::clone(source)),
            BackendMode::InProcess => Host::in_process(Arc::clone(source)),
        }
    }

    /// An empty source: offline, no neighbors, no connections.
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sets the primary network.
    pub fn set_network(&self, network: Option<RawNetwork>) {
        self.state().network = network;
    }

    /// Sets the neighbor table.
    pub fn set_neighbors(&self, neighbors: Vec<RawNeighbor>) {
        self.state().neighbors = neighbors;
    }

    /// Sets what the next [`NetReader::program_traffic`] call reports. `None` (the start state)
    /// means traffic cannot be measured. The bytes are reported once, then the next call
    /// reports nothing, like a real counter that is read and reset.
    pub fn set_program_traffic(&self, traffic: Option<Vec<ProgramBytes>>) {
        self.state().traffic = traffic;
    }

    /// Sets what [`NetReader::adapter_counters`] reports until it is set again. `None` (the
    /// start state) means this PC has no adapter to read.
    pub fn set_adapter_counters(&self, counters: Option<AdapterCounters>) {
        self.state().adapter_counters = counters;
    }

    /// Sets how fast `target` answers an echo request. `None` (the start state for every
    /// address) means it does not answer.
    pub fn set_echo_reply(&self, target: Ipv4Addr, after: Option<Duration>) {
        let mut state = self.state();
        match after {
            Some(after) => state.echo_replies.insert(target, after),
            None => state.echo_replies.remove(&target),
        };
    }

    /// The addresses that were sent an echo request, oldest first.
    pub fn echoed(&self) -> Vec<Ipv4Addr> {
        self.state().echoed.clone()
    }

    /// Sets the lookups the next [`NetReader::dns_answers`] call reports. Like a real source
    /// they are reported once, and the call after that reports nothing.
    pub fn set_dns_answers(&self, answers: Vec<DnsAnswer>) {
        self.state().dns_answers = answers;
    }

    /// Sets the files the next [`NetReader::program_files`] call reports. Like a real source
    /// they are reported once, and the call after that reports nothing.
    pub fn set_program_files(&self, files: Vec<ProgramFile>) {
        self.state().program_files = files;
    }

    /// Sets the TCP table.
    pub fn set_connections(&self, connections: Vec<RawConnection>) {
        self.state().connections = connections;
    }

    /// Sets which addresses answer an ARP probe, and with which hardware address.
    pub fn set_arp_replies(&self, replies: HashMap<Ipv4Addr, MacAddress>) {
        self.state().arp_replies = replies;
    }

    /// Makes every ARP probe after the first `count` fail, like a network adapter that went away
    /// in the middle of a search. Failed probes are listed in [`Self::probed`] too.
    pub fn fail_arp_probes_after(&self, count: usize) {
        self.state().arp_fails_after = Some(count);
    }

    /// Every address that was probed so far, in order.
    pub fn probed(&self) -> Vec<Ipv4Addr> {
        self.state().probed.clone()
    }

    /// Sets how the network answers UDP queries. Without one, nobody answers.
    pub fn set_udp_responder(
        &self,
        responder: impl Fn(&UdpQuery) -> Vec<UdpReply> + Send + Sync + 'static,
    ) {
        self.state().udp_responder = Some(Box::new(responder));
    }

    /// Every UDP query that was sent so far, in order.
    pub fn udp_sent(&self) -> Vec<UdpQuery> {
        self.state().udp_sent.clone()
    }

    /// Sets how devices answer TCP requests. Without one, every connection fails.
    pub fn set_tcp_responder(
        &self,
        responder: impl Fn(SocketAddrV4, &[u8]) -> Option<Vec<u8>> + Send + Sync + 'static,
    ) {
        self.state().tcp_responder = Some(Box::new(responder));
    }

    /// Every TCP request that was sent so far, with its target, in order.
    pub fn tcp_sent(&self) -> Vec<(SocketAddrV4, Vec<u8>)> {
        self.state().tcp_sent.clone()
    }

    /// Makes [`DnsHost::open_dns_listener`] fail with this Windows error code, or work again
    /// with `None`. 10048 is "address in use".
    pub fn set_dns_listener_error(&self, code: Option<u32>) {
        self.state().dns_listener_error = code;
    }

    /// The addresses [`DnsHost::open_dns_listener`] was asked to open, oldest first. The fake
    /// opens the two ports on `127.0.0.1` with a free port instead.
    pub fn dns_listener_requests(&self) -> Vec<Ipv4Addr> {
        self.state().dns_listener_requests.clone()
    }

    /// Where the fake opened the UDP port of each [`DnsHost::open_dns_listener`] call, oldest
    /// first. Tests send their lookups there.
    pub fn dns_listener_addrs(&self) -> Vec<std::net::SocketAddr> {
        self.state().dns_listener_addrs.clone()
    }

    /// Makes [`DnsHost::set_dns_firewall`] fail (or work again).
    pub fn set_dns_firewall_failing(&self, failing: bool) {
        self.state().firewall_failing = failing;
    }

    /// Every [`DnsHost::set_dns_firewall`] call that worked, oldest first: `true` is open.
    pub fn firewall_calls(&self) -> Vec<bool> {
        self.state().firewall_calls.clone()
    }

    /// Sets what [`DnsHost::host_facts`] reports.
    pub fn set_host_facts(&self, facts: HostFacts) {
        self.state().host_facts = facts;
    }

    /// Sets what [`CallerCheck::caller_rights`] reports. Without a call to this, every caller is
    /// an administrator, so tests of other features do not have to care.
    pub fn set_caller_rights(&self, rights: CallerRights) {
        self.state().caller_rights = Some(rights);
    }

    /// Sets the files the next [`ProgramBlocker::program_paths`] call reports. Like a real source
    /// they are reported once, and the call after that reports nothing.
    pub fn set_program_paths(&self, paths: Vec<ProgramPath>) {
        self.state().program_paths = paths;
    }

    /// Every [`ProgramBlocker::set_program_blocks`] call that worked, oldest first, with the paths it
    /// asked for.
    pub fn program_block_calls(&self) -> Vec<Vec<String>> {
        self.state().block_calls.clone()
    }

    /// The paths of the last [`ProgramBlocker::set_program_blocks`] call that worked: what is blocked
    /// now.
    pub fn blocked_paths(&self) -> Vec<String> {
        self.state().block_calls.last().cloned().unwrap_or_default()
    }

    /// Sets what happens to `path` when it is blocked. Without a call to this, it is blocked.
    pub fn set_program_block_status(&self, path: &str, status: ProgramBlockStatus) {
        self.state().block_statuses.insert(path.to_owned(), status);
    }

    /// Makes [`ProgramBlocker::set_program_blocks`] fail as a whole (or work again).
    pub fn set_program_blocks_failing(&self, failing: bool) {
        self.state().blocks_failing = failing;
    }

    /// Makes every call fail (or succeed again).
    pub fn set_failing(&self, fail: bool) {
        self.state().fail = fail;
    }

    fn check(state: &State) -> Result<(), NetSourceError> {
        if state.fail {
            Err(fake_failure())
        } else {
            Ok(())
        }
    }
}

impl NetReader for FakeNetSource {
    fn network(&self) -> Result<Option<RawNetwork>, NetSourceError> {
        let state = self.state();
        Self::check(&state)?;
        Ok(state.network.clone())
    }

    fn program_traffic(&self) -> Result<TrafficReading, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        Ok(state
            .traffic
            .as_mut()
            .map_or(TrafficReading::Unavailable, |bytes| {
                TrafficReading::Counters(std::mem::take(bytes))
            }))
    }

    fn dns_answers(&self) -> Result<Vec<DnsAnswer>, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        Ok(std::mem::take(&mut state.dns_answers))
    }

    fn program_files(&self) -> Result<Vec<ProgramFile>, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        Ok(std::mem::take(&mut state.program_files))
    }

    fn adapter_counters(&self) -> Result<Option<AdapterCounters>, NetSourceError> {
        let state = self.state();
        Self::check(&state)?;
        Ok(state.adapter_counters)
    }

    fn neighbors(&self) -> Result<Vec<RawNeighbor>, NetSourceError> {
        let state = self.state();
        Self::check(&state)?;
        Ok(state.neighbors.clone())
    }

    fn connections(&self) -> Result<Vec<RawConnection>, NetSourceError> {
        let state = self.state();
        Self::check(&state)?;
        Ok(state.connections.clone())
    }
}

impl EchoProbe for FakeNetSource {
    fn echo(
        &self,
        target: Ipv4Addr,
        _timeout: Duration,
    ) -> Result<Option<Duration>, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        state.echoed.push(target);
        Ok(state.echo_replies.get(&target).copied())
    }
}

impl LanProbe for FakeNetSource {
    fn arp_probe(&self, target: Ipv4Addr) -> Result<Option<MacAddress>, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        let failing = state
            .arp_fails_after
            .is_some_and(|count| state.probed.len() >= count);
        state.probed.push(target);
        if failing {
            return Err(fake_failure());
        }
        Ok(state.arp_replies.get(&target).copied())
    }

    fn udp_exchange(&self, query: &UdpQuery) -> Result<Vec<UdpReply>, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        state.udp_sent.push(query.clone());
        let mut replies = state
            .udp_responder
            .as_ref()
            .map(|respond| respond(query))
            .unwrap_or_default();
        replies.truncate(query.max_replies);
        Ok(replies)
    }

    fn tcp_exchange(
        &self,
        target: SocketAddrV4,
        request: &[u8],
        limits: TcpLimits,
    ) -> Result<Vec<u8>, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        state.tcp_sent.push((target, request.to_vec()));
        let answer = state
            .tcp_responder
            .as_ref()
            .and_then(|respond| respond(target, request))
            .ok_or(NetSourceError::NoAnswer {
                operation: "fake TCP exchange",
            })?;
        if answer.len() > limits.max_bytes {
            return Err(NetSourceError::TooLarge {
                what: "the fake TCP answer",
            });
        }
        Ok(answer)
    }
}

impl DnsHost for FakeNetSource {
    fn open_dns_listener(&self, address: Ipv4Addr) -> Result<DnsListener, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        state.dns_listener_requests.push(address);
        if let Some(code) = state.dns_listener_error {
            return Err(NetSourceError::Os {
                operation: "bind",
                code,
            });
        }
        drop(state);
        // The UDP and the TCP port must be the same, like port 53 is for both.
        for _ in 0..50 {
            let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|error| fake_io(&error))?;
            let port = udp.local_addr().map_err(|error| fake_io(&error))?.port();
            if let Ok(tcp) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
                let local = udp.local_addr().map_err(|error| fake_io(&error))?;
                self.state().dns_listener_addrs.push(local);
                return Ok(DnsListener { udp, tcp });
            }
        }
        Err(NetSourceError::Io {
            operation: "fake DNS listener",
            kind: std::io::ErrorKind::AddrInUse,
        })
    }

    fn set_dns_firewall(&self, open: bool) -> Result<(), NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        if state.firewall_failing {
            return Err(NetSourceError::Os {
                operation: "INetFwRules::Add",
                code: 0x8007_0005,
            });
        }
        state.firewall_calls.push(open);
        Ok(())
    }

    fn host_facts(&self) -> Result<HostFacts, NetSourceError> {
        let state = self.state();
        Self::check(&state)?;
        Ok(state.host_facts)
    }
}

impl CallerCheck for FakeNetSource {
    fn caller_rights(
        &self,
        _client: SocketAddr,
        _server: SocketAddr,
    ) -> Result<CallerRights, NetSourceError> {
        let state = self.state();
        Self::check(&state)?;
        Ok(state.caller_rights.unwrap_or(CallerRights::Administrator))
    }
}

impl SecretBox for FakeNetSource {
    fn protect_secret(&self, plain: &[u8]) -> Result<Vec<u8>, NetSourceError> {
        Self::check(&self.state())?;
        // Not secure, and not meant to be: it only has to be reversible and not look like the
        // secret, so a test can tell sealed from plain.
        let mut sealed = b"sealed:".to_vec();
        sealed.extend(plain.iter().rev());
        Ok(sealed)
    }

    fn unprotect_secret(&self, sealed: &[u8]) -> Result<Vec<u8>, NetSourceError> {
        Self::check(&self.state())?;
        let body = sealed
            .strip_prefix(b"sealed:")
            .ok_or(NetSourceError::Invalid {
                what: "a sealed secret",
            })?;
        Ok(body.iter().rev().copied().collect())
    }
}

impl ProgramBlocker for FakeNetSource {
    fn program_paths(&self) -> Result<Vec<ProgramPath>, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        Ok(std::mem::take(&mut state.program_paths))
    }

    fn set_program_blocks(&self, paths: &[String]) -> Result<ProgramBlockReport, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        if state.blocks_failing {
            return Err(NetSourceError::Os {
                operation: "FwpmTransactionCommit0",
                code: 0x8032_0005,
            });
        }
        state.block_calls.push(paths.to_vec());
        let outcomes = paths
            .iter()
            .map(|path| ProgramBlockOutcome {
                path: path.clone(),
                status: state
                    .block_statuses
                    .get(path)
                    .copied()
                    .unwrap_or(ProgramBlockStatus::Applied),
            })
            .collect();
        Ok(ProgramBlockReport { outcomes })
    }
}

fn fake_io(error: &std::io::Error) -> NetSourceError {
    NetSourceError::Io {
        operation: "fake socket",
        kind: error.kind(),
    }
}

/// What a source made to fail answers with.
fn fake_failure() -> NetSourceError {
    NetSourceError::Io {
        operation: "fake network read",
        kind: std::io::ErrorKind::Other,
    }
}

/// What [`FakeHttpsFetch`] knows.
#[derive(Default)]
struct FetchState {
    answers: HashMap<String, Result<Vec<u8>, FetchError>>,
    requests: Vec<String>,
    held: bool,
}

/// A scriptable [`HttpsFetch`] for tests: answers what was set for an address, and fails with
/// [`FetchError::Unreachable`] for any other. Can be held, so a test sees a download that has not
/// finished.
#[derive(Default)]
pub struct FakeHttpsFetch {
    state: Mutex<FetchState>,
    released: Condvar,
}

impl std::fmt::Debug for FakeHttpsFetch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("FakeHttpsFetch")
    }
}

impl FakeHttpsFetch {
    /// A fetcher that knows no address.
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, FetchState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `url` answers with from now on.
    pub fn set_answer(&self, url: &str, answer: Result<Vec<u8>, FetchError>) {
        self.state().answers.insert(url.to_owned(), answer);
    }

    /// Every address asked for, in order.
    pub fn requests(&self) -> Vec<String> {
        self.state().requests.clone()
    }

    /// Makes every download wait (`true`) until it is released (`false`).
    pub fn hold(&self, hold: bool) {
        self.state().held = hold;
        if !hold {
            self.released.notify_all();
        }
    }
}

impl HttpsFetch for FakeHttpsFetch {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, FetchError> {
        let mut state = self.state();
        state.requests.push(url.to_owned());
        while state.held {
            state = self
                .released
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if HttpsUrl::parse(url).is_none() {
            return Err(FetchError::NotHttps);
        }
        match state.answers.get(url) {
            Some(Ok(body)) if body.len() > max_bytes => Err(FetchError::TooBig),
            Some(answer) => answer.clone(),
            None => Err(FetchError::Unreachable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetches_what_was_set_and_nothing_else() {
        let fetch = FakeHttpsFetch::new();
        fetch.set_answer("https://example.org/a", Ok(b"list".to_vec()));
        fetch.set_answer("https://example.org/big", Ok(vec![0; 10]));
        fetch.set_answer("https://example.org/error", Err(FetchError::Status(404)));

        assert_eq!(
            fetch.get("https://example.org/a", 100),
            Ok(b"list".to_vec())
        );
        assert_eq!(
            fetch.get("https://example.org/big", 5),
            Err(FetchError::TooBig)
        );
        assert_eq!(
            fetch.get("https://example.org/error", 100),
            Err(FetchError::Status(404))
        );
        assert_eq!(
            fetch.get("https://example.org/other", 100),
            Err(FetchError::Unreachable)
        );
        assert_eq!(
            fetch.get("http://example.org/a", 100),
            Err(FetchError::NotHttps)
        );
        assert_eq!(fetch.requests().len(), 5);
    }

    #[test]
    fn holds_a_download_until_it_is_released() {
        let fetch = std::sync::Arc::new(FakeHttpsFetch::new());
        fetch.set_answer("https://example.org/a", Ok(b"list".to_vec()));
        fetch.hold(true);
        let download = {
            let fetch = std::sync::Arc::clone(&fetch);
            std::thread::spawn(move || fetch.get("https://example.org/a", 100))
        };
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!download.is_finished());
        fetch.hold(false);
        assert_eq!(download.join().unwrap(), Ok(b"list".to_vec()));
    }

    #[test]
    fn opens_udp_and_tcp_on_the_same_free_port() {
        let source = FakeNetSource::new();
        let address = Ipv4Addr::new(192, 168, 1, 57);
        let listener = source.open_dns_listener(address).unwrap();
        assert_eq!(
            listener.udp.local_addr().unwrap().port(),
            listener.tcp.local_addr().unwrap().port()
        );
        assert_eq!(source.dns_listener_requests(), vec![address]);
    }

    #[test]
    fn says_the_port_is_taken_when_told_to() {
        let source = FakeNetSource::new();
        source.set_dns_listener_error(Some(10048));
        let error = source
            .open_dns_listener(Ipv4Addr::new(192, 168, 1, 57))
            .unwrap_err();
        assert!(error.is_port_in_use());
        source.set_dns_listener_error(None);
        assert!(source.open_dns_listener(Ipv4Addr::LOCALHOST).is_ok());
    }

    #[test]
    fn records_firewall_calls_that_worked_only() {
        let source = FakeNetSource::new();
        source.set_dns_firewall(true).unwrap();
        source.set_dns_firewall_failing(true);
        assert!(source.set_dns_firewall(false).is_err());
        source.set_dns_firewall_failing(false);
        source.set_dns_firewall(false).unwrap();
        assert_eq!(source.firewall_calls(), vec![true, false]);
    }

    #[test]
    fn makes_every_caller_an_administrator_until_told_otherwise() {
        let source = FakeNetSource::new();
        let from = SocketAddr::from((Ipv4Addr::LOCALHOST, 50_000));
        let to = SocketAddr::from((Ipv4Addr::LOCALHOST, 47_821));
        assert_eq!(
            source.caller_rights(from, to).unwrap(),
            CallerRights::Administrator
        );
        source.set_caller_rights(CallerRights::Standard);
        assert_eq!(
            source.caller_rights(from, to).unwrap(),
            CallerRights::Standard
        );
    }

    #[test]
    fn reports_program_files_once() {
        let source = FakeNetSource::new();
        source.set_program_paths(vec![ProgramPath {
            name: "chrome".to_owned(),
            path: r"C:\Chrome\chrome.exe".to_owned(),
        }]);
        assert_eq!(source.program_paths().unwrap().len(), 1);
        assert!(source.program_paths().unwrap().is_empty());
    }

    #[test]
    fn records_the_blocks_that_were_set_and_what_became_of_each() {
        let source = FakeNetSource::new();
        source.set_program_block_status(r"C:\gone.exe", ProgramBlockStatus::Missing);
        let report = source
            .set_program_blocks(&[r"C:\a.exe".to_owned(), r"C:\gone.exe".to_owned()])
            .unwrap();
        assert_eq!(report.applied(), 1);
        assert_eq!(report.failed(), 0);
        assert_eq!(report.outcomes[1].status, ProgramBlockStatus::Missing);
        source.set_program_blocks(&[]).unwrap();
        assert_eq!(source.program_block_calls().len(), 2);
        assert!(source.blocked_paths().is_empty());
    }

    #[test]
    fn fails_to_set_blocks_when_told_to_and_records_nothing() {
        let source = FakeNetSource::new();
        source.set_program_blocks_failing(true);
        assert!(
            source
                .set_program_blocks(&[r"C:\a.exe".to_owned()])
                .is_err()
        );
        assert!(source.program_block_calls().is_empty());
    }

    #[test]
    fn opens_a_sealed_secret_and_hides_it_in_the_seal() {
        let source = FakeNetSource::new();
        let sealed = source.protect_secret(b"secret").unwrap();
        assert_ne!(sealed, b"secret");
        assert_eq!(source.unprotect_secret(&sealed).unwrap(), b"secret");
        assert!(source.unprotect_secret(b"secret").is_err());
        source.set_failing(true);
        assert!(source.protect_secret(b"secret").is_err());
    }

    #[test]
    fn knows_only_the_windows_port_errors_as_a_taken_port() {
        let os = |code| NetSourceError::Os {
            operation: "bind",
            code,
        };
        assert!(os(10048).is_port_in_use());
        assert!(os(10013).is_port_in_use());
        assert!(!os(10049).is_port_in_use());
        assert!(!NetSourceError::Offline.is_port_in_use());
    }
}
