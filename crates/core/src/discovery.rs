//! Active discovery rules that need no I/O: which addresses a sweep asks, and its status.
//!
//! The limits here are the ones approved in ADR-015.

use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};

use jiff::Timestamp;

use crate::api::HomeTraffic;
use crate::model::{IpScope, MacAddress, ip_scope};
use crate::net_source::RawNetwork;

/// A subnet with a shorter prefix than this (more than 1022 hosts) is swept only in this PC's
/// own /24, so one sweep never asks more than 1024 addresses.
const WIDEST_PREFIX: u8 = 22;

/// The prefix swept when the subnet is wider than [`WIDEST_PREFIX`].
const SWEPT_PREFIX: u8 = 24;

/// Whether a sweep is running and when the last one finished.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiscoveryStatus {
    /// A sweep is running now.
    pub searching: bool,
    /// When the last sweep ended, if one has.
    pub last_search_at: Option<Timestamp>,
    /// Whether the router shares its byte counters. `None` until known.
    pub router_shares_traffic: Option<bool>,
    /// The latest whole-home speed, if one was measured.
    pub home_traffic: Option<HomeTraffic>,
    /// The network is not the remembered home network, so it is not searched.
    pub elsewhere: bool,
}

/// The addresses a sweep asks: every host address in this PC's own private IPv4 subnet, except
/// this PC's own addresses. A subnet wider than a /22 is swept only in this PC's own /24.
///
/// Empty when there is no IPv4 address, when the address is not a private (LAN) one, or when the
/// subnet has no other hosts (prefix 31 or 32).
pub fn sweep_targets(net: &RawNetwork) -> Vec<Ipv4Addr> {
    let Some(range) = SubnetRange::of(net, Reach::Sweep) else {
        return Vec::new();
    };
    (range.network + 1..range.broadcast)
        .map(Ipv4Addr::from)
        .filter(|ip| !range.own.contains(ip) && ip_scope(IpAddr::V4(*ip)) == IpScope::Lan)
        .collect()
}

/// Where a hint about a device came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HintSource {
    /// mDNS and DNS-SD (Apple, Google, printers, many smart devices).
    Mdns,
    /// UPnP device description found through SSDP.
    Ssdp,
    /// NetBIOS node status (Windows PCs, NAS boxes, printers).
    Netbios,
    /// A reverse DNS lookup on the router or another LAN DNS server.
    Dns,
    /// The list of devices a router connector reads from the router (ADR-035): the name the
    /// router has for the device, from its address handout.
    Router,
}

impl From<HintSource> for crate::api::NameSource {
    fn from(source: HintSource) -> Self {
        match source {
            HintSource::Mdns => Self::Mdns,
            HintSource::Ssdp => Self::Ssdp,
            HintSource::Netbios => Self::Netbios,
            HintSource::Dns => Self::Dns,
            HintSource::Router => Self::Router,
        }
    }
}

impl HintSource {
    /// The text saved in the database.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mdns => "mdns",
            Self::Ssdp => "ssdp",
            Self::Netbios => "netbios",
            Self::Dns => "dns",
            Self::Router => "router",
        }
    }

    /// The source for a saved text, if it is one of ours.
    pub fn parse(text: &str) -> Option<Self> {
        [
            Self::Mdns,
            Self::Ssdp,
            Self::Netbios,
            Self::Dns,
            Self::Router,
        ]
        .into_iter()
        .find(|source| source.as_str() == text)
    }
}

/// Something a device said about itself when asked, tied to its network address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceHint {
    /// The address that answered.
    pub ip: IpAddr,
    /// How it was found out.
    pub source: HintSource,
    /// What the device calls itself.
    pub name: Option<String>,
    /// Its model, as it says.
    pub model: Option<String>,
    /// Services it offers, such as `_googlecast._tcp`.
    pub services: Vec<String>,
}

/// Most services kept for one device.
const MAX_SERVICES_PER_DEVICE: usize = 16;

