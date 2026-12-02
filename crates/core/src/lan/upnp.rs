//! UPnP device descriptions: the XML file a device offers about itself.

use std::net::IpAddr;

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

/// `MediaRenderer` for `urn:schemas-upnp-org:device:MediaRenderer:1`.
pub fn short_device_type(urn: &str) -> Option<String> {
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
