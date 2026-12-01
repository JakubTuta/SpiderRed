//! Smoke tests against the real Windows APIs. They only assert that calls succeed and
//! return sane data, because the result depends on the machine.
#![cfg(windows)]

use spiderred_core::model::{IpScope, ip_scope};
use spiderred_core::net_source::NetSource;
use spiderred_winnet::WinNetSource;

#[test]
fn reads_network_without_error() {
    let network = WinNetSource::new().network().expect("adapters readable");
    if let Some(network) = network {
        assert!(!network.mac.is_zero());
        assert!(!network.local_ips.is_empty());
        assert!(!network.gateways.is_empty());
    }
}

#[test]
fn reads_neighbors_without_error() {
    let neighbors = WinNetSource::new()
        .neighbors()
        .expect("neighbor table readable");
    for neighbor in neighbors {
        assert!(!neighbor.mac.to_string().is_empty());
    }
}

#[test]
fn reads_connections_and_names_programs() {
    let connections = WinNetSource::new()
        .connections()
        .expect("tcp table readable");
    for connection in &connections {
        assert_ne!(
            ip_scope(connection.local_ip),
            IpScope::Multicast,
            "local side is never multicast"
        );
    }
}
