//! Chooses which adapter is "the" network connection. Safe, pure code.

use spiderred_core::api::AdapterKind;
use spiderred_core::net_source::RawNetwork;

use crate::ffi::adapters::Adapter;

/// `IF_TYPE_ETHERNET_CSMACD`.
const IF_TYPE_ETHERNET: u32 = 6;
/// `IF_TYPE_SOFTWARE_LOOPBACK`.
const IF_TYPE_LOOPBACK: u32 = 24;
/// `IF_TYPE_IEEE80211`.
const IF_TYPE_WIFI: u32 = 71;
/// `IF_TYPE_TUNNEL`.
const IF_TYPE_TUNNEL: u32 = 131;

/// The adapter that is up, has a hardware address and an IPv4 default gateway, preferring the
/// lowest IPv4 metric. Virtual adapters such as WSL or Hyper-V switches have no gateway and
/// are skipped. `None` means this PC is not connected to a network with a router.
pub(crate) fn select(adapters: &[Adapter]) -> Option<&Adapter> {
    adapters
        .iter()
        .filter(|a| a.is_up && a.mac.is_some())
        .filter(|a| a.if_type != IF_TYPE_LOOPBACK && a.if_type != IF_TYPE_TUNNEL)
        .filter(|a| a.gateways.iter().any(std::net::IpAddr::is_ipv4))
        .min_by_key(|a| (a.ipv4_metric, a.if_index))
}

/// Converts the chosen adapter to the shape the core crate understands.
pub(crate) fn to_raw_network(adapter: &Adapter) -> Option<RawNetwork> {
    Some(RawNetwork {
        interface_index: adapter.if_index,
        adapter_name: adapter.name.clone(),
        adapter_description: adapter.description.clone(),
        kind: match adapter.if_type {
            IF_TYPE_ETHERNET => AdapterKind::Ethernet,
            IF_TYPE_WIFI => AdapterKind::Wifi,
            _ => AdapterKind::Other,
        },
        mac: adapter.mac?,
        local_ips: adapter.ips.clone(),
        ipv4_prefix_len: adapter.ipv4_prefix_len,
        gateways: adapter.gateways.clone(),
        dns_servers: adapter.dns_servers.clone(),
        ipv6_prefixes: adapter.ipv6_prefixes.clone(),
    })
}

#[cfg(test)]
mod tests {
    use spiderred_core::model::MacAddress;

    use super::*;

    fn adapter(index: u32, if_type: u32, up: bool, gateway: Option<&str>, metric: u32) -> Adapter {
        Adapter {
            if_index: index,
            if_type,
            name: format!("adapter{index}"),
            description: String::new(),
            is_up: up,
            mac: Some(MacAddress::new([
                0,
                0,
                0,
                0,
                0,
                u8::try_from(index).unwrap(),
            ])),
            ips: vec![],
            ipv4_prefix_len: Some(24),
            ipv6_prefixes: vec![],
            gateways: gateway.map(|g| g.parse().unwrap()).into_iter().collect(),
            dns_servers: vec![],
            ipv4_metric: metric,
            dhcp_enabled: true,
        }
    }

    #[test]
    fn carries_the_ipv6_networks_of_the_adapter() {
        let mut chosen = adapter(1, IF_TYPE_ETHERNET, true, Some("192.168.1.1"), 10);
        chosen.ipv6_prefixes = vec![("2001:db8:1:2::57".parse().unwrap(), 64)];
        let network = to_raw_network(&chosen).unwrap();
        assert_eq!(network.ipv6_prefixes, chosen.ipv6_prefixes);
    }

    #[test]
    fn skips_adapters_without_gateway_like_wsl() {
        let adapters = [
            adapter(1, IF_TYPE_ETHERNET, true, None, 5000),
            adapter(2, IF_TYPE_ETHERNET, true, Some("192.168.1.1"), 25),
        ];
        assert_eq!(select(&adapters).map(|a| a.if_index), Some(2));
    }

    #[test]
    fn skips_adapters_that_are_down_loopback_or_tunnel() {
        let adapters = [
            adapter(1, IF_TYPE_WIFI, false, Some("192.168.1.1"), 10),
            adapter(2, IF_TYPE_LOOPBACK, true, Some("127.0.0.1"), 10),
            adapter(3, IF_TYPE_TUNNEL, true, Some("10.0.0.1"), 10),
        ];
        assert!(select(&adapters).is_none());
    }

    #[test]
    fn prefers_lowest_metric() {
        let adapters = [
            adapter(1, IF_TYPE_WIFI, true, Some("192.168.1.1"), 50),
            adapter(2, IF_TYPE_ETHERNET, true, Some("192.168.1.1"), 25),
        ];
        assert_eq!(select(&adapters).map(|a| a.if_index), Some(2));
    }

    #[test]
    fn ignores_ipv6_only_gateways() {
        let adapters = [adapter(1, IF_TYPE_ETHERNET, true, Some("fe80::1"), 10)];
        assert!(select(&adapters).is_none());
    }

    #[test]
    fn maps_interface_type_to_kind() {
        let wifi = to_raw_network(&adapter(1, IF_TYPE_WIFI, true, Some("10.0.0.1"), 1)).unwrap();
        assert_eq!(wifi.kind, AdapterKind::Wifi);
        let other = to_raw_network(&adapter(2, 53, true, Some("10.0.0.1"), 1)).unwrap();
        assert_eq!(other.kind, AdapterKind::Other);
    }
}
