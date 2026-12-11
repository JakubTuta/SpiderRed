//! Turns raw TCP connections into the Activity list.

use std::collections::HashMap;
use std::net::IpAddr;

use jiff::Timestamp;

use crate::api::{Connection, Device, RemoteKind};
use crate::devices::clients_by_address;
use crate::dns_cache::DnsCache;
use crate::feed::port_words;
use crate::model::{DeviceId, IpScope, ip_scope};
use crate::net_source::{RawConnection, RawNetwork, TcpState};

/// Builds the connection list.
///
/// Only established connections to the local network or the internet are kept. Listening
/// sockets, connections that are closing, and loopback traffic are dropped. The other side is
/// named after a known device when its address matches one, and an internet address after the
/// name a program on this PC looked up for it, when `lookups` remembers one at `now`.
pub fn build_connections(
    raw: &[RawConnection],
    devices: &[Device],
    net: Option<&RawNetwork>,
    lookups: &DnsCache,
    now: Timestamp,
) -> Vec<Connection> {
    let namer = RemoteNamer::new(devices, net, lookups, now);
    let mut connections: Vec<Connection> = raw
        .iter()
        .filter(|c| c.state == TcpState::Established)
        .filter(|c| {
            matches!(
                namer.scope_of(c.remote_ip),
                IpScope::Lan | IpScope::Internet
            )
        })
        .map(|c| {
            let (remote_kind, remote_name) = namer.name(c.remote_ip);
            Connection {
                program: c.process.display_name(),
                process_id: c.pid,
                local_address: c.local_ip.to_string(),
                local_port: c.local_port,
                remote_address: c.remote_ip.to_string(),
                remote_port: c.remote_port,
                remote_kind,
                remote_name,
                service: port_words(c.remote_port).map(str::to_owned),
            }
        })
        .collect();

    connections.sort_by(|a, b| {
        (
            a.program.to_lowercase(),
            &a.remote_address,
            a.remote_port,
            a.local_port,
        )
            .cmp(&(
                b.program.to_lowercase(),
                &b.remote_address,
                b.remote_port,
                b.local_port,
            ))
    });
    connections
}

/// Names the other side of a connection or of traffic: a device of the home, this PC, a website
/// a program on this PC looked up, or just the internet.
pub struct RemoteNamer<'a> {
    owners: HashMap<IpAddr, DeviceId>,
    names: HashMap<i64, &'a str>,
    net: Option<&'a RawNetwork>,
    lookups: &'a DnsCache,
    now: Timestamp,
}

impl<'a> RemoteNamer<'a> {
    /// A namer for the state at `now`.
    pub fn new(
        devices: &'a [Device],
        net: Option<&'a RawNetwork>,
        lookups: &'a DnsCache,
        now: Timestamp,
    ) -> Self {
        Self {
            owners: clients_by_address(devices),
            names: devices
                .iter()
                .map(|device| (device.id, device.name.as_str()))
                .collect(),
            net,
            lookups,
            now,
        }
    }

    /// Where `ip` is, as this network sees it.
    pub fn scope_of(&self, ip: IpAddr) -> IpScope {
        self.net
            .map_or_else(|| ip_scope(ip), |net| net.scope_of(ip))
    }

