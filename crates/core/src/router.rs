//! Reading the list of devices from a router (ADR-035).
//!
//! Everything here is pure: it builds the request bytes and reads the answer bytes. The service
//! sends the request with [`crate::net_source::LanProbe::tcp_exchange`], only to the router that
//! was connected, and never writes anything to the router.
//!
//! One module for each kind of router. To add a kind: a variant of
//! [`ConnectorKind`](crate::api::ConnectorKind), a module here with the request and the reader,
//! one fixture file in `tests/fixtures/`, and a line in each function below.

pub mod halny;

use std::net::Ipv4Addr;

use crate::api::{ConnectorKind, DeviceLink};
use crate::lan::http::{HttpUrl, MAX_ROUTER_BODY, parse_response_limited};
use crate::model::MacAddress;
use crate::oui;

/// The most devices read from one answer. The rest is dropped.
pub(crate) const MAX_HOSTS: usize = 512;

/// One device in the router's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterHost {
    /// The device's hardware address.
    pub mac: MacAddress,
    /// The address the router gave it.
    pub ip: Ipv4Addr,
    /// The name the device sent when it asked for an address, cleaned up.
    pub name: Option<String>,
    /// The router says the device is connected right now.
    pub online: bool,
    /// How it is connected.
    pub link: Option<DeviceLink>,
}

/// What came back from the router.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The list of devices.
    Hosts(Vec<RouterHost>),
    /// The router refused the user name or the password (401 or 403).
    Refused,
    /// An answer SpiderRed cannot read: not HTTP, an error, too big, or not the expected list.
    Unreadable,
}

impl ConnectorKind {
    /// The text saved in the database.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Halny => "halny",
        }
    }

    /// The kind for a saved text, if it is one of ours.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Halny].into_iter().find(|kind| kind.as_str() == text)
    }
}

/// The TCP port the API of this kind of router listens on.
pub const fn port(kind: ConnectorKind) -> u16 {
    match kind {
        ConnectorKind::Halny => halny::PORT,
    }
}

/// The user name this kind of router usually has for its API, to fill in.
pub const fn default_user(kind: ConnectorKind) -> &'static str {
    match kind {
        ConnectorKind::Halny => halny::USER,
    }
}

/// The request that asks the router at `gateway` for its list of devices. `GET` only.
pub fn request(kind: ConnectorKind, gateway: Ipv4Addr, user: &str, password: &str) -> Vec<u8> {
    match kind {
        ConnectorKind::Halny => halny::hosts_request(gateway, user, password),
    }
}

/// The address that is asked: the router, on the port of its API.
pub fn target(kind: ConnectorKind, gateway: Ipv4Addr) -> HttpUrl {
    HttpUrl {
        host: gateway,
        port: port(kind),
        path: match kind {
            ConnectorKind::Halny => halny::PATH.to_owned(),
        },
    }
}

/// Reads what the router answered. The body is never logged: other pages of a router's API
/// carry passwords, and a wrong answer must not put them in a log.
pub fn read_answer(kind: ConnectorKind, bytes: &[u8]) -> Answer {
    let Some(response) = parse_response_limited(bytes, MAX_ROUTER_BODY) else {
        return Answer::Unreadable;
    };
    match response.status {
        401 | 403 => Answer::Refused,
        200 => match kind {
            ConnectorKind::Halny => halny::parse_hosts(&response.body),
        },
        _ => Answer::Unreadable,
    }
}

/// The kind of router that probably fits a router made by `vendor`, as the hardware address
/// says. `None` when SpiderRed does not know one.
pub fn suggest(vendor: Option<&str>) -> Option<ConnectorKind> {
    let vendor = vendor?.to_ascii_lowercase();
    ["fibrain", "halny"]
        .iter()
        .any(|name| vendor.contains(name))
        .then_some(ConnectorKind::Halny)
}

/// The usual user name and password of this kind of router, worked out from the router's
/// hardware address, from the maker's public documents. A guess to fill in, not a secret.
pub fn password_hint(kind: ConnectorKind, router: MacAddress) -> Option<String> {
    match kind {
        ConnectorKind::Halny => Some(halny::default_password(router)),
    }
}

/// The maker of the router, as the hardware address says, in a form for a card.
pub fn maker(router: MacAddress) -> Option<String> {
    oui::vendor_name(router)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_halny_for_a_fibrain_router_and_nothing_else() {
        assert_eq!(suggest(Some("Fibrain")), Some(ConnectorKind::Halny));
        assert_eq!(
            suggest(Some("FIBRAIN Sp. z o.o.")),
            Some(ConnectorKind::Halny)
        );
        assert_eq!(suggest(Some("Netgear")), None);
        assert_eq!(suggest(None), None);
    }

    #[test]
    fn knows_the_maker_of_the_halny_gateway_of_the_author() {
        let router = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
        assert_eq!(maker(router).as_deref(), Some("Fibrain"));
        assert_eq!(
            maker(router)
                .as_deref()
                .and_then(|name| suggest(Some(name))),
            Some(ConnectorKind::Halny)
        );
    }

    #[test]
    fn saves_and_reads_back_every_kind_by_its_text() {
        let kind = ConnectorKind::Halny;
        assert_eq!(ConnectorKind::parse(kind.as_str()), Some(kind));
        assert_eq!(ConnectorKind::parse("fritzbox"), None);
    }

    #[test]
    fn asks_the_router_on_the_port_of_its_api() {
        let target = target(ConnectorKind::Halny, Ipv4Addr::new(192, 168, 33, 1));
        assert_eq!(target.port, 48_626);
        assert_eq!(target.path, "/api/v2/lan_hosts_info");
    }

    #[test]
    fn tells_a_refusal_from_an_unreadable_answer() {
        let refused = b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(read_answer(ConnectorKind::Halny, refused), Answer::Refused);
        let error = b"HTTP/1.1 500 Oops\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(read_answer(ConnectorKind::Halny, error), Answer::Unreadable);
        assert_eq!(
            read_answer(ConnectorKind::Halny, b"not http"),
            Answer::Unreadable
        );
    }
}
