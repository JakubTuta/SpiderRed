//! A scriptable in-memory [`NetSource`] for tests.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::etw::dns_client::DnsAnswer;
use crate::model::MacAddress;
use crate::net_source::{
    NetSource, NetSourceError, ProgramBytes, ProgramFile, RawConnection, RawNeighbor, RawNetwork,
    TcpLimits, TrafficReading, UdpQuery, UdpReply,
};

/// Answers a UDP query the way the network would.
pub type UdpResponder = Box<dyn Fn(&UdpQuery) -> Vec<UdpReply> + Send + Sync>;

/// Answers a TCP request the way the other device would. `None` means the connection fails.
pub type TcpResponder = Box<dyn Fn(SocketAddrV4, &[u8]) -> Option<Vec<u8>> + Send + Sync>;

#[derive(Default)]
struct State {
    network: Option<RawNetwork>,
    neighbors: Vec<RawNeighbor>,
    connections: Vec<RawConnection>,
    traffic: Option<Vec<ProgramBytes>>,
    dns_answers: Vec<DnsAnswer>,
    program_files: Vec<ProgramFile>,
    arp_replies: HashMap<Ipv4Addr, MacAddress>,
    probed: Vec<Ipv4Addr>,
    udp_responder: Option<UdpResponder>,
    udp_sent: Vec<UdpQuery>,
    tcp_responder: Option<TcpResponder>,
    tcp_sent: Vec<(SocketAddrV4, Vec<u8>)>,
    fail: bool,
}

/// Returns whatever the test last set. Can also be told to fail.
#[derive(Default)]
pub struct FakeNetSource {
    state: Mutex<State>,
}

impl FakeNetSource {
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

    /// Sets what the next [`NetSource::program_traffic`] call reports. `None` (the start state)
    /// means traffic cannot be measured. The bytes are reported once, then the next call
    /// reports nothing, like a real counter that is read and reset.
    pub fn set_program_traffic(&self, traffic: Option<Vec<ProgramBytes>>) {
        self.state().traffic = traffic;
    }

    /// Sets the lookups the next [`NetSource::dns_answers`] call reports. Like a real source
    /// they are reported once, and the call after that reports nothing.
    pub fn set_dns_answers(&self, answers: Vec<DnsAnswer>) {
        self.state().dns_answers = answers;
    }

    /// Sets the files the next [`NetSource::program_files`] call reports. Like a real source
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

    /// Makes every call fail (or succeed again).
    pub fn set_failing(&self, fail: bool) {
        self.state().fail = fail;
    }

    fn check(state: &State) -> Result<(), NetSourceError> {
        if state.fail {
            Err(NetSourceError::Other("fake failure".to_owned()))
        } else {
            Ok(())
        }
    }
}

impl NetSource for FakeNetSource {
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

    fn arp_probe(&self, target: Ipv4Addr) -> Result<Option<MacAddress>, NetSourceError> {
        let mut state = self.state();
        Self::check(&state)?;
        state.probed.push(target);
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
            .ok_or_else(|| NetSourceError::Other("fake: connection failed".to_owned()))?;
        if answer.len() > limits.max_bytes {
            return Err(NetSourceError::Other("fake: answer too long".to_owned()));
        }
        Ok(answer)
    }
}
