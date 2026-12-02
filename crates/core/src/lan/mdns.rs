//! Reading what devices say when asked over mDNS and DNS-SD (RFC 6762, RFC 6763): which
//! services they offer and what they call themselves.

use std::net::{IpAddr, Ipv4Addr};

use super::dns::{Message, Name, RecordData};
use super::names::clean_name;
use crate::discovery::{DeviceHint, HintSource};

/// The multicast group every mDNS device listens on.
pub const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
/// The UDP port of mDNS.
pub const PORT: u16 = 5353;
/// The question that lists every service type on the network.
pub const SERVICE_LIST_NAME: &str = "_services._dns-sd._udp.local";
/// Most service types SpiderRed asks about in one search.
pub const MAX_SERVICE_TYPES: usize = 32;
/// Most services kept for one device.
const MAX_SERVICES: usize = 16;

/// Service types whose instance name is not the name of the device.
const NOT_A_DEVICE_NAME: [&str; 1] = ["_sleep-proxy._udp"];

/// The service types in an answer to the [`SERVICE_LIST_NAME`] question, such as
/// `_googlecast._tcp.local`. Without duplicates, at most [`MAX_SERVICE_TYPES`].
pub fn service_types(message: &Message) -> Vec<String> {
    let mut types: Vec<String> = Vec::new();
    for record in &message.records {
        let RecordData::Ptr(target) = &record.data else {
            continue;
        };
        if !record.name.is(SERVICE_LIST_NAME) || service_of(target, false).is_none() {
            continue;
        }
        let text = target.text().to_ascii_lowercase();
        if !types.contains(&text) && types.len() < MAX_SERVICE_TYPES {
            types.push(text);
        }
    }
    types
}

/// What one answer says about the device that sent it, or `None` when it says nothing useful.
///
/// The name is the first of: the friendly name in the service properties (`fn`), the service
/// instance name, the host name. The model comes from the properties (`md`, `model`, `am`, `ty`).
pub fn describe(message: &Message, ip: Ipv4Addr) -> Option<DeviceHint> {
    let mut friendly = None;
    let mut instance = None;
    let mut host = None;
    let mut model = None;
    let mut services: Vec<String> = Vec::new();

    for record in &message.records {
        match &record.data {
            RecordData::Ptr(target) => {
                if let Some(service) = service_of(&record.name, false) {
                    note_service(&mut services, &service);
                    if service_of(target, true).is_some() {
                        take_instance(&mut instance, target, &service);
                    }
                }
            }
            RecordData::Srv { target, .. } => {
                if let Some(service) = service_of(&record.name, true) {
                    note_service(&mut services, &service);
                    take_instance(&mut instance, &record.name, &service);
                    if host.is_none() {
                        host = clean_name(&target.text());
                    }
                }
            }
            RecordData::Txt(pairs) => {
                if service_of(&record.name, true).is_none() {
                    continue;
                }
                let value = |key: &str| {
                    pairs
                        .iter()
                        .find(|(k, v)| k == key && !v.trim().is_empty())
                        .map(|(_, v)| v.trim())
                };
                if friendly.is_none() {
                    friendly = value("fn").and_then(clean_name);
                }
                if model.is_none() {
                    model = ["md", "model", "am", "ty"]
                        .into_iter()
                        .find_map(value)
                        .map(str::to_owned)
                        .filter(|text| {
                            text.chars().count() <= 64 && !text.chars().any(char::is_control)
                        });
                }
            }
            RecordData::A(_) | RecordData::Other => {}
        }
    }

    let name = friendly.or(instance).or(host);
    if name.is_none() && model.is_none() && services.is_empty() {
        return None;
    }
    Some(DeviceHint {
        ip: IpAddr::V4(ip),
        source: HintSource::Mdns,
        name,
        model,
        services,
    })
}

fn note_service(services: &mut Vec<String>, service: &str) {
    if !services.iter().any(|known| known == service) && services.len() < MAX_SERVICES {
        services.push(service.to_owned());
    }
}

/// Keeps the first instance name that can be a device name.
fn take_instance(slot: &mut Option<String>, instance: &Name, service: &str) {
    if slot.is_some() || NOT_A_DEVICE_NAME.contains(&service) {
        return;
    }
    if let Some(label) = instance.first_label() {
        *slot = clean_name(strip_hardware_prefix(label));
    }
}

/// `AirPlay` speakers name themselves `AABBCCDDEEFF@Living room`; the part before `@` is noise.
fn strip_hardware_prefix(label: &str) -> &str {
    match label.split_once('@') {
        Some((prefix, rest))
            if prefix.len() == 12 && prefix.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            rest
        }
        _ => label,
    }
}

