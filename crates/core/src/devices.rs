//! Turns neighbor-table entries and stored devices into the device list.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use jiff::Timestamp;

use crate::api::Device;
use crate::device_kind::{KindEvidence, guess_kind};
use crate::discovery::HintSource;
use crate::model::{DeviceId, IpScope, MacAddress, ip_scope};
use crate::net_source::{RawNeighbor, RawNetwork};
use crate::oui;
use crate::presence::Presence;

/// How many remembered addresses an offline device shows.
const OFFLINE_IPS_SHOWN: usize = 4;

/// A device seen in the neighbor table during one poll (or this PC itself).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sighting {
    /// Hardware address, the device identity.
    pub mac: MacAddress,
    /// Addresses seen now, IPv4 first.
    pub ips: Vec<IpAddr>,
    /// Confirmed reachable now. `false` means only a stale table entry.
    pub confirmed: bool,
    /// This is the PC running SpiderRed.
    pub is_this_pc: bool,
}

/// A remembered address of a stored device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredIp {
    /// The address.
    pub ip: IpAddr,
    /// When it was last seen.
    pub last_seen: Timestamp,
}

/// What one source told us about a device, as saved in the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredDetail {
    /// Who told us.
    pub source: HintSource,
    /// The name the device gave itself.
    pub name: Option<String>,
    /// Its model.
    pub model: Option<String>,
}

/// A device as saved in the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredDevice {
    /// Database id.
    pub id: DeviceId,
    /// Hardware address.
    pub mac: MacAddress,
    /// Hardware addresses of entries that were merged into this device.
    pub other_macs: Vec<MacAddress>,
    /// Name given by the user.
    pub user_name: Option<String>,
    /// First sighting.
    pub first_seen: Timestamp,
    /// Last confirmed sighting.
    pub last_seen: Timestamp,
    /// Remembered addresses.
    pub ips: Vec<StoredIp>,
    /// What the network told us about the device, one entry per source.
    pub details: Vec<StoredDetail>,
    /// Services the device offers, such as `_googlecast._tcp`.
    pub services: Vec<String>,
}

/// Groups neighbor-table entries by hardware address and adds this PC.
///
/// Dropped: entries of other interfaces, unresolved entries, zero or multicast hardware
/// addresses, and multicast, loopback or unspecified network addresses.
pub fn sightings(net: &RawNetwork, neighbors: &[RawNeighbor]) -> Vec<Sighting> {
    let mut by_mac: BTreeMap<MacAddress, Sighting> = BTreeMap::new();

    if !net.mac.is_zero() {
        by_mac.insert(
            net.mac,
            Sighting {
                mac: net.mac,
                ips: net.local_ips.clone(),
                confirmed: true,
                is_this_pc: true,
            },
        );
    }

    for neighbor in neighbors {
        if neighbor.interface_index != net.interface_index
            || !neighbor.state.is_usable()
            || neighbor.mac.is_zero()
            || neighbor.mac.is_multicast()
            || !matches!(ip_scope(neighbor.ip), IpScope::Lan | IpScope::Internet)
        {
            continue;
        }
        let sighting = by_mac.entry(neighbor.mac).or_insert_with(|| Sighting {
            mac: neighbor.mac,
            ips: Vec::new(),
            confirmed: false,
            is_this_pc: false,
        });
        if !sighting.ips.contains(&neighbor.ip) {
            sighting.ips.push(neighbor.ip);
        }
        sighting.confirmed |= neighbor.state.is_confirmed();
    }

    let mut result: Vec<Sighting> = by_mac.into_values().collect();
    for sighting in &mut result {
        sighting.ips.sort_by_key(|ip| (ip.is_ipv6(), *ip));
    }
    result
}