/// Joins hints of the same address and source into one: the first name and model win, services
/// are combined. The order of first appearance is kept.
pub fn merge_hints(hints: Vec<DeviceHint>) -> Vec<DeviceHint> {
    let mut merged: Vec<DeviceHint> = Vec::new();
    for hint in hints {
        let Some(existing) = merged
            .iter_mut()
            .find(|known| known.ip == hint.ip && known.source == hint.source)
        else {
            merged.push(hint);
            continue;
        };
        if existing.name.is_none() {
            existing.name = hint.name;
        }
        if existing.model.is_none() {
            existing.model = hint.model;
        }
        for service in hint.services {
            if !existing.services.contains(&service)
                && existing.services.len() < MAX_SERVICES_PER_DEVICE
            {
                existing.services.push(service);
            }
        }
    }
    merged
}

/// The UDP ports SpiderRed may talk to on one device of the local network.
const DEVICE_UDP_PORTS: [u16; 2] = [137, 5353];

/// The DNS port.
const DNS_PORT: u16 = 53;

/// Whether SpiderRed may send a UDP packet to `target` (ADR-015). Allowed:
///
/// - the mDNS group `224.0.0.251:5353`,
/// - the SSDP group `239.255.255.250:1900`,
/// - a device in this PC's own subnet, on a name-service port (NetBIOS or mDNS),
/// - a DNS server inside the LAN, on port 53.
///
/// Everything else, and in particular every internet address, is refused.
pub fn allowed_udp_target(target: SocketAddrV4, net: &RawNetwork) -> bool {
    let (ip, port) = (*target.ip(), target.port());
    if ip == MDNS_GROUP {
        return port == MDNS_PORT;
    }
    if ip == SSDP_GROUP {
        return port == SSDP_PORT;
    }
    if port == DNS_PORT {
        return net.dns_servers.contains(&IpAddr::V4(ip))
            && ip_scope(IpAddr::V4(ip)) == IpScope::Lan;
    }
    DEVICE_UDP_PORTS.contains(&port) && in_own_subnet(ip, net)
}

/// Whether SpiderRed may open a TCP connection to `target` (ADR-017): another device of this
/// PC's own private subnet. The caller must also check that the address belongs to the device
/// that was meant (the one that answered a search, or the router).
pub fn allowed_tcp_target(target: SocketAddrV4, net: &RawNetwork) -> bool {
    target.port() != 0 && in_own_subnet(*target.ip(), net)
}

/// The mDNS group address and port (RFC 6762).
const MDNS_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;
/// The SSDP group address and port.
const SSDP_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SSDP_PORT: u16 = 1900;

/// Whether a sweep asks fewer addresses than the subnet has, because the subnet is wider than a
/// /22. The router and the devices outside the swept /24 are still reached when they are
/// known, only a search does not find them.
pub fn sweep_is_cut(net: &RawNetwork) -> bool {
    SubnetRange::of(net, Reach::Subnet).is_some()
        && net.ipv4_prefix_len.is_some_and(|len| len < WIDEST_PREFIX)
}

/// What a search may do on the network this PC is on now. Searching asks every address of the
/// subnet, so it is done only at home: ground rule 3, own network only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeCheck {
    /// This is the home network, or there is nothing to compare with. Search.
    Home,
    /// No home network is remembered yet and the router answered: this one becomes the home
    /// network. Search.
    Remember(MacAddress),
    /// A different router than the home network has. Do not search.
    Elsewhere,
    /// A home network is remembered but this one's router did not answer, so it cannot be
    /// told apart. Do not search this time.
    Unsure,
}

/// Compares the router's hardware address on this network with the remembered home network.
pub fn check_home(saved: Option<MacAddress>, router: Option<MacAddress>) -> HomeCheck {
    match (saved, router) {
        (None, Some(router)) => HomeCheck::Remember(router),
        (None, None) => HomeCheck::Home,
        (Some(saved), Some(router)) if saved == router => HomeCheck::Home,
        (Some(_), Some(_)) => HomeCheck::Elsewhere,
        (Some(_), None) => HomeCheck::Unsure,
    }
}

/// Whether `ip` is another device of this PC's own private subnet, the whole of it, also when a
/// sweep covers less. False for this PC, the network address and the broadcast address.
pub fn in_own_subnet(ip: Ipv4Addr, net: &RawNetwork) -> bool {
    let Some(range) = SubnetRange::of(net, Reach::Subnet) else {
        return false;
    };
    let value = u32::from(ip);
    value > range.network
        && value < range.broadcast
        && !range.own.contains(&ip)
        && ip_scope(IpAddr::V4(ip)) == IpScope::Lan
}

