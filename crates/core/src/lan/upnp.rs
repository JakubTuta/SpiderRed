//! UPnP device descriptions: the XML file a device offers about itself.

use std::net::{IpAddr, Ipv4Addr};

use super::http::{HttpUrl, parse_http_url, resolve, soap_request};
use super::names::clean_name;
use super::xml::{blocks, first_text};
use crate::discovery::{DeviceHint, HintSource};
use crate::model::MAX_DEVICE_NAME_CHARS;

/// A service a device offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    /// The service type, for example `urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1`.
    pub service_type: String,
    /// The address to send control calls to, as written in the description.
    pub control_url: String,
}

/// What a device says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    /// The name it shows to people.
    pub friendly_name: Option<String>,
    /// Who made it.
    pub manufacturer: Option<String>,
    /// The model name.
    pub model_name: Option<String>,
    /// The device type, for example `urn:schemas-upnp-org:device:MediaRenderer:1`.
    pub device_type: Option<String>,
    /// The base address that relative addresses in the description refer to, if it names one.
    pub base_url: Option<String>,
    /// The services of the device and of the devices inside it.
    pub services: Vec<Service>,
}

/// Reads a description. `None` when it says nothing about what the device is.
pub fn parse_description(xml: &str) -> Option<Description> {
    let description = Description {
        friendly_name: first_text(xml, "friendlyName"),
        manufacturer: first_text(xml, "manufacturer"),
        model_name: first_text(xml, "modelName"),
        device_type: first_text(xml, "deviceType"),
        base_url: first_text(xml, "URLBase"),
        services: blocks(xml, "service")
            .into_iter()
            .filter_map(|block| {
                Some(Service {
                    service_type: first_text(block, "serviceType")?,
                    control_url: first_text(block, "controlURL")?,
                })
            })
            .collect(),
    };
    let says_something = description.friendly_name.is_some()
        || description.model_name.is_some()
        || description.device_type.is_some();
    says_something.then_some(description)
}

/// The start of the service type that counts the bytes crossing the internet link.
const WAN_SERVICE_PREFIX: &str = "urn:schemas-upnp-org:service:WANCommonInterfaceConfig:";

/// Where to ask a router for its byte counters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WanEndpoint {
    /// The control address. Its host is always the router itself.
    pub url: HttpUrl,
    /// The service type, for example `urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1`.
    pub service_type: String,
}

/// Finds the byte-counter service in the router's description.
///
/// `location` is the address the description came from. `None` when the router has no such
/// service, or when its control address does not lead to `gateway` itself (ADR-017).
pub fn wan_endpoint(
    description: &Description,
    location: &HttpUrl,
    gateway: Ipv4Addr,
) -> Option<WanEndpoint> {
    let base = description
        .base_url
        .as_deref()
        .and_then(parse_http_url)
        .unwrap_or_else(|| location.clone());
    description.services.iter().find_map(|service| {
        let is_wan = service.service_type.starts_with(WAN_SERVICE_PREFIX)
            && service
                .service_type
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '-' | '_'));
        let url = resolve(&base, &service.control_url).filter(|url| url.host == gateway)?;
        is_wan.then(|| WanEndpoint {
            url,
            service_type: service.service_type.clone(),
        })
    })
}

/// A byte counter of the router.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counter {
    /// Bytes received from the internet.
    Received,
    /// Bytes sent to the internet.
    Sent,
}

impl Counter {
    const fn action(self) -> &'static str {
        match self {
            Self::Received => "GetTotalBytesReceived",
            Self::Sent => "GetTotalBytesSent",
        }
    }

    const fn result(self) -> &'static str {
        match self {
            Self::Received => "NewTotalBytesReceived",
            Self::Sent => "NewTotalBytesSent",
        }
    }
}

/// The request that reads one counter.
pub fn counter_request(endpoint: &WanEndpoint, counter: Counter) -> Vec<u8> {
    let action = counter.action();
    let service = &endpoint.service_type;
    let body = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:{action} xmlns:u=\"{service}\"/></s:Body></s:Envelope>"
    );
    soap_request(&endpoint.url, &format!("{service}#{action}"), &body)
}

/// The counter value in the router's answer. `None` when the answer is not a success or has no
/// number.
pub fn parse_counter(response: &super::http::Response, counter: Counter) -> Option<u64> {
    if response.status != 200 {
        return None;
    }
    let text = first_text(&response.text(), counter.result())?;
    if let Ok(value) = text.parse::<u64>() {
        return Some(value);
    }
    // A router that sends a 32-bit counter as a signed number prints it as negative above 2 GiB.
    let value: i64 = text.parse().ok()?;
    (i64::from(i32::MIN)..0)
        .contains(&value)
        .then(|| u64::try_from(value + (1 << 32)).ok())?
}

