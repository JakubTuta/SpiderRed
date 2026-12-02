//! SSDP, the "who is there?" part of UPnP: one search packet to the whole network and the
//! answers that point to each device's description.

use std::net::Ipv4Addr;

/// The multicast group every UPnP device listens on.
pub const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
/// The UDP port of SSDP.
pub const PORT: u16 = 1900;
/// Seconds a device may wait before it answers.
pub const MAX_WAIT_SECS: u8 = 2;

/// Lines read from one answer.
const MAX_LINES: usize = 40;

/// The search packet: "every UPnP device and service, please answer".
pub fn search_request() -> Vec<u8> {
    format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {GROUP}:{PORT}\r\nMAN: \"ssdp:discover\"\r\n\
         MX: {MAX_WAIT_SECS}\r\nST: ssdp:all\r\nUSER-AGENT: SpiderRed\r\n\r\n"
    )
    .into_bytes()
}

/// What a device says in answer to a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResponse {
    /// Where its description can be fetched.
    pub location: String,
    /// What the device runs, for example `Linux/5.4 UPnP/1.0 MiniUPnPd/2.2`.
    pub server: Option<String>,
    /// The kind of thing that answered.
    pub search_target: Option<String>,
}

/// Reads an answer to [`search_request`]. `None` when it is not a successful answer or has no
/// `LOCATION`.
pub fn parse_response(bytes: &[u8]) -> Option<SearchResponse> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.split("\r\n").take(MAX_LINES);
    let mut status = lines.next()?.split_whitespace();
    if !status.next()?.starts_with("HTTP/1.") || status.next()? != "200" {
        return None;
    }

    let mut location = None;
    let mut server = None;
    let mut search_target = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let slot = match name.trim().to_ascii_lowercase().as_str() {
            "location" => &mut location,
            "server" => &mut server,
            "st" => &mut search_target,
            _ => continue,
        };
        slot.get_or_insert_with(|| value.to_owned());
    }
    Some(SearchResponse {
        location: location?,
        server,
        search_target,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_every_device_to_answer() {
        let text = String::from_utf8(search_request()).unwrap();
        assert!(text.starts_with("M-SEARCH * HTTP/1.1\r\n"));
        assert!(text.contains("HOST: 239.255.255.250:1900\r\n"));
        assert!(text.contains("MAN: \"ssdp:discover\"\r\n"));
        assert!(text.contains("MX: 2\r\n"));
        assert!(text.contains("ST: ssdp:all\r\n"));
        assert!(text.ends_with("\r\n\r\n"));
    }

    #[test]
    fn reads_an_answer_without_regard_to_header_case() {
        let raw = b"HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nlocation: http://192.168.1.30:8008/ssdp/device-desc.xml\r\nSERVER: Linux/3.8 UPnP/1.0 Cast/1.0\r\nSt: upnp:rootdevice\r\nUSN: uuid:abc::upnp:rootdevice\r\n\r\n";
        let response = parse_response(raw).unwrap();
        assert_eq!(
            response.location,
            "http://192.168.1.30:8008/ssdp/device-desc.xml"
        );
        assert_eq!(
            response.server.as_deref(),
            Some("Linux/3.8 UPnP/1.0 Cast/1.0")
        );
        assert_eq!(response.search_target.as_deref(), Some("upnp:rootdevice"));
    }

    #[test]
    fn keeps_the_first_of_a_repeated_header() {
        let raw = b"HTTP/1.1 200 OK\r\nLOCATION: http://10.0.0.1/a\r\nLOCATION: http://10.0.0.2/b\r\n\r\n";
        assert_eq!(parse_response(raw).unwrap().location, "http://10.0.0.1/a");
    }

    #[test]
    fn ignores_what_is_not_a_search_answer() {
        assert!(parse_response(b"").is_none());
        assert!(
            parse_response(b"NOTIFY * HTTP/1.1\r\nLOCATION: http://10.0.0.1/\r\n\r\n").is_none()
        );
        assert!(
            parse_response(b"HTTP/1.1 404 Not Found\r\nLOCATION: http://10.0.0.1/\r\n\r\n")
                .is_none()
        );
        assert!(
            parse_response(b"HTTP/1.1 200 OK\r\nSERVER: x\r\n\r\n").is_none(),
            "no location"
        );
        assert!(parse_response(b"HTTP/1.1 200 OK\r\nLOCATION:   \r\n\r\n").is_none());
        assert!(parse_response(&[0xFF, 0xFE, 0x00]).is_none());
    }
}