/// Which part of the own subnet a [`SubnetRange`] covers.
#[derive(Clone, Copy)]
enum Reach {
    /// The whole subnet.
    Subnet,
    /// What a sweep asks: the subnet, or this PC's own /24 when the subnet is wider than a /22.
    Sweep,
}

/// The host range of this PC's own subnet.
struct SubnetRange {
    own: Vec<Ipv4Addr>,
    network: u32,
    broadcast: u32,
}

impl SubnetRange {
    /// `None` without a private IPv4 address and a usable prefix.
    fn of(net: &RawNetwork, reach: Reach) -> Option<Self> {
        let own: Vec<Ipv4Addr> = net
            .local_ips
            .iter()
            .filter_map(|ip| match ip {
                IpAddr::V4(v4) => Some(*v4),
                IpAddr::V6(_) => None,
            })
            .collect();
        let (&first, prefix_len) = (own.first()?, net.ipv4_prefix_len?);
        if ip_scope(IpAddr::V4(first)) != IpScope::Lan || !(1..=30).contains(&prefix_len) {
            return None;
        }
        let prefix_len = match reach {
            Reach::Sweep if prefix_len < WIDEST_PREFIX => SWEPT_PREFIX,
            _ => prefix_len,
        };
        let mask = u32::MAX << (32 - u32::from(prefix_len));
        let network = u32::from(first) & mask;
        Some(Self {
            own,
            network,
            broadcast: network | !mask,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::AdapterKind;
    use crate::model::MacAddress;

    fn net(local: &[&str], prefix_len: Option<u8>) -> RawNetwork {
        RawNetwork {
            interface_index: 7,
            adapter_name: "Ethernet".into(),
            adapter_description: "Test".into(),
            kind: AdapterKind::Ethernet,
            mac: MacAddress::new([0, 1, 2, 3, 4, 5]),
            local_ips: local.iter().map(|text| text.parse().unwrap()).collect(),
            ipv4_prefix_len: prefix_len,
            gateways: vec![],
            dns_servers: vec![],
            ipv6_prefixes: Vec::new(),
        }
    }

    fn ip(text: &str) -> Ipv4Addr {
        text.parse().unwrap()
    }

    #[test]
    fn lists_every_other_host_when_subnet_is_a_slash_24() {
        let targets = sweep_targets(&net(&["192.168.1.57"], Some(24)));
        assert_eq!(targets.len(), 253, "254 hosts minus this PC");
        assert_eq!(targets.first(), Some(&ip("192.168.1.1")));
        assert_eq!(targets.last(), Some(&ip("192.168.1.254")));
        assert!(!targets.contains(&ip("192.168.1.57")));
        assert!(!targets.contains(&ip("192.168.1.0")));
        assert!(!targets.contains(&ip("192.168.1.255")));
    }

    #[test]
    fn skips_every_ipv4_address_of_this_pc() {
        let targets = sweep_targets(&net(&["192.168.1.57", "192.168.1.58"], Some(24)));
        assert_eq!(targets.len(), 252);
    }

    #[test]
    fn ignores_ipv6_addresses_of_this_pc() {
        let targets = sweep_targets(&net(&["fe80::1", "192.168.1.57"], Some(24)));
        assert_eq!(targets.len(), 253);
    }

    #[test]
    fn keeps_a_slash_22_whole() {
        let targets = sweep_targets(&net(&["10.0.1.5"], Some(22)));
        assert_eq!(targets.len(), 1021, "1022 hosts minus this PC");
        assert!(targets.contains(&ip("10.0.0.1")));
        assert!(targets.contains(&ip("10.0.3.254")));
    }

    #[test]
    fn cuts_a_wide_subnet_to_this_pcs_own_slash_24() {
        let targets = sweep_targets(&net(&["10.20.30.40"], Some(16)));
        assert_eq!(targets.len(), 253);
        assert!(targets.iter().all(|t| t.octets()[..3] == [10, 20, 30]));
    }

    #[test]
    fn counts_the_whole_subnet_as_the_own_one_but_sweeps_only_the_own_slash_24() {
        let net = net(&["10.20.30.40"], Some(16));
        assert!(in_own_subnet(ip("10.20.99.7"), &net), "same /16");
        assert!(!in_own_subnet(ip("10.21.0.7"), &net), "another /16");
        assert!(!in_own_subnet(ip("10.20.30.40"), &net), "this PC");
        assert!(!sweep_targets(&net).contains(&ip("10.20.99.7")));
    }

    #[test]
    fn says_when_a_sweep_covers_less_than_the_subnet() {
        assert!(sweep_is_cut(&net(&["10.20.30.40"], Some(16))));
        assert!(sweep_is_cut(&net(&["10.20.30.40"], Some(21))));
        assert!(!sweep_is_cut(&net(&["10.0.1.5"], Some(22))));
        assert!(!sweep_is_cut(&net(&["192.168.1.5"], Some(24))));
        assert!(
            !sweep_is_cut(&net(&["8.8.8.8"], Some(16))),
            "no private subnet"
        );
        assert!(!sweep_is_cut(&net(&["fe80::1"], Some(16))), "no IPv4");
    }

    #[test]
    fn lists_hosts_of_a_small_subnet() {
        let targets = sweep_targets(&net(&["192.168.1.5"], Some(29)));
        assert_eq!(
            targets,
            [
                "192.168.1.1",
                "192.168.1.2",
                "192.168.1.3",
                "192.168.1.4",
                "192.168.1.6"
            ]
            .map(ip)
        );
    }

    #[test]
    fn is_empty_when_there_are_no_other_hosts() {
        assert!(sweep_targets(&net(&["192.168.1.5"], Some(31))).is_empty());
        assert!(sweep_targets(&net(&["192.168.1.5"], Some(32))).is_empty());
        assert!(sweep_targets(&net(&["192.168.1.5"], Some(0))).is_empty());
    }

    #[test]
    fn is_empty_when_the_subnet_is_not_private() {
        assert!(sweep_targets(&net(&["8.8.8.8"], Some(24))).is_empty());
        assert!(sweep_targets(&net(&["100.64.0.9"], Some(24))).is_empty());
    }

    #[test]
    fn is_empty_without_an_ipv4_address_or_prefix() {
        assert!(sweep_targets(&net(&["fe80::1"], Some(64))).is_empty());
        assert!(sweep_targets(&net(&["192.168.1.5"], None)).is_empty());
        assert!(sweep_targets(&net(&[], Some(24))).is_empty());
    }

    fn net_with_dns(dns: &[&str]) -> RawNetwork {
        RawNetwork {
            dns_servers: dns.iter().map(|text| text.parse().unwrap()).collect(),
            gateways: vec!["192.168.1.1".parse().unwrap()],
            ..net(&["192.168.1.57"], Some(24))
        }
    }

    fn target(text: &str) -> SocketAddrV4 {
        text.parse().unwrap()
    }

    #[test]
    fn allows_the_two_multicast_groups_only_on_their_own_ports() {
        let net = net_with_dns(&[]);
        assert!(allowed_udp_target(target("224.0.0.251:5353"), &net));
        assert!(allowed_udp_target(target("239.255.255.250:1900"), &net));
        assert!(!allowed_udp_target(target("224.0.0.251:80"), &net));
        assert!(!allowed_udp_target(target("239.255.255.250:5353"), &net));
        assert!(!allowed_udp_target(target("224.0.0.252:5353"), &net));
        assert!(!allowed_udp_target(target("255.255.255.255:137"), &net));
    }

    #[test]
    fn allows_name_service_ports_on_devices_in_the_own_subnet() {
        let net = net_with_dns(&[]);
        assert!(allowed_udp_target(target("192.168.1.30:137"), &net));
        assert!(allowed_udp_target(target("192.168.1.30:5353"), &net));
        assert!(allowed_udp_target(target("192.168.1.1:5353"), &net));
        assert!(!allowed_udp_target(target("192.168.1.30:80"), &net));
        assert!(!allowed_udp_target(target("192.168.1.30:53"), &net));
        assert!(
            !allowed_udp_target(target("192.168.1.255:137"), &net),
            "broadcast"
        );
        assert!(
            !allowed_udp_target(target("192.168.1.57:137"), &net),
            "this PC"
        );
        assert!(
            !allowed_udp_target(target("192.168.2.30:137"), &net),
            "another subnet"
        );
        assert!(!allowed_udp_target(target("8.8.8.8:137"), &net));
    }

    #[test]
    fn allows_dns_only_to_lan_servers_of_this_pc() {
        let net = net_with_dns(&["192.168.1.1", "8.8.8.8"]);
        assert!(allowed_udp_target(target("192.168.1.1:53"), &net));
        assert!(
            !allowed_udp_target(target("8.8.8.8:53"), &net),
            "public resolver"
        );
        assert!(
            !allowed_udp_target(target("192.168.1.9:53"), &net),
            "not this PC's server"
        );
    }

    #[test]
    fn remembers_the_first_router_and_searches_there() {
        let router = MacAddress::new([1, 2, 3, 4, 5, 6]);
        assert_eq!(check_home(None, Some(router)), HomeCheck::Remember(router));
        assert_eq!(check_home(None, None), HomeCheck::Home);
    }

    #[test]
    fn searches_only_where_the_router_is_the_remembered_one() {
        let home = MacAddress::new([1, 2, 3, 4, 5, 6]);
        let other = MacAddress::new([6, 5, 4, 3, 2, 1]);
        assert_eq!(check_home(Some(home), Some(home)), HomeCheck::Home);
        assert_eq!(check_home(Some(home), Some(other)), HomeCheck::Elsewhere);
        assert_eq!(check_home(Some(home), None), HomeCheck::Unsure);
    }

    #[test]
    fn allows_nothing_without_a_private_network() {
        let net = net(&["8.8.8.8"], Some(24));
        assert!(!allowed_udp_target(target("8.8.8.9:137"), &net));
        assert!(allowed_udp_target(target("224.0.0.251:5353"), &net));
    }

    #[test]
    fn names_hint_sources_for_the_database_and_back() {
        for source in [
            HintSource::Mdns,
            HintSource::Ssdp,
            HintSource::Netbios,
            HintSource::Dns,
        ] {
            assert_eq!(HintSource::parse(source.as_str()), Some(source));
        }
        assert_eq!(HintSource::parse("other"), None);
    }

    fn hint(source: HintSource, name: Option<&str>, services: &[&str]) -> DeviceHint {
        DeviceHint {
            ip: "192.168.1.30".parse().unwrap(),
            source,
            name: name.map(str::to_owned),
            model: None,
            services: services.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn merges_hints_of_the_same_address_and_source() {
        let merged = merge_hints(vec![
            hint(HintSource::Mdns, None, &["_ipp._tcp"]),
            hint(
                HintSource::Mdns,
                Some("Printer"),
                &["_ipp._tcp", "_printer._tcp"],
            ),
            hint(HintSource::Mdns, Some("Other"), &[]),
            hint(HintSource::Netbios, Some("PC"), &[]),
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name.as_deref(), Some("Printer"));
        assert_eq!(merged[0].services, ["_ipp._tcp", "_printer._tcp"]);
        assert_eq!(merged[1].source, HintSource::Netbios);
    }

    #[test]
    fn allows_tcp_only_to_other_devices_of_the_own_subnet() {
        let net = net_with_dns(&[]);
        assert!(allowed_tcp_target(target("192.168.1.30:8008"), &net));
        assert!(allowed_tcp_target(target("192.168.1.1:5000"), &net));
        assert!(!allowed_tcp_target(target("192.168.1.30:0"), &net));
        assert!(
            !allowed_tcp_target(target("192.168.1.57:80"), &net),
            "this PC"
        );
        assert!(
            !allowed_tcp_target(target("192.168.2.30:80"), &net),
            "another subnet"
        );
        assert!(!allowed_tcp_target(target("8.8.8.8:80"), &net));
        assert!(!allowed_tcp_target(target("127.0.0.1:80"), &net));
        assert!(!allowed_tcp_target(target("224.0.0.251:80"), &net));
    }
}
