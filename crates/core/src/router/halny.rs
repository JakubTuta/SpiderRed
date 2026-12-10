//! Halny routers and ONTs, read through their REST API v2 (ADR-035).
//!
//! Built from the maker's public documentation (the Postman collection and the knowledge base).
//! It was not tried on a real Halny by the author: the router of the author is managed by an
//! internet provider and does not answer on the API port. The reader is tested with a list that
//! has the shape of the documented example.
//!
//! Only `GET /api/v2/lan_hosts_info` is ever asked. Other pages of the API carry passwords of
//! the Wi-Fi and of the internet connection, so nothing else is read, and no answer is logged.

use std::net::{IpAddr, Ipv4Addr};

use serde_json::Value;

use super::{Answer, MAX_HOSTS, RouterHost};
use crate::api::{DeviceLink, WifiBand};
use crate::lan::http::{HttpUrl, basic_get_request};
use crate::lan::names::clean_name;
use crate::model::{IpScope, MacAddress, ip_scope};

/// The port of the REST API.
pub const PORT: u16 = 48_626;

/// The user name of the REST API in the maker's documents.
pub(crate) const USER: &str = "apiuser";

/// The page that lists the devices of the home network.
pub(crate) const PATH: &str = "/api/v2/lan_hosts_info";

/// The request for the list of devices. `GET` only.
pub(crate) fn hosts_request(gateway: Ipv4Addr, user: &str, password: &str) -> Vec<u8> {
    let url = HttpUrl {
        host: gateway,
        port: PORT,
        path: PATH.to_owned(),
    };
    basic_get_request(&url, user, password)
}

/// The password the maker's documents give for the REST API: the last four characters of the
/// router's hardware address, in capitals, then `APIpass`. The documents do not say whether the
/// capitals matter, so this is a suggestion to fill in, and a person can change it.
pub(crate) fn default_password(router: MacAddress) -> String {
    let [.., b4, b5] = router.octets();
    format!("{b4:02X}{b5:02X}APIpass")
}

/// Reads the list of devices: a JSON object (or list) of devices, each an object of text
/// fields. A device without a usable hardware address or address is left out, and so is
/// everything after [`MAX_HOSTS`] devices.
///
/// An answer in which no entry has a `mac_address` is not this list: it is another page, an
/// error message or an empty object. A router that is read always lists at least this PC, so
/// such an answer is [`Answer::Unreadable`] and the password is not kept.
pub(crate) fn parse_hosts(body: &[u8]) -> Answer {
    let Ok(root) = serde_json::from_slice::<Value>(body) else {
        return Answer::Unreadable;
    };
    let entries: Vec<&Value> = match &root {
        Value::Object(map) => map.values().collect(),
        Value::Array(items) => items.iter().collect(),
        _ => return Answer::Unreadable,
    };
    if !entries
        .iter()
        .any(|entry| entry.get("mac_address").is_some_and(Value::is_string))
    {
        return Answer::Unreadable;
    }
    let mut hosts: Vec<RouterHost> = Vec::new();
    for entry in entries {
        if hosts.len() >= MAX_HOSTS {
            break;
        }
        if let Some(host) = host_of(entry) {
            hosts.push(host);
        }
    }
    Answer::Hosts(hosts)
}

fn host_of(entry: &Value) -> Option<RouterHost> {
    let field = |name: &str| {
        entry
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty() && !text.eq_ignore_ascii_case("n/a"))
    };
    let mac: MacAddress = field("mac_address")?.parse().ok()?;
    if mac.is_zero() || mac.is_multicast() {
        return None;
    }
    let ip: Ipv4Addr = field("ip_address")?.parse().ok()?;
    if ip_scope(IpAddr::V4(ip)) != IpScope::Lan {
        return None;
    }
    let port = field("port");
    Some(RouterHost {
        mac,
        ip,
        name: field("hostname").and_then(clean_name),
        online: field("active").is_some_and(|text| text.eq_ignore_ascii_case("yes")),
        link: port.and_then(|port| link_of(port, field("power_level"))),
    })
}

