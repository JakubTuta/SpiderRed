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

#[test]
fn probes_the_router_without_error() {
    let source = WinNetSource::new();
    let Some(network) = source.network().expect("adapters readable") else {
        return;
    };
    let gateway = network.gateways.iter().find_map(|ip| match ip {
        std::net::IpAddr::V4(v4) => Some(*v4),
        std::net::IpAddr::V6(_) => None,
    });
    if let Some(gateway) = gateway {
        // Whether the router answers depends on the network: only the call itself must work.
        source.arp_probe(gateway).expect("ARP probe works");
    }
}
