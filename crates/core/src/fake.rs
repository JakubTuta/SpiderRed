//! A scriptable in-memory [`NetSource`] for tests.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::model::MacAddress;
use crate::net_source::{
    NetSource, NetSourceError, RawConnection, RawNeighbor, RawNetwork, UdpQuery, UdpReply,
};

/// Answers a UDP query the way the network would.
pub type UdpResponder = Box<dyn Fn(&UdpQuery) -> Vec<UdpReply> + Send + Sync>;

#[derive(Default)]
struct State {
    network: Option<RawNetwork>,
    neighbors: Vec<RawNeighbor>,
    connections: Vec<RawConnection>,
    arp_replies: HashMap<Ipv4Addr, MacAddress>,
    probed: Vec<Ipv4Addr>,
    udp_responder: Option<UdpResponder>,
    udp_sent: Vec<UdpQuery>,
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
}
