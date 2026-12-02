//! Event 3008 of the `Microsoft-Windows-DNS-Client` provider: a name lookup finished.
//!
//! The provider (`{1C95126E-7EEA-49A9-A3FE-A378B03DDB4D}`) writes the event in the process that
//! asked, so the process id comes from the event header, not from the payload. The payload
//! holds, in this order:
//!
//! | Field | Type |
//! |---|---|
//! | `QueryName` | UTF-16 text, ends with a zero |
//! | `QueryType` | 32-bit number (1 is IPv4, 28 is IPv6) |
//! | `QueryOptions` | 64-bit number |
//! | `QueryStatus` | 32-bit number, 0 when the lookup worked |
//! | `QueryResults` | UTF-16 text, ends with a zero |
//!
//! `QueryResults` lists the answers separated by `;`. An address looks like `23.197.162.102` or
//! `2606:4700:10::6814:1a88` (and `::ffff:140.82.121.3` for an IPv4 address in an IPv6 answer).
//! Other records are written as `type: 5 name` and skipped here.

use std::net::IpAddr;

use super::Reader;

/// The event "a lookup finished".
const LOOKUP_FINISHED: u16 = 3008;

/// The longest name read. DNS names are at most 253 characters.
const MAX_NAME_UNITS: usize = 300;

/// The most characters read from the answers. A lookup with more is ignored.
const MAX_RESULT_UNITS: usize = 8 * 1024;

/// The most addresses kept from one answer.
const MAX_ADDRESSES: usize = 64;

/// A lookup that worked: which program asked for which name, and what addresses came back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsAnswer {
    /// The process that asked.
    pub pid: u32,
    /// The name it asked for, in lower case without a closing dot.
    pub name: String,
    /// The addresses that came back, IPv4 written as IPv4. Never empty.
    pub addresses: Vec<IpAddr>,
}

/// Reads one event. `None` for other events, lookups that failed or found no address, and
/// payloads that are damaged.
pub fn parse(event_id: u16, version: u8, process_id: u32, payload: &[u8]) -> Option<DnsAnswer> {
    if event_id != LOOKUP_FINISHED || version != 0 {
        return None;
    }
    let mut reader = Reader::new(payload);
    let name = normalize_name(&reader.utf16_text(MAX_NAME_UNITS)?)?;
    let _query_type = reader.u32_le()?;
    let _query_options = reader.take::<8>()?;
    let status = reader.u32_le()?;
    if status != 0 {
        return None;
    }
    let results = reader.utf16_text(MAX_RESULT_UNITS)?;

    let mut addresses: Vec<IpAddr> = Vec::new();
    for entry in results.split(';') {
        let Ok(address) = entry.trim().parse::<IpAddr>() else {
            continue;
        };
        let address = address.to_canonical();
        if !addresses.contains(&address) && addresses.len() < MAX_ADDRESSES {
            addresses.push(address);
        }
    }
    if addresses.is_empty() {
        return None;
    }
    Some(DnsAnswer {
        pid: process_id,
        name,
        addresses,
    })
}