/// Builds the API device list from stored devices and what was seen in the last poll.
///
/// A device is online when `presence` confirmed it within the presence window.
///
/// Order: router, this PC, online devices (by address), then offline devices (newest first).
pub fn build_devices(
    stored: &[StoredDevice],
    sightings: &[Sighting],
    net: Option<&RawNetwork>,
    presence: &Presence,
    now: Timestamp,
) -> Vec<Device> {
    let live: HashMap<MacAddress, &Sighting> = sightings.iter().map(|s| (s.mac, s)).collect();
    let gateways: &[IpAddr] = net.map_or(&[], |n| n.gateways.as_slice());

    let mut devices: Vec<Device> = stored
        .iter()
        .map(|device| {
            // A merged device answers to every hardware address it ever used.
            let macs: Vec<MacAddress> = std::iter::once(device.mac)
                .chain(device.other_macs.iter().copied())
                .collect();
            let seen: Vec<&Sighting> = macs
                .iter()
                .filter_map(|mac| live.get(mac).copied())
                .collect();
            let is_router = seen
                .iter()
                .any(|s| s.ips.iter().any(|ip| gateways.contains(ip)));
            let is_this_pc = net.is_some_and(|n| macs.contains(&n.mac));
            let ips = if seen.is_empty() {
                remembered_ips(&device.ips)
            } else {
                current_ips(&seen)
            };
            let discovered = discovered_name(&device.details);
            let vendor = macs.iter().find_map(|mac| oui::vendor_name(*mac));
            let names: Vec<&str> = device
                .user_name
                .as_deref()
                .into_iter()
                .chain(
                    device
                        .details
                        .iter()
                        .flat_map(|detail| [detail.name.as_deref(), detail.model.as_deref()])
                        .flatten(),
                )
                .collect();
            let kind = guess_kind(&KindEvidence {
                is_router,
                is_this_pc,
                vendor: vendor.as_deref(),
                services: &device.services,
                names: &names,
                answers_netbios: device
                    .details
                    .iter()
                    .any(|detail| detail.source == HintSource::Netbios),
            });
            Device {
                id: device.id.0,
                mac: device.mac.to_string(),
                other_macs: device.other_macs.iter().map(ToString::to_string).collect(),
                name: display_name(
                    device.user_name.as_deref(),
                    is_router,
                    is_this_pc,
                    discovered,
                ),
                user_name: device.user_name.clone(),
                discovered_name: discovered.map(str::to_owned),
                model: discovered_model(&device.details).map(str::to_owned),
                vendor,
                kind,
                is_router,
                is_this_pc,
                uses_private_address: macs.iter().any(|mac| mac.is_locally_administered()),
                online: macs.iter().any(|mac| presence.is_online(*mac, now)),
                ips: ips.iter().map(ToString::to_string).collect(),
                first_seen: device.first_seen,
                last_seen: device.last_seen,
                link: None,
            }
        })
        .collect();

    devices.sort_by_cached_key(sort_key);
    devices
}

/// Name precedence: the user's name, then "Your router", then "This PC", then the name the
/// device gave itself, then "Unnamed device".
pub fn display_name(
    user_name: Option<&str>,
    is_router: bool,
    is_this_pc: bool,
    discovered: Option<&str>,
) -> String {
    if let Some(name) = user_name {
        name.to_owned()
    } else if is_router {
        "Your router".to_owned()
    } else if is_this_pc {
        "This PC".to_owned()
    } else if let Some(name) = discovered {
        name.to_owned()
    } else {
        "Unnamed device".to_owned()
    }
}

/// Sources in the order their names are trusted: a UPnP description names the product, mDNS
/// names the device the way its owner sees it, the router's own list gives the name the device
/// sent when it asked for an address, NetBIOS and DNS give the host name.
const SOURCE_RANK: [HintSource; 5] = [
    HintSource::Ssdp,
    HintSource::Mdns,
    HintSource::Router,
    HintSource::Netbios,
    HintSource::Dns,
];

/// The best name the device gave itself.
pub fn discovered_name(details: &[StoredDetail]) -> Option<&str> {
    SOURCE_RANK.iter().find_map(|source| {
        details
            .iter()
            .find(|detail| detail.source == *source)
            .and_then(|detail| detail.name.as_deref())
    })
}