/// How a port name says the device is connected: `lanN` is a cable, `wlan24_…` is Wi-Fi at
/// 2.4 GHz and `wlan5_…` is Wi-Fi at 5 GHz.
fn link_of(port: &str, power_level: Option<&str>) -> Option<DeviceLink> {
    let port = port.to_ascii_lowercase();
    if let Some(number) = port.strip_prefix("lan") {
        return Some(DeviceLink::Wired {
            port: number.parse().ok(),
        });
    }
    let band = if port.starts_with("wlan24") {
        WifiBand::Ghz24
    } else if port.starts_with("wlan5") {
        WifiBand::Ghz5
    } else {
        return None;
    };
    Some(DeviceLink::Wifi {
        band,
        signal_dbm: power_level
            .and_then(|text| text.parse::<i16>().ok())
            .filter(|dbm| (-120..=0).contains(dbm)),
    })
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/halny_lan_hosts.json");

    fn hosts(body: &str) -> Vec<RouterHost> {
        match parse_hosts(body.as_bytes()) {
            Answer::Hosts(hosts) => hosts,
            other => panic!("expected hosts, got {other:?}"),
        }
    }

    fn mac(text: &str) -> MacAddress {
        text.parse().unwrap()
    }

    #[test]
    fn reads_the_devices_of_the_documented_shape() {
        let list = hosts(FIXTURE);
        // Seven entries are objects. One has no hardware address and one no address: left out.
        let macs: Vec<String> = list.iter().map(|host| host.mac.to_string()).collect();
        assert_eq!(
            macs,
            [
                "74:56:3c:e5:cb:be",
                "da:a1:19:00:00:01",
                "3c:28:6d:11:22:33",
                "b8:27:eb:44:55:66",
                "aa:bb:cc:00:00:07",
            ]
        );
    }

    #[test]
    fn says_how_each_device_is_connected() {
        let list = hosts(FIXTURE);
        let link = |index: usize| list.get(index).and_then(|host| host.link);
        assert_eq!(link(0), Some(DeviceLink::Wired { port: Some(2) }));
        assert_eq!(
            link(1),
            Some(DeviceLink::Wifi {
                band: WifiBand::Ghz5,
                signal_dbm: Some(-76)
            })
        );
        assert_eq!(
            link(2),
            Some(DeviceLink::Wifi {
                band: WifiBand::Ghz24,
                signal_dbm: Some(-58)
            })
        );
        assert_eq!(link(3), Some(DeviceLink::Wired { port: Some(3) }));
        assert_eq!(
            link(4),
            Some(DeviceLink::Wifi {
                band: WifiBand::Ghz5,
                signal_dbm: None
            }),
            "N/A is not a signal"
        );
    }

    #[test]
    fn reads_names_online_and_addresses_and_leaves_out_what_is_not_known() {
        let list = hosts(FIXTURE);
        let first = list.first().unwrap();
        assert_eq!(first.name.as_deref(), Some("DESKTOP-4F2K9"));
        assert_eq!(first.ip, Ipv4Addr::new(192, 168, 33, 110));
        assert!(first.online);
        let phone = list.get(1).unwrap();
        assert_eq!(phone.name.as_deref(), Some("Galaxy-S23"), "the .lan is cut");
        assert_eq!(list.get(2).unwrap().name, None, "N/A is no name");
        assert!(!list.get(3).unwrap().online, "the printer is off");
        assert_eq!(
            list.get(4).unwrap().name,
            None,
            "an address is not a device name"
        );
    }

    #[test]
    fn reads_a_list_too() {
        let list = hosts(
            r#"[{"mac_address":"aa:bb:cc:dd:ee:01","ip_address":"192.168.1.9","active":"Yes","port":"lan1"}]"#,
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].mac, mac("aa:bb:cc:dd:ee:01"));
    }

    #[test]
    fn leaves_out_addresses_that_are_not_on_the_home_network() {
        let list = hosts(
            r#"{"1":{"mac_address":"aa:bb:cc:dd:ee:01","ip_address":"8.8.8.8"},
                "2":{"mac_address":"aa:bb:cc:dd:ee:02","ip_address":"224.0.0.1"},
                "3":{"mac_address":"ff:ff:ff:ff:ff:ff","ip_address":"192.168.1.3"},
                "4":{"mac_address":"00:00:00:00:00:00","ip_address":"192.168.1.4"},
                "5":{"mac_address":"aa:bb:cc:dd:ee:05","ip_address":"192.168.1.5"}}"#,
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ip, Ipv4Addr::new(192, 168, 1, 5));
    }

    #[test]
    fn keeps_a_signal_that_makes_sense_only() {
        assert_eq!(
            link_of("wlan5_ssid1", Some("-61")),
            Some(DeviceLink::Wifi {
                band: WifiBand::Ghz5,
                signal_dbm: Some(-61)
            })
        );
        assert_eq!(
            link_of("wlan24_ssid2", Some("12")),
            Some(DeviceLink::Wifi {
                band: WifiBand::Ghz24,
                signal_dbm: None
            })
        );
        assert_eq!(link_of("eth0", None), None);
        assert_eq!(link_of("lan", None), Some(DeviceLink::Wired { port: None }));
    }

    #[test]
    fn reads_at_most_512_devices() {
        let mut body = String::from("{");
        for index in 0..600_u32 {
            if index > 0 {
                body.push(',');
            }
            let [_, _, high, low] = index.to_be_bytes();
            write!(
                body,
                r#""{index}":{{"mac_address":"02:00:00:00:{high:02x}:{low:02x}","ip_address":"192.168.{}.{}","port":"lan1","active":"Yes"}}"#,
                (index / 250) + 1,
                (index % 250) + 2,
            )
            .unwrap();
        }
        body.push('}');
        assert_eq!(hosts(&body).len(), MAX_HOSTS);
    }

    #[test]
    fn refuses_what_is_not_a_list() {
        for body in ["", "<html>login</html>", "42", "\"text\"", "null"] {
            assert_eq!(parse_hosts(body.as_bytes()), Answer::Unreadable, "{body:?}");
        }
    }

    #[test]
    fn refuses_an_answer_from_another_page_even_when_it_is_json() {
        for body in [
            "{}",
            "[]",
            r#"{"status":"ok"}"#,
            r#"{"error":"not found","code":404}"#,
            r#"{"1":{"hostname":"x"},"2":"text"}"#,
            r#"[{"ip_address":"192.168.1.5"}]"#,
        ] {
            assert_eq!(parse_hosts(body.as_bytes()), Answer::Unreadable, "{body:?}");
        }
    }

    #[test]
    fn reads_a_list_in_which_no_device_can_be_used() {
        // The shape is right, the devices have no address on the home network.
        let body = r#"{"1":{"mac_address":"00:00:00:00:00:00","ip_address":"8.8.8.8"}}"#;
        assert_eq!(parse_hosts(body.as_bytes()), Answer::Hosts(Vec::new()));
    }

    #[test]
    fn works_out_the_usual_password_from_the_hardware_address() {
        let router = mac("54:db:a2:92:15:a0");
        assert_eq!(default_password(router), "15A0APIpass");
    }

    #[test]
    fn asks_for_the_list_and_nothing_else() {
        let request = hosts_request(Ipv4Addr::new(192, 168, 33, 1), USER, "15A0APIpass");
        let text = String::from_utf8(request).unwrap();
        assert!(
            text.starts_with("GET /api/v2/lan_hosts_info HTTP/1.1\r\n"),
            "{text}"
        );
        assert!(text.contains("\r\nHost: 192.168.33.1:48626\r\n"), "{text}");
    }
}