/// The service type of a name, such as `_googlecast._tcp`: for a type name
/// (`_googlecast._tcp.local`) or, with `instance`, for an instance name
/// (`Living room._googlecast._tcp.local`).
fn service_of(name: &Name, instance: bool) -> Option<String> {
    let labels = name.labels();
    let wanted = if instance { 4 } else { 3 };
    if labels.len() < wanted || !labels.last()?.eq_ignore_ascii_case("local") {
        return None;
    }
    let protocol = labels.get(labels.len().checked_sub(2)?)?;
    let kind = labels.get(labels.len().checked_sub(3)?)?;
    let is_protocol =
        protocol.eq_ignore_ascii_case("_tcp") || protocol.eq_ignore_ascii_case("_udp");
    (is_protocol && kind.starts_with('_') && kind.len() > 1)
        .then(|| format!("{kind}.{protocol}").to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lan::dns::Record;

    const IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 30);

    fn message(records: Vec<Record>) -> Message {
        Message {
            id: 1,
            is_response: true,
            questions: vec![],
            records,
        }
    }

    fn ptr(name: &[&str], target: &[&str]) -> Record {
        Record {
            name: Name::from_labels(name.iter().copied()),
            data: RecordData::Ptr(Name::from_labels(target.iter().copied())),
        }
    }

    fn srv(name: &[&str], host: &[&str]) -> Record {
        Record {
            name: Name::from_labels(name.iter().copied()),
            data: RecordData::Srv {
                target: Name::from_labels(host.iter().copied()),
                port: 8009,
            },
        }
    }

    fn txt(name: &[&str], pairs: &[(&str, &str)]) -> Record {
        Record {
            name: Name::from_labels(name.iter().copied()),
            data: RecordData::Txt(
                pairs
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect(),
            ),
        }
    }

    #[test]
    fn lists_the_service_types_without_duplicates() {
        let list = ["_services", "_dns-sd", "_udp", "local"];
        let answer = message(vec![
            ptr(&list, &["_googlecast", "_tcp", "local"]),
            ptr(&list, &["_AirPlay", "_tcp", "local"]),
            ptr(&list, &["_googlecast", "_tcp", "local"]),
            ptr(&["other", "local"], &["_ipp", "_tcp", "local"]),
            ptr(&list, &["not", "a", "type"]),
        ]);
        assert_eq!(
            service_types(&answer),
            ["_googlecast._tcp.local", "_airplay._tcp.local"]
        );
    }

    #[test]
    fn caps_the_number_of_service_types() {
        let list = ["_services", "_dns-sd", "_udp", "local"];
        let records = (0..100)
            .map(|n| {
                let kind = format!("_t{n}");
                ptr(&list, &[kind.as_str(), "_tcp", "local"])
            })
            .collect();
        assert_eq!(service_types(&message(records)).len(), MAX_SERVICE_TYPES);
    }

    #[test]
    fn prefers_the_friendly_name_and_reads_the_model() {
        let instance = ["Chromecast-1a2b3c", "_googlecast", "_tcp", "local"];
        let answer = message(vec![
            ptr(&["_googlecast", "_tcp", "local"], &instance),
            srv(&instance, &["1a2b3c4d", "local"]),
            txt(
                &instance,
                &[("fn", "Living Room TV"), ("md", "Chromecast Ultra")],
            ),
        ]);
        let hint = describe(&answer, IP).unwrap();
        assert_eq!(hint.ip, IpAddr::V4(IP));
        assert_eq!(hint.source, HintSource::Mdns);
        assert_eq!(hint.name.as_deref(), Some("Living Room TV"));
        assert_eq!(hint.model.as_deref(), Some("Chromecast Ultra"));
        assert_eq!(hint.services, ["_googlecast._tcp"]);
    }

    #[test]
    fn falls_back_to_the_instance_name_when_there_is_no_friendly_name() {
        let instance = ["Kitchen", "_airplay", "_tcp", "local"];
        let answer = message(vec![
            ptr(&["_airplay", "_tcp", "local"], &instance),
            srv(&instance, &["Apple-TV", "local"]),
        ]);
        assert_eq!(
            describe(&answer, IP).unwrap().name.as_deref(),
            Some("Kitchen")
        );
    }

    #[test]
    fn strips_the_hardware_prefix_of_airplay_speakers() {
        let instance = ["5855CA1B2C3D@Bedroom speaker", "_raop", "_tcp", "local"];
        let answer = message(vec![ptr(&["_raop", "_tcp", "local"], &instance)]);
        assert_eq!(
            describe(&answer, IP).unwrap().name.as_deref(),
            Some("Bedroom speaker")
        );
    }

    #[test]
    fn does_not_name_a_device_after_its_sleep_proxy() {
        let instance = ["70-35-60-63.1 Apple TV", "_sleep-proxy", "_udp", "local"];
        let answer = message(vec![
            ptr(&["_sleep-proxy", "_udp", "local"], &instance),
            srv(&instance, &["Apple-TV", "local"]),
        ]);
        let hint = describe(&answer, IP).unwrap();
        assert_eq!(hint.name.as_deref(), Some("Apple-TV"));
        assert_eq!(hint.services, ["_sleep-proxy._udp"]);
    }

    #[test]
    fn ignores_empty_and_unreadable_properties() {
        let instance = ["Printer", "_ipp", "_tcp", "local"];
        let answer = message(vec![
            ptr(&["_ipp", "_tcp", "local"], &instance),
            txt(
                &instance,
                &[("fn", "  "), ("md", ""), ("ty", "HP LaserJet\u{7}")],
            ),
        ]);
        let hint = describe(&answer, IP).unwrap();
        assert_eq!(hint.name.as_deref(), Some("Printer"));
        assert_eq!(hint.model, None);
    }

    #[test]
    fn says_nothing_when_the_answer_has_nothing_useful() {
        assert!(describe(&message(vec![]), IP).is_none());
        let unrelated = message(vec![Record {
            name: Name::from_labels(["host", "local"]),
            data: RecordData::A(IP),
        }]);
        assert!(describe(&unrelated, IP).is_none());
    }
}
