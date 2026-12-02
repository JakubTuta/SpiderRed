//! Active discovery rules that need no I/O: which addresses a sweep asks, and its status.
//!
//! The limits here are the ones approved in ADR-015.

use std::net::{IpAddr, Ipv4Addr};

use jiff::Timestamp;

use crate::model::{IpScope, ip_scope};
use crate::net_source::RawNetwork;

/// A subnet with a shorter prefix than this (more than 1022 hosts) is cut down to this PC's own
/// /24, so one sweep never asks more than 1024 addresses.
const WIDEST_PREFIX: u8 = 22;

/// The prefix used when the subnet is wider than [`WIDEST_PREFIX`].
const FALLBACK_PREFIX: u8 = 24;

/// Whether a sweep is running and when the last one finished.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiscoveryStatus {
    /// A sweep is running now.
    pub searching: bool,
    /// When the last sweep ended, if one has.
    pub last_search_at: Option<Timestamp>,
}

/// The addresses a sweep asks: every host address in this PC's own private IPv4 subnet, except
/// this PC's own addresses.
///
/// Empty when there is no IPv4 address, when the address is not a private (LAN) one, or when the
/// subnet has no other hosts (prefix 31 or 32).
pub fn sweep_targets(net: &RawNetwork) -> Vec<Ipv4Addr> {
    let own: Vec<Ipv4Addr> = net
        .local_ips
        .iter()
        .filter_map(|ip| match ip {
            IpAddr::V4(v4) => Some(*v4),
            IpAddr::V6(_) => None,
        })
        .collect();
    let (Some(&first), Some(prefix_len)) = (own.first(), net.ipv4_prefix_len) else {
        return Vec::new();
    };
    if ip_scope(IpAddr::V4(first)) != IpScope::Lan || !(1..=30).contains(&prefix_len) {
        return Vec::new();
    }

    let prefix_len = if prefix_len < WIDEST_PREFIX {
        FALLBACK_PREFIX
    } else {
        prefix_len
    };
    let mask = u32::MAX << (32 - u32::from(prefix_len));
    let network = u32::from(first) & mask;
    let broadcast = network | !mask;

    (network + 1..broadcast)
        .map(Ipv4Addr::from)
        .filter(|ip| !own.contains(ip) && ip_scope(IpAddr::V4(*ip)) == IpScope::Lan)
        .collect()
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
}
