//! Builds the [`NetworkSummary`] shown on the Overview screen.

use std::net::{IpAddr, Ipv4Addr};

use crate::api::{Device, NetworkSummary};
use crate::discovery::{DiscoveryStatus, sweep_is_cut};
use crate::net_source::RawNetwork;

/// Summarizes the primary network. `None` means this PC is offline.
pub fn network_summary(
    net: Option<&RawNetwork>,
    devices: &[Device],
    discovery: &DiscoveryStatus,
) -> NetworkSummary {
    let device_count = to_u32(devices.len());
    let online_device_count = to_u32(devices.iter().filter(|d| d.online).count());
    let searching = discovery.searching;
    let last_search_at = discovery.last_search_at;
    let Some(net) = net else {
        return NetworkSummary {
            device_count,
            online_device_count,
            searching,
            last_search_at,
            ..NetworkSummary::default()
        };
    };

    let local_ipv4 = net.local_ips.iter().find_map(|ip| match ip {
        IpAddr::V4(v4) => Some(*v4),
        IpAddr::V6(_) => None,
    });
    let local_ip = local_ipv4
        .map(IpAddr::V4)
        .or_else(|| net.local_ips.first().copied());
    let subnet = local_ipv4
        .zip(net.ipv4_prefix_len)
        .and_then(|(ip, len)| subnet_cidr(ip, len));

    NetworkSummary {
        connected: true,
        adapter_kind: Some(net.kind),
        adapter_name: Some(net.adapter_name.clone()),
        adapter_description: Some(net.adapter_description.clone()),
        local_ip: local_ip.map(|ip| ip.to_string()),
        subnet,
        gateway_ip: preferred(&net.gateways).map(|ip| ip.to_string()),
        dns_servers: unique_strings(&net.dns_servers),
        device_count,
        online_device_count,
        searching,
        search_limited: sweep_is_cut(net),
        other_network: discovery.elsewhere,
        last_search_at,
        home_traffic: discovery.home_traffic,
        router_shares_traffic: discovery.router_shares_traffic,
    }
}

/// The first IPv4 address, or else the first address.
fn preferred(ips: &[IpAddr]) -> Option<IpAddr> {
    ips.iter()
        .find(|ip| ip.is_ipv4())
        .or_else(|| ips.first())
        .copied()
}

fn unique_strings(ips: &[IpAddr]) -> Vec<String> {
    let mut seen = Vec::new();
    for ip in ips {
        let text = ip.to_string();
        if !seen.contains(&text) {
            seen.push(text);
        }
    }
    seen
}

/// `192.168.1.57` with prefix 24 gives `192.168.1.0/24`. Prefixes above 32 give `None`.
fn subnet_cidr(ip: Ipv4Addr, prefix_len: u8) -> Option<String> {
    if prefix_len > 32 {
        return None;
    }
    let mask = u32::MAX
        .checked_shl(32 - u32::from(prefix_len))
        .unwrap_or(0);
    let network = Ipv4Addr::from(u32::from(ip) & mask);
    Some(format!("{network}/{prefix_len}"))
}

fn to_u32(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;
    use crate::api::{AdapterKind, HomeTraffic};
    use crate::model::MacAddress;

    fn net() -> RawNetwork {
        RawNetwork {
            interface_index: 7,
            adapter_name: "Ethernet".into(),
            adapter_description: "Realtek".into(),
            kind: AdapterKind::Ethernet,
            mac: MacAddress::new([0, 1, 2, 3, 4, 5]),
            local_ips: vec!["fe80::1".parse().unwrap(), "192.168.1.57".parse().unwrap()],
            ipv4_prefix_len: Some(24),
            gateways: vec!["fe80::ff".parse().unwrap(), "192.168.1.1".parse().unwrap()],
            dns_servers: vec![
                "192.168.1.1".parse().unwrap(),
                "192.168.1.1".parse().unwrap(),
            ],
            ipv6_prefixes: Vec::new(),
        }
    }

    #[test]
    fn says_when_the_search_covers_less_than_the_network() {
        let mut wide = net();
        wide.ipv4_prefix_len = Some(16);
        let summary = network_summary(Some(&wide), &[], &DiscoveryStatus::default());
        assert!(summary.search_limited);
        let summary = network_summary(Some(&net()), &[], &DiscoveryStatus::default());
        assert!(!summary.search_limited);
    }

    #[test]
    fn summarizes_connected_network_preferring_ipv4() {
        let summary = network_summary(Some(&net()), &[], &DiscoveryStatus::default());
        assert!(summary.connected);
        assert_eq!(summary.local_ip.as_deref(), Some("192.168.1.57"));
        assert_eq!(summary.subnet.as_deref(), Some("192.168.1.0/24"));
        assert_eq!(summary.gateway_ip.as_deref(), Some("192.168.1.1"));
        assert_eq!(summary.dns_servers, vec!["192.168.1.1".to_owned()]);
        assert_eq!(summary.adapter_kind, Some(AdapterKind::Ethernet));
    }

    #[test]
    fn reports_offline_when_no_adapter() {
        let summary = network_summary(None, &[], &DiscoveryStatus::default());
        assert!(!summary.connected);
        assert_eq!(summary.local_ip, None);
        assert!(summary.dns_servers.is_empty());
    }

    #[test]
    fn reports_search_status_online_and_offline() {
        let ended = Timestamp::from_second(42).unwrap();
        let status = DiscoveryStatus {
            searching: true,
            last_search_at: Some(ended),
            ..DiscoveryStatus::default()
        };
        for net in [Some(net()), None] {
            let summary = network_summary(net.as_ref(), &[], &status);
            assert!(summary.searching);
            assert_eq!(summary.last_search_at, Some(ended));
        }
    }

    #[test]
    fn says_when_the_network_is_not_the_home_network() {
        let elsewhere = DiscoveryStatus {
            elsewhere: true,
            ..DiscoveryStatus::default()
        };
        assert!(network_summary(Some(&net()), &[], &elsewhere).other_network);
        assert!(!network_summary(Some(&net()), &[], &DiscoveryStatus::default()).other_network);
    }

    #[test]
    fn reports_whole_home_traffic_while_connected() {
        let measured = HomeTraffic {
            download_bytes_per_sec: 2_300_000,
            upload_bytes_per_sec: 120_000,
            measured_at: Timestamp::from_second(42).unwrap(),
        };
        let status = DiscoveryStatus {
            router_shares_traffic: Some(true),
            home_traffic: Some(measured),
            ..DiscoveryStatus::default()
        };
        let summary = network_summary(Some(&net()), &[], &status);
        assert_eq!(summary.home_traffic, Some(measured));
        assert_eq!(summary.router_shares_traffic, Some(true));

        let offline = network_summary(None, &[], &status);
        assert_eq!(offline.home_traffic, None, "no network, no traffic");
        assert_eq!(offline.router_shares_traffic, None);
    }

    #[test]
    fn computes_subnet_for_odd_prefixes() {
        let ip: Ipv4Addr = "10.20.30.40".parse().unwrap();
        assert_eq!(subnet_cidr(ip, 16).as_deref(), Some("10.20.0.0/16"));
        assert_eq!(subnet_cidr(ip, 0).as_deref(), Some("0.0.0.0/0"));
        assert_eq!(subnet_cidr(ip, 32).as_deref(), Some("10.20.30.40/32"));
        assert_eq!(subnet_cidr(ip, 33), None);
    }
}