/// Lower case, no closing dot. `None` for an empty name or one with characters a host name
/// cannot have (the text may end up on screen).
fn normalize_name(name: &str) -> Option<String> {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    valid.then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    /// UTF-16 text with the closing zero, as the provider writes it.
    fn text(value: &str) -> Vec<u8> {
        value
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn payload(name: &str, query_type: u32, status: u32, results: &str) -> Vec<u8> {
        let mut bytes = text(name);
        bytes.extend_from_slice(&query_type.to_le_bytes());
        bytes.extend_from_slice(&722_968_478_755_063_936_u64.to_le_bytes());
        bytes.extend_from_slice(&status.to_le_bytes());
        bytes.extend_from_slice(&text(results));
        bytes
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn reads_the_name_and_addresses_of_a_lookup_that_worked() {
        // A real answer: two CNAME records, then the address.
        let bytes = payload(
            "www.microsoft.com",
            1,
            0,
            "type: 5 www.microsoft.com-c-3.edgekey.net;type: 5 e13678.dscb.akamaiedge.net;23.197.162.102;",
        );
        let answer = parse(3008, 0, 4321, &bytes).unwrap();
        assert_eq!(answer.pid, 4321);
        assert_eq!(answer.name, "www.microsoft.com");
        assert_eq!(answer.addresses, [ip("23.197.162.102")]);
    }

    #[test]
    fn writes_ipv4_in_an_ipv6_answer_as_ipv4() {
        let bytes = payload(
            "example.org",
            28,
            0,
            "2606:4700:10::6814:1a88;::ffff:104.20.26.136;::ffff:104.20.26.136;",
        );
        let answer = parse(3008, 0, 1, &bytes).unwrap();
        assert_eq!(
            answer.addresses,
            [ip("2606:4700:10::6814:1a88"), ip("104.20.26.136")]
        );
    }

    #[test]
    fn tidies_the_name() {
        let bytes = payload("GitHub.COM.", 1, 0, "140.82.121.3;");
        assert_eq!(parse(3008, 0, 1, &bytes).unwrap().name, "github.com");
    }

    #[test]
    fn ignores_lookups_that_failed_or_found_nothing() {
        assert!(parse(3008, 0, 1, &payload("wpad", 1, 9003, "")).is_none());
        assert!(parse(3008, 0, 1, &payload("a.test", 1, 87, "")).is_none());
        // It worked but only CNAME records came back.
        let only_names = payload("a.test", 1, 0, "type: 5 b.test;");
        assert!(parse(3008, 0, 1, &only_names).is_none());
    }

    #[test]
    fn ignores_other_events_and_versions() {
        let bytes = payload("a.test", 1, 0, "1.2.3.4;");
        assert!(parse(3006, 0, 1, &bytes).is_none());
        assert!(parse(3020, 0, 1, &bytes).is_none());
        assert!(parse(3008, 1, 1, &bytes).is_none());
    }

    #[test]
    fn refuses_names_that_are_not_host_names() {
        for name in ["", ".", "a b.test", "<script>.test", "caf\u{e9}.test"] {
            let bytes = payload(name, 1, 0, "1.2.3.4;");
            assert!(parse(3008, 0, 1, &bytes).is_none(), "{name:?}");
        }
    }

    #[test]
    fn never_reads_past_the_end() {
        let bytes = payload("a.test", 1, 0, "1.2.3.4;");
        assert!(parse(3008, 0, 1, &bytes).is_some());
        for length in 0..bytes.len() {
            assert!(parse(3008, 0, 1, &bytes[..length]).is_none(), "{length}");
        }
    }

    #[test]
    fn refuses_a_name_without_an_end() {
        // 400 characters and no closing zero: not a host name, and not read to the end.
        let long: Vec<u8> = "a"
            .repeat(400)
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(parse(3008, 0, 1, &long).is_none());
    }

    #[test]
    fn refuses_broken_utf16() {
        // A lone high surrogate where the name should be.
        let mut bytes = vec![0x00, 0xD8, 0x00, 0x00];
        bytes.extend_from_slice(&[0; 20]);
        assert!(parse(3008, 0, 1, &bytes).is_none());
    }

    #[test]
    fn keeps_a_bounded_number_of_addresses() {
        let many = (0..200_u32)
            .map(|n| {
                Ipv4Addr::new(
                    10,
                    0,
                    u8::try_from(n / 100).unwrap(),
                    u8::try_from(n % 100).unwrap(),
                )
            })
            .map(|address| address.to_string())
            .collect::<Vec<_>>()
            .join(";");
        let answer = parse(3008, 0, 1, &payload("big.test", 1, 0, &many)).unwrap();
        assert_eq!(answer.addresses.len(), MAX_ADDRESSES);
    }
}
