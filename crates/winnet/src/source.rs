//! [`WinNetSource`]: the Windows implementation of `NetSource`.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};

use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{
    NetSource, NetSourceError, ProcessLabel, RawConnection, RawNeighbor, RawNetwork, TcpLimits,
    UdpQuery, UdpReply,
};

use crate::ffi::{adapters, arp, neighbors, process, tcp};
use crate::{lan, primary};

/// Reads network state from the Windows IP Helper API. Stateless and cheap to create.
#[derive(Debug, Default, Clone, Copy)]
pub struct WinNetSource;

impl WinNetSource {
    /// Creates a source.
    pub fn new() -> Self {
        Self
    }
}

impl NetSource for WinNetSource {
    fn network(&self) -> Result<Option<RawNetwork>, NetSourceError> {
        let all = adapters::list()?;
        Ok(primary::select(&all).and_then(primary::to_raw_network))
    }

    fn neighbors(&self) -> Result<Vec<RawNeighbor>, NetSourceError> {
        neighbors::list()
    }

    fn connections(&self) -> Result<Vec<RawConnection>, NetSourceError> {
        let mut connections = tcp::list()?;
        // One process lookup per process id per poll.
        let mut labels: HashMap<u32, ProcessLabel> = HashMap::new();
        for connection in &mut connections {
            connection.process = labels
                .entry(connection.pid)
                .or_insert_with(|| process::label(connection.pid))
                .clone();
        }
        Ok(connections)
    }

    fn arp_probe(&self, target: Ipv4Addr) -> Result<Option<MacAddress>, NetSourceError> {
        arp::probe(target)
    }

    fn udp_exchange(&self, query: &UdpQuery) -> Result<Vec<UdpReply>, NetSourceError> {
        lan::udp_exchange(query)
    }

    fn tcp_exchange(
        &self,
        target: SocketAddrV4,
        request: &[u8],
        limits: TcpLimits,
    ) -> Result<Vec<u8>, NetSourceError> {
        lan::tcp_exchange(target, request, limits)
    }
}
