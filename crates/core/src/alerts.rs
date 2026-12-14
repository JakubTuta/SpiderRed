//! The tray notification for devices that just joined the network.

use crate::api::AlertLink;

/// One device that just joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertDevice {
    /// The device, as in `Device::id`.
    pub id: i64,
    /// The name the device gave itself, if it did.
    pub name: Option<String>,
    /// Who made its network chip, if known.
    pub vendor: Option<String>,
}

/// One or more devices that just joined the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDeviceAlert {
    /// The new devices. Never empty when an alert is sent.
    pub devices: Vec<AlertDevice>,
}

/// What the notification says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastText {
    /// The bold first line.
    pub title: String,
    /// The text below it.
    pub body: String,
}

impl NewDeviceAlert {
    /// Where a click on the notification leads: the page of the device when there is one, the
    /// list of devices when there are several.
    pub fn link(&self) -> AlertLink {
        match self.devices.as_slice() {
            [only] => AlertLink::Device { id: only.id },
            _ => AlertLink::Devices,
        }
    }

    /// The words for the notification, in plain language. `None` when there is nothing to say.
    pub fn toast_text(&self) -> Option<ToastText> {
        let body = match self.devices.as_slice() {
            [] => return None,
            [only] => describe(only),
            many => format!(
                "{} new devices just joined. Open SpiderRed to see them.",
                many.len()
            ),
        };
        Some(ToastText {
            title: "New device on your network".to_owned(),
            body,
        })
    }
}

fn describe(device: &AlertDevice) -> String {
    match (device.name.as_deref(), device.vendor.as_deref()) {
        (Some(name), Some(vendor)) => format!("\u{201C}{name}\u{201D} ({vendor}) just joined."),
        (Some(name), None) => format!("\u{201C}{name}\u{201D} just joined."),
        (None, Some(vendor)) => format!("An unnamed {vendor} device just joined."),
        (None, None) => "An unnamed device just joined.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: Option<&str>, vendor: Option<&str>) -> AlertDevice {
        AlertDevice {
            id: 7,
            name: name.map(str::to_owned),
            vendor: vendor.map(str::to_owned),
        }
    }

    fn body(devices: Vec<AlertDevice>) -> String {
        NewDeviceAlert { devices }.toast_text().unwrap().body
    }

    #[test]
    fn names_the_device_and_its_maker() {
        assert_eq!(
            body(vec![device(Some("Galaxy S23"), Some("Samsung"))]),
            "\u{201C}Galaxy S23\u{201D} (Samsung) just joined."
        );
    }

    #[test]
    fn names_the_device_when_the_maker_is_unknown() {
        assert_eq!(
            body(vec![device(Some("Galaxy S23"), None)]),
            "\u{201C}Galaxy S23\u{201D} just joined."
        );
    }

    #[test]
    fn mentions_the_maker_of_an_unnamed_device() {
        assert_eq!(
            body(vec![device(None, Some("Samsung"))]),
            "An unnamed Samsung device just joined."
        );
    }

    #[test]
    fn admits_when_it_knows_nothing() {
        assert_eq!(
            body(vec![device(None, None)]),
            "An unnamed device just joined."
        );
    }

    #[test]
    fn counts_several_devices_instead_of_listing_them() {
        assert_eq!(
            body(vec![
                device(Some("A"), None),
                device(None, None),
                device(None, None)
            ]),
            "3 new devices just joined. Open SpiderRed to see them."
        );
    }

    #[test]
    fn leads_to_the_page_of_the_device_when_one_joined() {
        let alert = NewDeviceAlert {
            devices: vec![device(None, None)],
        };
        assert_eq!(alert.link(), AlertLink::Device { id: 7 });
    }

    #[test]
    fn leads_to_the_list_when_several_joined() {
        let alert = NewDeviceAlert {
            devices: vec![device(None, None), device(Some("Galaxy"), None)],
        };
        assert_eq!(alert.link(), AlertLink::Devices);
    }

    #[test]
    fn has_one_title_and_nothing_to_say_without_devices() {
        let alert = NewDeviceAlert {
            devices: vec![device(None, None)],
        };
        assert_eq!(
            alert.toast_text().unwrap().title,
            "New device on your network"
        );
        assert_eq!(NewDeviceAlert { devices: vec![] }.toast_text(), None);
    }
}