/// The best model the device reported.
pub(crate) fn discovered_model(details: &[StoredDetail]) -> Option<&str> {
    SOURCE_RANK.iter().find_map(|source| {
        details
            .iter()
            .find(|detail| detail.source == *source)
            .and_then(|detail| detail.model.as_deref())
    })
}

/// The addresses of every sighting of one device, IPv4 first, without repeats.
fn current_ips(seen: &[&Sighting]) -> Vec<IpAddr> {
    let mut ips: Vec<IpAddr> = Vec::new();
    for sighting in seen {
        for ip in &sighting.ips {
            if !ips.contains(ip) {
                ips.push(*ip);
            }
        }
    }
    ips.sort_by_key(|ip| (ip.is_ipv6(), *ip));
    ips
}

fn remembered_ips(ips: &[StoredIp]) -> Vec<IpAddr> {
    let mut sorted: Vec<&StoredIp> = ips.iter().collect();
    sorted.sort_by_key(|entry| (Reverse(entry.last_seen), entry.ip.is_ipv6(), entry.ip));
    sorted
        .into_iter()
        .take(OFFLINE_IPS_SHOWN)
        .map(|entry| entry.ip)
        .collect()
}

/// Sort key: group, then address (online) or newest first (offline), then hardware address.
fn sort_key(device: &Device) -> (u8, Reverse<Timestamp>, Vec<IpAddr>, String) {
    let group = if device.is_router {
        0
    } else if device.is_this_pc {
        1
    } else if device.online {
        2
    } else {
        3
    };
    let recency = if device.online {
        Timestamp::MIN
    } else {
        device.last_seen
    };
    let addresses = device.ips.iter().filter_map(|ip| ip.parse().ok()).collect();
    (group, Reverse(recency), addresses, device.mac.clone())
}

