//! Events of the `Microsoft-Windows-Kernel-Network` provider: bytes sent or received.
//!
//! The provider (`{7DD42A49-5329-4832-8DFD-43D979153A88}`) reports every TCP and UDP send and receive with the process that owns the
//! connection. The event numbers and field order come from the provider's manifest
//! (`wevtutil gp Microsoft-Windows-Kernel-Network /ge /gm`):
//!
//! | Event | What |
//! |---|---|
//! | 10, 11 | TCP over IPv4, sent, received |
//! | 26, 27 | TCP over IPv6, sent, received |
//! | 42, 43 | UDP over IPv4, sent, received |
//! | 58, 59 | UDP over IPv6, sent, received |
//!
//! Each starts with the process id, the number of bytes, the destination address, the source
//! address, the destination port and the source port. More fields follow that are not needed.
//! Addresses are in network order. IPv4 addresses are 4 bytes, IPv6 addresses 16.
//!
//! The manifest calls the events "from source to destination" for both directions, so for a
//! received event the source is the other side. Nothing here depends on which side is which:
//! only the direction (from the event number) and the process matter.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::Reader;
use crate::model::{IpScope, ip_scope};

/// Keyword that selects the IPv4 events.
pub const KEYWORD_IPV4: u64 = 0x10;
/// Keyword that selects the IPv6 events.
pub const KEYWORD_IPV6: u64 = 0x20;

/// Which way the bytes went, from this PC's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Bytes left this PC.
    Sent,
    /// Bytes arrived at this PC.
    Received,
}

/// The kind of traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// TCP: web pages, downloads, most programs.
    Tcp,
    /// UDP: video calls, games, QUIC (HTTP/3), name lookups.
    Udp,
}

/// Bytes that one process sent or received in one event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowBytes {
    /// The process that owns the connection.
    pub pid: u32,
    /// TCP or UDP.
    pub transport: Transport,
    /// Sent or received.
    pub direction: Direction,
    /// How many bytes the event reports.
    pub bytes: u32,
    /// The source address as the event names it.
    pub source: IpAddr,
    /// The destination address as the event names it.
    pub destination: IpAddr,
}

impl FlowBytes {
    /// Whether the traffic never left this PC (a program talking to another on `127.0.0.1`).
    /// It is not network use and is left out of the numbers.
    pub fn is_loopback(&self) -> bool {
        self.source.is_loopback() || self.destination.is_loopback()
    }

    /// The address on the other side of the connection (ADR-023).
    ///
    /// By the manifest that is the destination of a send and the source of a receive. If that
    /// would name a local address while the other one is on the internet, the event names them
    /// the other way round, and the internet address is the one meant: a program that talks to
    /// a website talks to that address, never to its own.
    pub fn remote(&self) -> IpAddr {
        let (expected, other) = match self.direction {
            Direction::Sent => (self.destination, self.source),
            Direction::Received => (self.source, self.destination),
        };
        if ip_scope(expected) != IpScope::Internet && ip_scope(other) == IpScope::Internet {
            other
        } else {
            expected
        }
    }
}

/// What an event number means: transport, direction and address size.
struct Layout {
    transport: Transport,
    direction: Direction,
    v6: bool,
}

fn layout(event_id: u16) -> Option<Layout> {
    let (transport, direction, v6) = match event_id {
        10 => (Transport::Tcp, Direction::Sent, false),
        11 => (Transport::Tcp, Direction::Received, false),
        26 => (Transport::Tcp, Direction::Sent, true),
        27 => (Transport::Tcp, Direction::Received, true),
        42 => (Transport::Udp, Direction::Sent, false),
        43 => (Transport::Udp, Direction::Received, false),
        58 => (Transport::Udp, Direction::Sent, true),
        59 => (Transport::Udp, Direction::Received, true),
        _ => return None,
    };
    Some(Layout {
        transport,
        direction,
        v6,
    })
}