    /// What the other side is, and the name to show for it.
    pub fn name(&self, ip: IpAddr) -> (RemoteKind, String) {
        if self.net.is_some_and(|n| n.local_ips.contains(&ip)) {
            (RemoteKind::ThisPc, "This PC".to_owned())
        } else if let Some(name) = self
            .owners
            .get(&ip.to_canonical())
            .and_then(|id| self.names.get(&id.0))
        {
            (RemoteKind::Device, (*name).to_owned())
        } else if self.scope_of(ip) == IpScope::Lan {
            (
                RemoteKind::LocalUnknown,
                "Unknown device on your network".to_owned(),
            )
        } else if let Some(name) = self.lookups.name_for(ip, self.now) {
            (RemoteKind::Website, name.to_owned())
        } else {
            (RemoteKind::Internet, "Internet".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use jiff::Timestamp;

    use super::*;
    use crate::api::AdapterKind;
    use crate::etw::dns_client::DnsAnswer;
    use crate::model::MacAddress;
    use crate::net_source::ProcessLabel;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn raw(program: &str, remote: &str, state: TcpState) -> RawConnection {
        RawConnection {
            local_ip: ip("192.168.1.57"),
            local_port: 50_000,
            remote_ip: ip(remote),
            remote_port: 443,
            state,
            pid: 100,
            process: ProcessLabel::Named(program.to_owned()),
        }
    }

    fn device(name: &str, address: &str) -> Device {
        Device {
            id: 1,
            mac: "00:00:00:00:00:01".into(),
            other_macs: vec![],
            name: name.into(),
            user_name: None,
            discovered_name: None,
            model: None,
            vendor: None,
            kind: crate::api::DeviceKind::Unknown,
            is_router: false,
            is_this_pc: false,
            uses_private_address: false,
            online: true,
            ips: vec![address.into()],
            first_seen: Timestamp::MIN,
            last_seen: Timestamp::MIN,
            link: None,
        }
    }

    fn net() -> RawNetwork {
        RawNetwork {
            interface_index: 7,
            adapter_name: "Ethernet".into(),
            adapter_description: String::new(),
            kind: AdapterKind::Ethernet,
            mac: MacAddress::new([0, 1, 2, 3, 4, 5]),
            local_ips: vec![ip("192.168.1.57")],
            ipv4_prefix_len: Some(24),
            gateways: vec![],
            dns_servers: vec![],
            ipv6_prefixes: Vec::new(),
        }
    }

    #[test]
    fn says_what_a_well_known_port_is_for_and_nothing_for_another() {
        let mut known = raw("a", "8.8.8.8", TcpState::Established);
        known.remote_port = 443;
        let mut unknown = raw("b", "8.8.8.8", TcpState::Established);
        unknown.remote_port = 49_999;

        let result = build_connections(
            &[known, unknown],
            &[],
            None,
            &DnsCache::new(),
            Timestamp::MIN,
        );

        assert_eq!(result[0].service.as_deref(), Some("secure web pages"));
        assert_eq!(result[1].service, None);
    }

    #[test]
    fn keeps_only_established_connections_to_lan_or_internet() {
        let rows = [
            raw("a", "8.8.8.8", TcpState::Established),
            raw("b", "8.8.8.8", TcpState::Listen),
            raw("c", "8.8.8.8", TcpState::TimeWait),
            raw("d", "127.0.0.1", TcpState::Established),
            raw("e", "0.0.0.0", TcpState::Established),
        ];
        let result = build_connections(&rows, &[], None, &DnsCache::new(), Timestamp::MIN);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].program, "a");
    }

    #[test]
    fn takes_a_public_ipv6_address_of_the_own_network_for_a_device_at_home() {
        let mut net = net();
        net.ipv6_prefixes = vec![("2001:db8:1:2::57".parse().unwrap(), 64)];
        let rows = [
            raw("a", "2001:db8:1:2::99", TcpState::Established),
            raw("b", "2001:db8:9::99", TcpState::Established),
        ];

        let result = build_connections(&rows, &[], Some(&net), &DnsCache::new(), Timestamp::MIN);

        assert_eq!(result[0].remote_kind, RemoteKind::LocalUnknown);
        assert_eq!(result[1].remote_kind, RemoteKind::Internet);
    }

    #[test]
    fn names_remote_side_by_kind() {
        let rows = [
            raw("a", "192.168.1.20", TcpState::Established),
            raw("b", "192.168.1.99", TcpState::Established),
            raw("c", "93.184.216.34", TcpState::Established),
            raw("d", "192.168.1.57", TcpState::Established),
        ];
        let devices = [device("Living room TV", "192.168.1.20")];
        let result = build_connections(
            &rows,
            &devices,
            Some(&net()),
            &DnsCache::new(),
            Timestamp::MIN,
        );
        assert_eq!(
            (result[0].remote_kind, result[0].remote_name.as_str()),
            (RemoteKind::Device, "Living room TV")
        );
        assert_eq!(result[1].remote_kind, RemoteKind::LocalUnknown);
        assert_eq!(
            (result[2].remote_kind, result[2].remote_name.as_str()),
            (RemoteKind::Internet, "Internet")
        );
        assert_eq!(result[3].remote_kind, RemoteKind::ThisPc);
    }

    #[test]
    fn names_an_address_after_the_online_device_that_has_it() {
        let mut online = device("New phone", "192.168.1.20");
        online.id = 2;
        let mut offline = device("Old phone", "192.168.1.20");
        offline.id = 3;
        offline.online = false;
        // The device list puts online devices first.
        let devices = [online, offline];
        let rows = [raw("a", "192.168.1.20", TcpState::Established)];

        let result = build_connections(&rows, &devices, None, &DnsCache::new(), Timestamp::MIN);

        assert_eq!(result[0].remote_name, "New phone");
    }

    #[test]
    fn names_an_internet_address_after_a_lookup_that_found_it() {
        let rows = [
            raw("chrome", "142.250.74.46", TcpState::Established),
            raw("chrome", "93.184.216.34", TcpState::Established),
            raw("chrome", "192.168.1.99", TcpState::Established),
        ];
        let mut lookups = DnsCache::new();
        let now = Timestamp::from_second(1_000).unwrap();
        lookups.record(
            &DnsAnswer {
                pid: 1,
                name: "www.youtube.com".to_owned(),
                addresses: vec![ip("142.250.74.46"), ip("192.168.1.99")],
            },
            now,
        );
        let result = build_connections(&rows, &[], Some(&net()), &lookups, now);
        let kinds: Vec<(RemoteKind, &str)> = result
            .iter()
            .map(|c| (c.remote_kind, c.remote_name.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                (RemoteKind::Website, "www.youtube.com"),
                // An address at home is never named from a lookup.
                (RemoteKind::LocalUnknown, "Unknown device on your network"),
                (RemoteKind::Internet, "Internet"),
            ]
        );
    }

    #[test]
    fn stops_using_a_name_that_is_too_old() {
        let rows = [raw("chrome", "142.250.74.46", TcpState::Established)];
        let mut lookups = DnsCache::new();
        let then = Timestamp::from_second(0).unwrap();
        lookups.record(
            &DnsAnswer {
                pid: 1,
                name: "www.youtube.com".to_owned(),
                addresses: vec![ip("142.250.74.46")],
            },
            then,
        );
        let later = Timestamp::from_second(2 * 3600).unwrap();
        let result = build_connections(&rows, &[], None, &lookups, later);
        assert_eq!(result[0].remote_kind, RemoteKind::Internet);
    }

    #[test]
    fn uses_plain_names_for_special_programs_and_sorts_case_insensitively() {
        let mut system = raw("x", "8.8.8.8", TcpState::Established);
        system.process = ProcessLabel::System;
        let mut protected = raw("x", "8.8.4.4", TcpState::Established);
        protected.process = ProcessLabel::Protected;
        let rows = [
            raw("zoom", "1.1.1.1", TcpState::Established),
            raw("Chrome", "1.1.1.1", TcpState::Established),
            system,
            protected,
        ];
        let programs: Vec<String> =
            build_connections(&rows, &[], None, &DnsCache::new(), Timestamp::MIN)
                .into_iter()
                .map(|c| c.program)
                .collect();
        assert_eq!(
            programs,
            [
                "Chrome",
                "Protected program (needs admin)",
                "Windows system",
                "zoom"
            ]
        );
    }
}