/// Which device each address belongs to, to turn "who asked" into a device. An address of an
/// online device wins over an old address of an offline one. This PC also owns the loopback
/// addresses, because it can use its own name server.
pub fn clients_by_address(devices: &[Device]) -> HashMap<IpAddr, DeviceId> {
    let mut by_address = HashMap::new();
    for device in devices
        .iter()
        .filter(|device| device.online)
        .chain(devices.iter().filter(|device| !device.online))
    {
        for text in &device.ips {
            if let Ok(address) = text.parse::<IpAddr>() {
                by_address
                    .entry(address.to_canonical())
                    .or_insert(DeviceId(device.id));
            }
        }
    }
    // The loopback addresses are this PC's, unless a device really has one of them.
    if let Some(pc) = devices.iter().find(|device| device.is_this_pc) {
        for address in [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ] {
            by_address.entry(address).or_insert(DeviceId(pc.id));
        }
    }
    by_address
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{AdapterKind, DeviceKind};
    use crate::net_source::NeighborState;
    use crate::presence::PRESENCE_WINDOW;

    const NOW_MS: i64 = 1_000_000_000;
    const PC: MacAddress = MacAddress::new([0x00, 0x11, 0x22, 0x33, 0x44, 0x55]);
    const ROUTER: MacAddress = MacAddress::new([0x10, 0x20, 0x30, 0x40, 0x50, 0x60]);
    const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn listed(id: i64, name: &str, ips: &[&str], online: bool) -> Device {
        Device {
            id,
            mac: format!("02:00:00:00:00:{id:02x}"),
            other_macs: Vec::new(),
            name: name.to_owned(),
            user_name: None,
            discovered_name: None,
            model: None,
            vendor: None,
            kind: DeviceKind::Phone,
            is_router: false,
            is_this_pc: false,
            uses_private_address: false,
            online,
            ips: ips.iter().map(|text| (*text).to_owned()).collect(),
            first_seen: Timestamp::MIN,
            last_seen: Timestamp::MIN,
            link: None,
        }
    }

    #[test]
    fn maps_an_address_to_the_online_device_that_has_it() {
        let mut pc = listed(1, "This PC", &["192.168.1.10"], true);
        pc.is_this_pc = true;
        let old = listed(2, "Old phone", &["192.168.1.23"], false);
        let phone = listed(3, "Phone", &["192.168.1.23", "fe80::1%12"], true);
        let map = clients_by_address(&[old.clone(), pc.clone(), phone.clone()]);
        assert_eq!(map.get(&ip("192.168.1.23")), Some(&DeviceId(3)));
        assert_eq!(map.get(&ip("192.168.1.10")), Some(&DeviceId(1)));
        assert_eq!(
            map.get(&ip("127.0.0.1")),
            Some(&DeviceId(1)),
            "this PC asks itself"
        );
        assert_eq!(map.get(&ip("192.168.1.99")), None);
    }

    fn net() -> RawNetwork {
        RawNetwork {
            interface_index: 7,
            adapter_name: "Ethernet".into(),
            adapter_description: "Test".into(),
            kind: AdapterKind::Ethernet,
            mac: PC,
            local_ips: vec![ip("192.168.1.57")],
            ipv4_prefix_len: Some(24),
            gateways: vec![ip("192.168.1.1")],
            dns_servers: vec![],
            ipv6_prefixes: Vec::new(),
        }
    }

    fn neighbor(index: u32, address: &str, mac: MacAddress, state: NeighborState) -> RawNeighbor {
        RawNeighbor {
            interface_index: index,
            ip: ip(address),
            mac,
            state,
        }
    }

    fn ts(ms: i64) -> Timestamp {
        Timestamp::from_millisecond(ms).unwrap()
    }

    /// Presence as the monitor builds it: every confirmed sighting is confirmed right now.
    fn presence_of(seen: &[Sighting]) -> Presence {
        let mut presence = Presence::new();
        presence.confirm_seen(seen, ts(NOW_MS));
        presence
    }

    fn stored(
        id: i64,
        mac: MacAddress,
        name: Option<&str>,
        last_seen: i64,
        ips: &[&str],
    ) -> StoredDevice {
        StoredDevice {
            id: DeviceId(id),
            mac,
            other_macs: Vec::new(),
            user_name: name.map(str::to_owned),
            first_seen: ts(0),
            last_seen: ts(last_seen),
            ips: ips
                .iter()
                .map(|text| StoredIp {
                    ip: ip(text),
                    last_seen: ts(last_seen),
                })
                .collect(),
            details: Vec::new(),
            services: Vec::new(),
        }
    }

    fn detail(source: HintSource, name: Option<&str>, model: Option<&str>) -> StoredDetail {
        StoredDetail {
            source,
            name: name.map(str::to_owned),
            model: model.map(str::to_owned),
        }
    }

    #[test]
    fn groups_ipv4_and_ipv6_of_one_mac_into_one_sighting() {
        let neighbors = [
            neighbor(7, "fe80::1", ROUTER, NeighborState::Stale),
            neighbor(7, "192.168.1.1", ROUTER, NeighborState::Reachable),
        ];
        let result = sightings(&net(), &neighbors);
        let router = result.iter().find(|s| s.mac == ROUTER).unwrap();
        assert_eq!(router.ips, vec![ip("192.168.1.1"), ip("fe80::1")]);
        assert!(router.confirmed);
    }

    #[test]
    fn an_entry_made_by_hand_is_not_a_confirmation() {
        // It stays in the table whether or not the device is there.
        let neighbors = [neighbor(7, "192.168.1.20", PHONE, NeighborState::Permanent)];
        let phone = sightings(&net(), &neighbors)
            .into_iter()
            .find(|s| s.mac == PHONE)
            .unwrap();
        assert!(!phone.confirmed);
        assert_eq!(phone.ips, vec![ip("192.168.1.20")], "it is still listed");
    }

    #[test]
    fn stale_only_entries_are_not_confirmed() {
        let neighbors = [neighbor(7, "192.168.1.20", PHONE, NeighborState::Stale)];
        let result = sightings(&net(), &neighbors);
        assert!(!result.iter().find(|s| s.mac == PHONE).unwrap().confirmed);
    }

    #[test]
    fn drops_unusable_foreign_and_non_device_entries() {
        let neighbors = [
            neighbor(7, "192.168.1.30", PHONE, NeighborState::Incomplete),
            neighbor(7, "192.168.1.31", PHONE, NeighborState::Unreachable),
            neighbor(9, "172.20.0.2", PHONE, NeighborState::Reachable),
            neighbor(
                7,
                "224.0.0.251",
                MacAddress::new([1, 0, 0x5e, 0, 0, 0xfb]),
                NeighborState::Permanent,
            ),
            neighbor(
                7,
                "192.168.1.255",
                MacAddress::new([0xff; 6]),
                NeighborState::Permanent,
            ),
            neighbor(
                7,
                "192.168.1.40",
                MacAddress::new([0; 6]),
                NeighborState::Reachable,
            ),
            neighbor(7, "239.255.255.250", PHONE, NeighborState::Permanent),
        ];
        let result = sightings(&net(), &neighbors);
        assert_eq!(result.len(), 1, "only this PC remains: {result:?}");
        assert!(result[0].is_this_pc);
    }

    #[test]
    fn always_includes_this_pc_as_confirmed() {
        let result = sightings(&net(), &[]);
        assert_eq!(result.len(), 1);
        assert!(result[0].is_this_pc && result[0].confirmed);
        assert_eq!(result[0].ips, vec![ip("192.168.1.57")]);
    }

    #[test]
    fn names_follow_precedence() {
        assert_eq!(
            display_name(Some("Kitchen"), true, true, Some("TV")),
            "Kitchen"
        );
        assert_eq!(display_name(None, true, true, Some("TV")), "Your router");
        assert_eq!(display_name(None, false, true, Some("TV")), "This PC");
        assert_eq!(display_name(None, false, false, Some("TV")), "TV");
        assert_eq!(display_name(None, false, false, None), "Unnamed device");
    }

    #[test]
    fn trusts_upnp_then_mdns_then_netbios_then_dns_for_names() {
        let details = [
            detail(HintSource::Dns, Some("from-dns"), None),
            detail(HintSource::Netbios, Some("FROM-NETBIOS"), None),
            detail(HintSource::Mdns, Some("From mDNS"), Some("Model M")),
            detail(HintSource::Ssdp, None, Some("Model S")),
        ];
        assert_eq!(
            discovered_name(&details),
            Some("From mDNS"),
            "SSDP has no name"
        );
        assert_eq!(discovered_model(&details), Some("Model S"));
        assert_eq!(discovered_name(&details[..2]), Some("FROM-NETBIOS"));
        assert_eq!(discovered_name(&[]), None);
        assert_eq!(discovered_model(&details[..2]), None);
    }

    #[test]
    fn shows_the_discovered_name_and_model_of_a_device() {
        let mut phone = stored(1, PHONE, None, 50, &["192.168.1.20"]);
        phone.details = vec![detail(
            HintSource::Mdns,
            Some("Galaxy S23"),
            Some("SM-S911B"),
        )];
        let devices = build_devices(&[phone], &[], None, &Presence::new(), ts(NOW_MS));
        assert_eq!(devices[0].name, "Galaxy S23");
        assert_eq!(devices[0].discovered_name.as_deref(), Some("Galaxy S23"));
        assert_eq!(devices[0].model.as_deref(), Some("SM-S911B"));
        assert_eq!(devices[0].user_name, None);
    }

    #[test]
    fn shows_the_maker_and_a_guess_of_the_kind() {
        // A listed Cisco prefix, and a name that says it is a TV.
        let mut tv = stored(
            1,
            MacAddress::new([0x00, 0x00, 0x0c, 1, 2, 3]),
            None,
            50,
            &[],
        );
        tv.details = vec![detail(HintSource::Mdns, Some("Living Room TV"), None)];
        let phone = stored(2, PHONE, None, 50, &[]);
        let devices = build_devices(&[tv, phone], &[], None, &Presence::new(), ts(NOW_MS));

        let tv = devices.iter().find(|d| d.id == 1).unwrap();
        assert_eq!(tv.vendor.as_deref(), Some("Cisco"));
        assert_eq!(tv.kind, DeviceKind::Tv);
        let phone = devices.iter().find(|d| d.id == 2).unwrap();
        assert_eq!(phone.vendor, None, "a private address has no maker");
        assert_eq!(phone.kind, DeviceKind::Unknown);
    }

    #[test]
    fn marks_the_router_and_this_pc_by_kind() {
        let network = net();
        let seen = sightings(
            &network,
            &[neighbor(7, "192.168.1.1", ROUTER, NeighborState::Reachable)],
        );
        let rows = [
            stored(1, ROUTER, None, 50, &["192.168.1.1"]),
            stored(2, PC, None, 50, &["192.168.1.57"]),
        ];
        let devices = build_devices(
            &rows,
            &seen,
            Some(&network),
            &presence_of(&seen),
            ts(NOW_MS),
        );
        assert_eq!(devices[0].kind, DeviceKind::Router);
        assert_eq!(devices[1].kind, DeviceKind::Computer);
    }

    #[test]
    fn a_merged_device_is_online_when_any_of_its_addresses_is() {
        let other = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);
        let mut merged = stored(1, PHONE, None, 5, &["192.168.1.20"]);
        merged.other_macs = vec![other];
        let mut presence = Presence::new();
        presence.confirm(other, ts(NOW_MS));

        let devices = build_devices(&[merged], &[], None, &presence, ts(NOW_MS));
        assert!(devices[0].online);
        assert_eq!(devices[0].other_macs, [other.to_string()]);
        assert!(devices[0].uses_private_address);
    }

    #[test]
    fn a_merged_device_shows_the_addresses_of_every_sighting() {
        let other = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);
        let network = net();
        let seen = sightings(
            &network,
            &[
                neighbor(7, "192.168.1.20", PHONE, NeighborState::Reachable),
                neighbor(7, "192.168.1.21", other, NeighborState::Reachable),
                neighbor(7, "192.168.1.20", other, NeighborState::Reachable),
            ],
        );
        let mut merged = stored(1, PHONE, None, 5, &[]);
        merged.other_macs = vec![other];

        let devices = build_devices(
            &[merged],
            &seen,
            Some(&network),
            &presence_of(&seen),
            ts(NOW_MS),
        );
        assert_eq!(devices[0].ips, ["192.168.1.20", "192.168.1.21"]);
    }

    #[test]
    fn a_merged_device_that_includes_this_pc_or_the_router_is_marked_so() {
        let network = net();
        let other = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);
        let seen = sightings(
            &network,
            &[neighbor(7, "192.168.1.1", other, NeighborState::Reachable)],
        );
        let mut as_router = stored(1, PHONE, None, 5, &[]);
        as_router.other_macs = vec![other];
        let mut as_pc = stored(2, ROUTER, None, 5, &[]);
        as_pc.other_macs = vec![PC];

        let devices = build_devices(
            &[as_router, as_pc],
            &seen,
            Some(&network),
            &presence_of(&seen),
            ts(NOW_MS),
        );
        assert!(devices.iter().find(|d| d.id == 1).unwrap().is_router);
        assert!(devices.iter().find(|d| d.id == 2).unwrap().is_this_pc);
    }

    #[test]
    fn keeps_the_users_name_over_a_discovered_one() {
        let mut phone = stored(1, PHONE, Some("Mom's phone"), 50, &[]);
        phone.details = vec![detail(HintSource::Mdns, Some("Galaxy S23"), None)];
        let devices = build_devices(&[phone], &[], None, &Presence::new(), ts(NOW_MS));
        assert_eq!(devices[0].name, "Mom's phone");
        assert_eq!(devices[0].discovered_name.as_deref(), Some("Galaxy S23"));
    }

    #[test]
    fn marks_router_this_pc_private_address_and_orders_list() {
        let network = net();
        let seen = sightings(
            &network,
            &[
                neighbor(7, "192.168.1.1", ROUTER, NeighborState::Reachable),
                neighbor(7, "192.168.1.20", PHONE, NeighborState::Reachable),
            ],
        );
        let rows = [
            stored(1, PHONE, None, 50, &["192.168.1.20"]),
            stored(2, ROUTER, None, 50, &["192.168.1.1"]),
            stored(3, PC, None, 50, &["192.168.1.57"]),
            stored(
                4,
                MacAddress::new([9, 9, 9, 9, 9, 9]),
                Some("Old TV"),
                10,
                &["192.168.1.99"],
            ),
        ];
        let devices = build_devices(
            &rows,
            &seen,
            Some(&network),
            &presence_of(&seen),
            ts(NOW_MS),
        );
        let names: Vec<&str> = devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            ["Your router", "This PC", "Unnamed device", "Old TV"]
        );
        assert!(devices[0].is_router && devices[0].online);
        assert!(devices[1].is_this_pc);
        assert!(devices[2].uses_private_address);
        assert!(!devices[3].online);
        assert_eq!(devices[3].ips, vec!["192.168.1.99".to_owned()]);
    }

    #[test]
    fn stale_device_is_listed_but_offline() {
        let network = net();
        let seen = sightings(
            &network,
            &[neighbor(7, "192.168.1.20", PHONE, NeighborState::Stale)],
        );
        let devices = build_devices(
            &[stored(1, PHONE, None, 5, &["192.168.1.20"])],
            &seen,
            Some(&network),
            &presence_of(&seen),
            ts(NOW_MS),
        );
        assert!(!devices[0].online);
        assert_eq!(devices[0].ips, vec!["192.168.1.20".to_owned()]);
    }

    #[test]
    fn device_stays_online_when_confirmed_by_a_sweep_but_missing_from_the_table() {
        let mut presence = Presence::new();
        presence.confirm(PHONE, ts(NOW_MS));
        let rows = [stored(1, PHONE, None, 5, &["192.168.1.20"])];
        let devices = build_devices(&rows, &[], None, &presence, ts(NOW_MS + 60_000));
        assert!(devices[0].online);
    }

    #[test]
    fn device_goes_offline_when_confirmation_is_older_than_the_window() {
        let mut presence = Presence::new();
        presence.confirm(PHONE, ts(NOW_MS));
        let rows = [stored(1, PHONE, None, 5, &["192.168.1.20"])];
        let window_ms: i64 = PRESENCE_WINDOW.as_millis().try_into().unwrap();
        let at_edge = build_devices(&rows, &[], None, &presence, ts(NOW_MS + window_ms));
        assert!(at_edge[0].online);
        let after = build_devices(&rows, &[], None, &presence, ts(NOW_MS + window_ms + 1));
        assert!(!after[0].online);
    }

    #[test]
    fn offline_devices_show_newest_addresses_first_and_cap_at_four() {
        let mut device = stored(1, PHONE, None, 100, &[]);
        for (i, text) in ["10.0.0.1", "10.0.0.2", "10.0.0.3", "10.0.0.4", "10.0.0.5"]
            .iter()
            .enumerate()
        {
            device.ips.push(StoredIp {
                ip: ip(text),
                last_seen: ts(i64::try_from(i).unwrap()),
            });
        }
        let devices = build_devices(&[device], &[], None, &Presence::new(), ts(NOW_MS));
        assert_eq!(
            devices[0].ips,
            ["10.0.0.5", "10.0.0.4", "10.0.0.3", "10.0.0.2"]
        );
    }

    #[test]
    fn offline_devices_are_ordered_newest_first() {
        let rows = [
            stored(1, PHONE, None, 10, &[]),
            stored(2, ROUTER, None, 90, &[]),
        ];
        let devices = build_devices(&rows, &[], None, &Presence::new(), ts(NOW_MS));
        assert_eq!(devices[0].id, 2);
    }
}