/// Reads one event. `None` for an event this does not count (connection set-up, retransmits,
/// other versions) and for a payload that is too short.
pub fn parse(event_id: u16, version: u8, payload: &[u8]) -> Option<FlowBytes> {
    if version != 0 {
        return None;
    }
    let layout = layout(event_id)?;
    let mut reader = Reader::new(payload);
    let pid = reader.u32_le()?;
    let bytes = reader.u32_le()?;
    let (destination, source) = if layout.v6 {
        (
            IpAddr::V6(Ipv6Addr::from(reader.take::<16>()?)),
            IpAddr::V6(Ipv6Addr::from(reader.take::<16>()?)),
        )
    } else {
        (
            IpAddr::V4(Ipv4Addr::from(reader.take::<4>()?)),
            IpAddr::V4(Ipv4Addr::from(reader.take::<4>()?)),
        )
    };
    // The ports follow. They are not used, but a payload that stops before them is damaged.
    reader.take::<4>()?;
    Some(FlowBytes {
        pid,
        transport: layout.transport,
        direction: layout.direction,
        bytes,
        source,
        destination,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A payload as the provider writes it: pid, size, destination, source, ports, then the
    /// fields that are not read.
    fn payload_v4(pid: u32, size: u32, destination: [u8; 4], source: [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&pid.to_le_bytes());
        bytes.extend_from_slice(&size.to_le_bytes());
        bytes.extend_from_slice(&destination);
        bytes.extend_from_slice(&source);
        bytes.extend_from_slice(&[0x01, 0xBB]); // destination port 443, network order
        bytes.extend_from_slice(&[0xC3, 0x50]); // source port 50000
        bytes.extend_from_slice(&[0; 20]); // start time, end time, sequence number, connection
        bytes
    }

    fn payload_v6(pid: u32, size: u32, destination: [u8; 16], source: [u8; 16]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&pid.to_le_bytes());
        bytes.extend_from_slice(&size.to_le_bytes());
        bytes.extend_from_slice(&destination);
        bytes.extend_from_slice(&source);
        bytes.extend_from_slice(&[0x01, 0xBB, 0xC3, 0x50]);
        bytes.extend_from_slice(&[0; 20]);
        bytes
    }

    #[test]
    fn reads_a_tcp_send_over_ipv4() {
        let payload = payload_v4(4242, 1500, [93, 184, 216, 34], [192, 168, 1, 57]);
        let flow = parse(10, 0, &payload).unwrap();
        assert_eq!(flow.pid, 4242);
        assert_eq!(flow.bytes, 1500);
        assert_eq!(flow.transport, Transport::Tcp);
        assert_eq!(flow.direction, Direction::Sent);
        assert_eq!(flow.destination, "93.184.216.34".parse::<IpAddr>().unwrap());
        assert_eq!(flow.source, "192.168.1.57".parse::<IpAddr>().unwrap());
        assert!(!flow.is_loopback());
    }

    #[test]
    fn knows_every_counted_event_number() {
        let v4 = payload_v4(1, 10, [1, 2, 3, 4], [5, 6, 7, 8]);
        let v6 = payload_v6(1, 10, [1; 16], [2; 16]);
        let expected = [
            (10, Transport::Tcp, Direction::Sent, false),
            (11, Transport::Tcp, Direction::Received, false),
            (26, Transport::Tcp, Direction::Sent, true),
            (27, Transport::Tcp, Direction::Received, true),
            (42, Transport::Udp, Direction::Sent, false),
            (43, Transport::Udp, Direction::Received, false),
            (58, Transport::Udp, Direction::Sent, true),
            (59, Transport::Udp, Direction::Received, true),
        ];
        for (id, transport, direction, v6_event) in expected {
            let payload = if v6_event { &v6 } else { &v4 };
            assert!(parse(id, 0, payload).is_some(), "event {id}");
            let flow = parse(id, 0, payload).unwrap();
            assert_eq!(flow.transport, transport, "event {id}");
            assert_eq!(flow.direction, direction, "event {id}");
            assert_eq!(flow.destination.is_ipv6(), v6_event, "event {id}");
        }
    }

    #[test]
    fn reads_an_ipv6_address() {
        let mut destination = [0; 16];
        destination[0] = 0x26;
        destination[1] = 0x06;
        destination[15] = 0x01;
        let payload = payload_v6(7, 99, destination, [0; 16]);
        let flow = parse(27, 0, &payload).unwrap();
        assert_eq!(flow.destination, "2606::1".parse::<IpAddr>().unwrap());
        assert_eq!(flow.source, "::".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn ignores_events_that_are_not_bytes() {
        let payload = payload_v4(1, 10, [1, 2, 3, 4], [5, 6, 7, 8]);
        // Connection attempted, closed, retransmit, established, copied by the protocol.
        for id in [12, 13, 14, 15, 16, 17, 18, 28, 34, 49, 0, 9999] {
            assert!(parse(id, 0, &payload).is_none(), "event {id}");
        }
    }

    #[test]
    fn ignores_an_unknown_version() {
        let payload = payload_v4(1, 10, [1, 2, 3, 4], [5, 6, 7, 8]);
        assert!(parse(10, 1, &payload).is_none());
    }

    #[test]
    fn never_reads_past_the_end() {
        let payload = payload_v4(1, 10, [1, 2, 3, 4], [5, 6, 7, 8]);
        // The first 20 bytes hold everything that is read.
        assert!(parse(10, 0, &payload[..20]).is_some());
        for length in 0..20 {
            assert!(parse(10, 0, &payload[..length]).is_none(), "{length}");
        }
        // An IPv6 event cut short.
        let v6 = payload_v6(1, 10, [1; 16], [2; 16]);
        for length in 0..44 {
            assert!(parse(26, 0, &v6[..length]).is_none(), "{length}");
        }
        assert!(parse(10, 0, &[]).is_none());
    }

    #[test]
    fn spots_loopback_traffic() {
        let payload = payload_v4(1, 10, [127, 0, 0, 1], [127, 0, 0, 1]);
        assert!(parse(10, 0, &payload).unwrap().is_loopback());
        let payload = payload_v4(1, 10, [127, 0, 0, 1], [192, 168, 1, 5]);
        assert!(parse(10, 0, &payload).unwrap().is_loopback());
        let mut v6 = [0; 16];
        v6[15] = 1;
        let payload = payload_v6(1, 10, v6, v6);
        assert!(parse(26, 0, &payload).unwrap().is_loopback());
    }

    const HOME: [u8; 4] = [192, 168, 1, 57];
    const SERVER: [u8; 4] = [93, 184, 216, 34];

    #[test]
    fn names_the_destination_of_a_send_and_the_source_of_a_receive_as_remote() {
        // A send goes from this PC (source) to the server (destination).
        let sent = parse(10, 0, &payload_v4(1, 10, SERVER, HOME)).unwrap();
        assert_eq!(sent.remote(), IpAddr::from(SERVER));
        // A receive comes from the server (source) to this PC (destination).
        let received = parse(11, 0, &payload_v4(1, 10, HOME, SERVER)).unwrap();
        assert_eq!(received.remote(), IpAddr::from(SERVER));
    }

    #[test]
    fn finds_the_internet_address_when_the_event_names_the_two_sides_the_other_way_round() {
        let sent = parse(10, 0, &payload_v4(1, 10, HOME, SERVER)).unwrap();
        assert_eq!(sent.remote(), IpAddr::from(SERVER));
        let received = parse(11, 0, &payload_v4(1, 10, SERVER, HOME)).unwrap();
        assert_eq!(received.remote(), IpAddr::from(SERVER));
    }

    #[test]
    fn keeps_the_expected_side_when_both_are_on_the_home_network() {
        let nas = [192, 168, 1, 20];
        let sent = parse(10, 0, &payload_v4(1, 10, nas, HOME)).unwrap();
        assert_eq!(sent.remote(), IpAddr::from(nas));
        let received = parse(11, 0, &payload_v4(1, 10, HOME, nas)).unwrap();
        assert_eq!(received.remote(), IpAddr::from(nas));
    }

    #[test]
    fn reads_the_remote_of_an_ipv6_flow() {
        let mut server = [0_u8; 16];
        server[0] = 0x26;
        server[1] = 0x06;
        server[15] = 0x01;
        let mut home = [0_u8; 16];
        home[0] = 0xfe;
        home[1] = 0x80;
        home[15] = 0x02;
        let sent = parse(26, 0, &payload_v6(1, 10, server, home)).unwrap();
        assert_eq!(sent.remote(), IpAddr::from(server));
    }
}
