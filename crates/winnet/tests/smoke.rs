//! Smoke tests against the real Windows APIs. They only assert that calls succeed and
//! return sane data, because the result depends on the machine.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::Ipv4Addr;
use std::time::Duration;

use spiderred_core::model::{IpScope, ip_scope};
use spiderred_core::net_source::{EchoProbe, LanProbe, NetReader};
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
fn reads_adapter_counters_that_only_grow() {
    let source = WinNetSource::new();
    let Some(network) = source.network().expect("adapters readable") else {
        // No network on this machine: there are no counters either.
        assert!(
            source
                .adapter_counters()
                .expect("counters readable")
                .is_none()
        );
        return;
    };
    let first = source
        .adapter_counters()
        .expect("counters readable")
        .expect("the adapter of the network has counters");
    let second = source
        .adapter_counters()
        .expect("counters readable")
        .expect("the adapter of the network has counters");
    assert_eq!(first.interface_index, network.interface_index);
    assert!(second.received_bytes >= first.received_bytes);
    assert!(second.sent_bytes >= first.sent_bytes);
}

#[test]
fn gets_an_echo_answer_from_this_pc() {
    let answer = WinNetSource::new()
        .echo(Ipv4Addr::LOCALHOST, Duration::from_secs(1))
        .expect("echo can be sent");

    let time = answer.expect("this PC answers its own echo request");
    assert!(time < Duration::from_secs(1));
}

#[test]
fn gets_no_echo_answer_from_an_address_that_is_reserved_for_examples() {
    let answer = WinNetSource::new()
        .echo(Ipv4Addr::new(192, 0, 2, 1), Duration::from_millis(300))
        .expect("echo can be sent");

    assert_eq!(answer, None);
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

#[test]
fn asks_the_network_for_mdns_services_without_error() {
    use spiderred_core::lan::dns::{QueryType, build_query};
    use spiderred_core::lan::mdns::{GROUP, PORT, SERVICE_LIST_NAME};
    use spiderred_core::net_source::UdpQuery;

    let source = WinNetSource::new();
    let Some(network) = source.network().expect("adapters readable") else {
        return;
    };
    let local = network.local_ips.iter().find_map(|ip| match ip {
        std::net::IpAddr::V4(v4) => Some(*v4),
        std::net::IpAddr::V6(_) => None,
    });
    let Some(local) = local else {
        return;
    };
    let query = UdpQuery {
        local,
        target: std::net::SocketAddrV4::new(GROUP, PORT),
        payload: build_query(1, SERVICE_LIST_NAME, QueryType::Ptr, true).expect("valid name"),
        listen: std::time::Duration::from_millis(300),
        max_replies: 16,
    };
    // Who answers depends on the network: only the exchange itself must work.
    source.udp_exchange(&query).expect("mDNS exchange works");
}

/// A one-shot web server on this PC: reads the request, sends `answer`, closes.
fn serve_once(answer: &'static [u8]) -> std::net::SocketAddrV4 {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("free port");
    let port = listener.local_addr().expect("address").port();
    let address = std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, port);
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut request = [0u8; 512];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(answer);
        }
    });
    address
}

#[test]
fn reads_a_tcp_answer_until_the_connection_closes() {
    use spiderred_core::net_source::TcpLimits;
    let target = serve_once(b"HTTP/1.1 200 OK\r\n\r\nhello");
    let limits = TcpLimits {
        timeout: std::time::Duration::from_secs(2),
        max_bytes: 1024,
    };
    let answer = WinNetSource::new()
        .tcp_exchange(target, b"GET / HTTP/1.1\r\n\r\n", limits)
        .expect("exchange works");
    assert_eq!(answer, b"HTTP/1.1 200 OK\r\n\r\nhello");
}

#[test]
fn refuses_a_tcp_answer_over_the_limit() {
    use spiderred_core::net_source::TcpLimits;
    let target = serve_once(&[b'x'; 200]);
    let limits = TcpLimits {
        timeout: std::time::Duration::from_secs(2),
        max_bytes: 100,
    };
    let result = WinNetSource::new().tcp_exchange(target, b"GET / HTTP/1.1\r\n\r\n", limits);
    assert!(result.is_err());
}

#[test]
fn fails_when_nothing_listens_for_tcp() {
    use spiderred_core::net_source::TcpLimits;
    // Bind and drop to find a port that nobody uses right now.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("free port");
    let port = listener.local_addr().expect("address").port();
    let target = std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, port);
    drop(listener);
    let limits = TcpLimits {
        timeout: std::time::Duration::from_secs(1),
        max_bytes: 100,
    };
    let result = WinNetSource::new().tcp_exchange(target, b"GET / HTTP/1.1\r\n\r\n", limits);
    assert!(result.is_err());
}