/// `MediaRenderer` for `urn:schemas-upnp-org:device:MediaRenderer:1`.
pub(crate) fn short_device_type(urn: &str) -> Option<String> {
    let mut parts = urn.split(':');
    let (_urn, _domain, kind, name) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    (kind == "device" && !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric()))
        .then(|| name.to_owned())
}

/// What a description tells about the device at `ip`: its name, model and kind (as the service
/// `ssdp:<Kind>`). `None` when it tells nothing usable.
pub fn hint_from_description(ip: IpAddr, description: &Description) -> Option<DeviceHint> {
    let name = description.friendly_name.as_deref().and_then(clean_name);
    let model = description
        .model_name
        .as_deref()
        .map(str::trim)
        .filter(|text| {
            !text.is_empty()
                && text.chars().count() <= MAX_DEVICE_NAME_CHARS
                && !text.chars().any(char::is_control)
        })
        .map(str::to_owned);
    let services: Vec<String> = description
        .device_type
        .as_deref()
        .and_then(short_device_type)
        .map(|kind| format!("ssdp:{kind}"))
        .into_iter()
        .collect();
    if name.is_none() && model.is_none() && services.is_empty() {
        return None;
    }
    Some(DeviceHint {
        ip,
        source: HintSource::Ssdp,
        name,
        model,
        services,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTER: &str = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <URLBase>http://192.168.1.1:5000/</URLBase>
  <device>
    <deviceType>urn:schemas-upnp-org:device:InternetGatewayDevice:1</deviceType>
    <friendlyName>Home Router</friendlyName>
    <manufacturer>Example Networks</manufacturer>
    <modelName>ER-100</modelName>
    <deviceList>
      <device>
        <deviceType>urn:schemas-upnp-org:device:WANDevice:1</deviceType>
        <serviceList>
          <service>
            <serviceType>urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1</serviceType>
            <controlURL>/ctl/CmnIfCfg</controlURL>
          </service>
        </serviceList>
      </device>
    </deviceList>
  </device>
</root>"#;

    fn ip() -> IpAddr {
        "192.168.1.1".parse().unwrap()
    }

    #[test]
    fn reads_a_router_description() {
        let description = parse_description(ROUTER).unwrap();
        assert_eq!(description.friendly_name.as_deref(), Some("Home Router"));
        assert_eq!(
            description.manufacturer.as_deref(),
            Some("Example Networks")
        );
        assert_eq!(description.model_name.as_deref(), Some("ER-100"));
        assert_eq!(
            description.base_url.as_deref(),
            Some("http://192.168.1.1:5000/")
        );
        assert_eq!(
            description.services,
            [Service {
                service_type: "urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1".into(),
                control_url: "/ctl/CmnIfCfg".into(),
            }]
        );
    }

    #[test]
    fn makes_a_hint_with_name_model_and_kind() {
        let hint = hint_from_description(ip(), &parse_description(ROUTER).unwrap()).unwrap();
        assert_eq!(hint.source, HintSource::Ssdp);
        assert_eq!(hint.name.as_deref(), Some("Home Router"));
        assert_eq!(hint.model.as_deref(), Some("ER-100"));
        assert_eq!(hint.services, ["ssdp:InternetGatewayDevice"]);
    }

    #[test]
    fn says_nothing_for_a_description_without_identity() {
        assert!(parse_description("<root><device></device></root>").is_none());
        assert!(parse_description("not xml at all").is_none());
        assert!(parse_description("").is_none());
    }

    #[test]
    fn cleans_names_and_drops_unreadable_models() {
        let description = Description {
            friendly_name: Some("Kitchen.local".into()),
            manufacturer: None,
            model_name: Some("bad\u{7}model".into()),
            device_type: Some("urn:custom:thing".into()),
            base_url: None,
            services: vec![],
        };
        let hint = hint_from_description(ip(), &description).unwrap();
        assert_eq!(hint.name.as_deref(), Some("Kitchen"));
        assert_eq!(hint.model, None);
        assert!(hint.services.is_empty(), "not a standard device type");
    }

    fn gateway() -> Ipv4Addr {
        Ipv4Addr::new(192, 168, 1, 1)
    }

    fn location() -> HttpUrl {
        parse_http_url("http://192.168.1.1:5000/rootDesc.xml").unwrap()
    }

    #[test]
    fn finds_the_byte_counter_service_of_the_router() {
        let description = parse_description(ROUTER).unwrap();
        let endpoint = wan_endpoint(&description, &location(), gateway()).unwrap();
        assert_eq!(endpoint.url.host, gateway());
        assert_eq!(endpoint.url.port, 5000);
        assert_eq!(endpoint.url.path, "/ctl/CmnIfCfg");
        assert!(
            endpoint
                .service_type
                .ends_with("WANCommonInterfaceConfig:1")
        );
    }

    #[test]
    fn refuses_a_control_address_that_leads_somewhere_else() {
        let elsewhere = ROUTER.replace("/ctl/CmnIfCfg", "http://192.168.1.77:80/ctl");
        let description = parse_description(&elsewhere).unwrap();
        assert_eq!(wan_endpoint(&description, &location(), gateway()), None);

        let public = ROUTER.replace("/ctl/CmnIfCfg", "http://8.8.8.8/ctl");
        let description = parse_description(&public).unwrap();
        assert_eq!(wan_endpoint(&description, &location(), gateway()), None);

        let other_router = parse_description(ROUTER).unwrap();
        assert_eq!(
            wan_endpoint(&other_router, &location(), Ipv4Addr::new(192, 168, 1, 2)),
            None,
            "the description must belong to the gateway"
        );
    }

    #[test]
    fn finds_nothing_when_the_router_has_no_counter_service() {
        let description = parse_description(
            "<root><device><deviceType>urn:schemas-upnp-org:device:InternetGatewayDevice:1</deviceType></device></root>",
        )
        .unwrap();
        assert_eq!(wan_endpoint(&description, &location(), gateway()), None);
    }

    #[test]
    fn refuses_a_service_type_with_odd_characters() {
        let odd = ROUTER.replace(
            "WANCommonInterfaceConfig:1",
            "WANCommonInterfaceConfig:1&quot; evil=&quot;x",
        );
        let description = parse_description(&odd).unwrap();
        assert_eq!(wan_endpoint(&description, &location(), gateway()), None);
    }

    #[test]
    fn builds_the_counter_request_for_the_router() {
        let description = parse_description(ROUTER).unwrap();
        let endpoint = wan_endpoint(&description, &location(), gateway()).unwrap();
        let request = String::from_utf8(counter_request(&endpoint, Counter::Received)).unwrap();
        assert!(request.starts_with("POST /ctl/CmnIfCfg HTTP/1.1\r\n"));
        assert!(request.contains("Host: 192.168.1.1:5000\r\n"));
        assert!(request.contains(
            "SOAPAction: \"urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1#GetTotalBytesReceived\""
        ));
        assert!(request.contains("<u:GetTotalBytesReceived xmlns:u=\"urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1\"/>"));
        let sent = String::from_utf8(counter_request(&endpoint, Counter::Sent)).unwrap();
        assert!(sent.contains("#GetTotalBytesSent\""));
    }

    fn answer(status: u16, body: &str) -> super::super::http::Response {
        super::super::http::Response {
            status,
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn reads_a_counter_from_the_answer() {
        let body = "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"x\"><s:Body>\
            <u:GetTotalBytesReceivedResponse xmlns:u=\"y\"><NewTotalBytesReceived>1234567</NewTotalBytesReceived>\
            </u:GetTotalBytesReceivedResponse></s:Body></s:Envelope>";
        assert_eq!(
            parse_counter(&answer(200, body), Counter::Received),
            Some(1_234_567)
        );
        assert_eq!(
            parse_counter(&answer(200, body), Counter::Sent),
            None,
            "the other counter"
        );
    }

    #[test]
    fn refuses_a_counter_answer_that_is_not_a_number_or_not_a_success() {
        let fault = "<s:Envelope><s:Body><s:Fault><faultstring>UPnPError</faultstring></s:Fault></s:Body></s:Envelope>";
        assert_eq!(parse_counter(&answer(500, fault), Counter::Received), None);
        let text = "<r><NewTotalBytesReceived>lots</NewTotalBytesReceived></r>";
        assert_eq!(parse_counter(&answer(200, text), Counter::Received), None);
        for negative in ["-2147483649", "-99999999999", "--5"] {
            let body = format!("<r><NewTotalBytesReceived>{negative}</NewTotalBytesReceived></r>");
            assert_eq!(
                parse_counter(&answer(200, &body), Counter::Received),
                None,
                "{negative}"
            );
        }
    }

    #[test]
    fn reads_a_32_bit_counter_that_the_router_prints_as_a_signed_number() {
        let counter = |text: &str| {
            let body = format!("<r><NewTotalBytesReceived>{text}</NewTotalBytesReceived></r>");
            parse_counter(&answer(200, &body), Counter::Received)
        };
        assert_eq!(counter("-5"), Some(4_294_967_291));
        assert_eq!(counter("-1"), Some(4_294_967_295));
        assert_eq!(counter("-2147483648"), Some(2_147_483_648));
        assert_eq!(counter("2147483647"), Some(2_147_483_647));
    }

    #[test]
    fn shortens_only_standard_device_types() {
        assert_eq!(
            short_device_type("urn:schemas-upnp-org:device:MediaRenderer:1").as_deref(),
            Some("MediaRenderer")
        );
        assert_eq!(
            short_device_type("urn:schemas-upnp-org:service:RenderingControl:1"),
            None
        );
        assert_eq!(short_device_type("urn:x:device:Bad Name:1"), None);
        assert_eq!(short_device_type("nonsense"), None);
    }
}
