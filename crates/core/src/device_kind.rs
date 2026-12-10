//! A guess of what kind of device something is, from what it said about itself and who made
//! its network chip.
//!
//! It is only a guess. The rules run in order and the first one that fits wins. When nothing
//! fits, the answer is [`DeviceKind::Unknown`]: "We can't tell" is better than a wrong label.

use crate::api::DeviceKind;

/// What is known about a device.
#[derive(Debug, Clone, Copy)]
pub(crate) struct KindEvidence<'a> {
    /// The device is the default gateway.
    pub is_router: bool,
    /// The device is the PC running `SpiderRed`.
    pub is_this_pc: bool,
    /// The maker of the network chip, as shown to people (see [`crate::oui::short_vendor`]).
    pub vendor: Option<&'a str>,
    /// Services the device offers (`_ipp._tcp`, `ssdp:MediaRenderer`, ...).
    pub services: &'a [String],
    /// Every name and model text of the device: its own name, the name it gave itself, its model.
    pub names: &'a [&'a str],
    /// The device answered a NetBIOS name question, as Windows PCs and many NAS boxes do.
    pub answers_netbios: bool,
}

/// How a name text is matched.
#[derive(Clone, Copy)]
enum Word {
    /// The text contains these letters anywhere.
    Contains(&'static str),
    /// A word of the text is exactly this.
    Is(&'static str),
    /// A word of the text starts with this.
    Starts(&'static str),
}

/// Name rules, strongest first. A phone name beats a TV word because `iPhone` says more than `tv`.
const NAME_RULES: &[(DeviceKind, &[Word])] = &[
    (
        DeviceKind::Phone,
        &[
            Word::Contains("iphone"),
            Word::Contains("android"),
            Word::Starts("pixel"),
            Word::Starts("redmi"),
            Word::Starts("oneplus"),
            Word::Is("sm"),
            Word::Contains("galaxy-s"),
            Word::Contains("galaxy s"),
            Word::Contains("galaxy a"),
            Word::Contains("galaxy-a"),
        ],
    ),
    (
        DeviceKind::Tablet,
        &[
            Word::Contains("ipad"),
            Word::Contains("galaxy tab"),
            Word::Contains("galaxy-tab"),
            Word::Starts("tab"),
        ],
    ),
    (
        DeviceKind::Computer,
        &[
            Word::Contains("macbook"),
            Word::Contains("imac"),
            Word::Starts("desktop"),
            Word::Starts("laptop"),
            Word::Is("pc"),
            Word::Is("mac"),
            Word::Is("macmini"),
            Word::Is("thinkpad"),
        ],
    ),
    (
        DeviceKind::GameConsole,
        &[
            Word::Contains("playstation"),
            Word::Is("ps4"),
            Word::Is("ps5"),
            Word::Contains("xbox"),
            Word::Contains("nintendo"),
        ],
    ),
    (
        DeviceKind::Tv,
        &[
            Word::Contains("bravia"),
            Word::Contains("roku"),
            Word::Contains("chromecast"),
            Word::Contains("firetv"),
            Word::Contains("fire tv"),
            Word::Contains("appletv"),
            Word::Contains("apple tv"),
            Word::Contains("webos"),
            Word::Contains("tizen"),
            Word::Contains("smarttv"),
            Word::Is("tv"),
        ],
    ),
    (
        DeviceKind::Speaker,
        &[
            Word::Starts("echo"),
            Word::Contains("homepod"),
            Word::Contains("sonos"),
            Word::Contains("soundbar"),
            Word::Contains("speaker"),
            Word::Contains("nest mini"),
            Word::Contains("nest audio"),
            Word::Contains("google home"),
        ],
    ),
    (
        DeviceKind::Printer,
        &[
            Word::Contains("printer"),
            Word::Contains("laserjet"),
            Word::Contains("officejet"),
            Word::Contains("deskjet"),
            Word::Is("mfp"),
        ],
    ),
    (
        DeviceKind::Camera,
        &[
            Word::Is("cam"),
            Word::Contains("camera"),
            Word::Contains("ipcam"),
        ],
    ),
    (
        DeviceKind::Storage,
        &[
            Word::Is("nas"),
            Word::Contains("diskstation"),
            Word::Contains("synology"),
        ],
    ),
    (
        DeviceKind::SmartHome,
        &[
            Word::Contains("bulb"),
            Word::Contains("shelly"),
            Word::Contains("tasmota"),
            Word::Starts("esp"),
            Word::Is("plug"),
            Word::Contains("thermostat"),
        ],
    ),
];

/// Services that settle the kind, strongest first.
const STRONG_SERVICES: &[(DeviceKind, &[&str])] = &[
    (DeviceKind::Router, &["ssdp:InternetGatewayDevice"]),
    (
        DeviceKind::Printer,
        &[
            "ssdp:Printer",
            "_ipp._tcp",
            "_ipps._tcp",
            "_printer._tcp",
            "_pdl-datastream._tcp",
        ],
    ),
    (
        DeviceKind::Speaker,
        &["_spotify-connect._tcp", "_sonos._tcp"],
    ),
    (DeviceKind::Storage, &["_adisk._tcp"]),
];

/// Services that suggest a kind when the name said nothing, strongest first.
const WEAK_SERVICES: &[(DeviceKind, &[&str])] = &[
    (
        DeviceKind::Tv,
        &["_googlecast._tcp", "_airplay._tcp", "ssdp:MediaRenderer"],
    ),
    (DeviceKind::Speaker, &["_raop._tcp"]),
    (
        DeviceKind::Computer,
        &[
            "_smb._tcp",
            "_workstation._tcp",
            "_ssh._tcp",
            "_sftp-ssh._tcp",
            "_device-info._tcp",
        ],
    ),
    (DeviceKind::SmartHome, &["_hap._tcp", "_homekit._tcp"]),
];

/// Makers whose products are (nearly) all one kind, strongest first.
const VENDOR_RULES: &[(DeviceKind, &[&str])] = &[
    (DeviceKind::GameConsole, &["sony interactive", "nintendo"]),
    (DeviceKind::Speaker, &["sonos"]),
    (
        DeviceKind::Storage,
        &["synology", "qnap", "western digital", "seagate"],
    ),
    (
        DeviceKind::Camera,
        &[
            "hikvision",
            "dahua",
            "reolink",
            "axis",
            "wyze",
            "arlo",
            "eufy",
            "amcrest",
            "foscam",
        ],
    ),
    (
        DeviceKind::SmartHome,
        &[
            "espressif",
            "tuya",
            "shelly",
            "signify",
            "itead",
            "yeelight",
        ],
    ),
    (DeviceKind::Tv, &["roku", "vizio", "hisense"]),
    (
        DeviceKind::Printer,
        &[
            "canon", "brother", "epson", "lexmark", "xerox", "kyocera", "ricoh", "konica",
        ],
    ),
];

/// Makers that mostly build one kind, used only when nothing else was learned.
const WEAK_VENDOR_RULES: &[(DeviceKind, &[&str])] = &[
    (
        DeviceKind::Computer,
        &[
            "intel",
            "dell",
            "lenovo",
            "microsoft",
            "asus",
            "gigabyte",
            "micro-star",
            "acer",
            "raspberry pi",
            "hp",
        ],
    ),
    (
        DeviceKind::Phone,
        &["oneplus", "oppo", "motorola", "htc", "realme"],
    ),
];

/// Guesses the kind of a device. See the module docs for how.
pub(crate) fn guess_kind(evidence: &KindEvidence<'_>) -> DeviceKind {
    if evidence.is_router {
        return DeviceKind::Router;
    }
    if evidence.is_this_pc {
        return DeviceKind::Computer;
    }

    let has_service = |wanted: &str| evidence.services.iter().any(|known| known == wanted);
    let service_rule = |rules: &[(DeviceKind, &[&str])]| {
        rules
            .iter()
            .find(|(_, services)| services.iter().any(|service| has_service(service)))
            .map(|(kind, _)| *kind)
    };

    if let Some(kind) = service_rule(STRONG_SERVICES) {
        return kind;
    }

    let text = evidence
        .names
        .iter()
        .map(|name| name.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let matches = |rule: &Word| match *rule {
        Word::Contains(part) => text.contains(part),
        Word::Is(word) => words.contains(&word),
        Word::Starts(prefix) => words.iter().any(|word| word.starts_with(prefix)),
    };
    if let Some((kind, _)) = NAME_RULES
        .iter()
        .find(|(_, rules)| rules.iter().any(matches))
    {
        return *kind;
    }

    if let Some(kind) = service_rule(WEAK_SERVICES) {
        return kind;
    }

    let vendor = evidence.vendor.map(str::to_lowercase).unwrap_or_default();
    let vendor_rule = |rules: &[(DeviceKind, &[&str])]| {
        rules
            .iter()
            .find(|(_, makers)| makers.iter().any(|maker| vendor_is(&vendor, maker)))
            .map(|(kind, _)| *kind)
    };
    if let Some(kind) = vendor_rule(VENDOR_RULES) {
        return kind;
    }
    if evidence.answers_netbios {
        return DeviceKind::Computer;
    }
    vendor_rule(WEAK_VENDOR_RULES).unwrap_or(DeviceKind::Unknown)
}

/// Whether the (lowercase) maker name starts with `maker`, as a whole word.
fn vendor_is(vendor: &str, maker: &str) -> bool {
    vendor.strip_prefix(maker).is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|next| !next.is_alphanumeric())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(
        vendor: Option<&str>,
        services: &[&str],
        names: &[&str],
        answers_netbios: bool,
    ) -> DeviceKind {
        let services: Vec<String> = services.iter().map(|s| (*s).to_owned()).collect();
        guess_kind(&KindEvidence {
            is_router: false,
            is_this_pc: false,
            vendor,
            services: &services,
            names,
            answers_netbios,
        })
    }

    #[test]
    fn knows_the_router_and_this_pc() {
        let router = KindEvidence {
            is_router: true,
            is_this_pc: false,
            vendor: None,
            services: &[],
            names: &[],
            answers_netbios: false,
        };
        assert_eq!(guess_kind(&router), DeviceKind::Router);
        let this_pc = KindEvidence {
            is_router: false,
            is_this_pc: true,
            ..router
        };
        assert_eq!(guess_kind(&this_pc), DeviceKind::Computer);
    }

    #[test]
    fn says_unknown_when_nothing_fits() {
        assert_eq!(kind(None, &[], &[], false), DeviceKind::Unknown);
        assert_eq!(
            kind(Some("Apple"), &[], &["Device"], false),
            DeviceKind::Unknown
        );
    }

    #[test]
    fn guesses_from_services() {
        let cases: [(&str, DeviceKind); 11] = [
            ("ssdp:InternetGatewayDevice", DeviceKind::Router),
            ("ssdp:Printer", DeviceKind::Printer),
            ("_ipp._tcp", DeviceKind::Printer),
            ("_spotify-connect._tcp", DeviceKind::Speaker),
            ("_adisk._tcp", DeviceKind::Storage),
            ("_googlecast._tcp", DeviceKind::Tv),
            ("_airplay._tcp", DeviceKind::Tv),
            ("ssdp:MediaRenderer", DeviceKind::Tv),
            ("_raop._tcp", DeviceKind::Speaker),
            ("_smb._tcp", DeviceKind::Computer),
            ("_hap._tcp", DeviceKind::SmartHome),
        ];
        for (service, expected) in cases {
            assert_eq!(kind(None, &[service], &[], false), expected, "{service}");
        }
    }

    #[test]
    fn a_name_beats_a_weak_service() {
        assert_eq!(
            kind(None, &["_airplay._tcp"], &["Anna-MacBook-Pro"], false),
            DeviceKind::Computer
        );
        assert_eq!(
            kind(
                None,
                &["_googlecast._tcp"],
                &["Kitchen", "Google Home Mini"],
                false
            ),
            DeviceKind::Speaker
        );
    }

    #[test]
    fn a_strong_service_beats_a_name() {
        assert_eq!(
            kind(None, &["_ipp._tcp"], &["Living Room TV"], false),
            DeviceKind::Printer
        );
    }

    #[test]
    fn guesses_from_names() {
        let cases: [(&str, DeviceKind); 18] = [
            ("Jakub's iPhone", DeviceKind::Phone),
            ("Galaxy-S23", DeviceKind::Phone),
            ("android-1a2b3c", DeviceKind::Phone),
            ("Pixel-7", DeviceKind::Phone),
            ("iPad", DeviceKind::Tablet),
            ("Galaxy Tab S7", DeviceKind::Tablet),
            ("Anna-MacBook-Pro", DeviceKind::Computer),
            ("DESKTOP-4FG7K", DeviceKind::Computer),
            ("LAPTOP-9XZ", DeviceKind::Computer),
            ("PlayStation 5", DeviceKind::GameConsole),
            ("Xbox", DeviceKind::GameConsole),
            ("Living Room TV", DeviceKind::Tv),
            ("Echo Dot", DeviceKind::Speaker),
            ("Office Printer", DeviceKind::Printer),
            ("Front door camera", DeviceKind::Camera),
            ("DiskStation", DeviceKind::Storage),
            ("shellycolorbulb-FCF5C4B2E436", DeviceKind::SmartHome),
            ("ESP_1A2B3C", DeviceKind::SmartHome),
        ];
        for (name, expected) in cases {
            assert_eq!(kind(None, &[], &[name], false), expected, "{name}");
        }
    }

    #[test]
    fn does_not_find_words_inside_other_words() {
        assert_eq!(kind(None, &[], &["Settings"], false), DeviceKind::Unknown);
        assert_eq!(kind(None, &[], &["Fortune"], false), DeviceKind::Unknown);
        assert_eq!(kind(None, &[], &["Bulletin"], false), DeviceKind::Unknown);
    }

    #[test]
    fn guesses_from_the_maker() {
        let cases: [(&str, DeviceKind); 8] = [
            ("Sony Interactive", DeviceKind::GameConsole),
            ("Nintendo", DeviceKind::GameConsole),
            ("Sonos", DeviceKind::Speaker),
            ("Synology", DeviceKind::Storage),
            ("Hikvision", DeviceKind::Camera),
            ("Espressif", DeviceKind::SmartHome),
            ("Roku", DeviceKind::Tv),
            ("Canon", DeviceKind::Printer),
        ];
        for (vendor, expected) in cases {
            assert_eq!(kind(Some(vendor), &[], &[], false), expected, "{vendor}");
        }
    }

    #[test]
    fn a_nas_that_answers_netbios_is_still_storage() {
        assert_eq!(kind(Some("Synology"), &[], &[], true), DeviceKind::Storage);
    }

    #[test]
    fn a_device_that_answers_netbios_is_a_computer() {
        assert_eq!(kind(None, &[], &[], true), DeviceKind::Computer);
        assert_eq!(kind(Some("Apple"), &[], &[], true), DeviceKind::Computer);
    }

    #[test]
    fn weak_makers_only_decide_when_nothing_else_does() {
        assert_eq!(kind(Some("Intel"), &[], &[], false), DeviceKind::Computer);
        assert_eq!(kind(Some("Dell"), &[], &[], false), DeviceKind::Computer);
        assert_eq!(kind(Some("OnePlus"), &[], &[], false), DeviceKind::Phone);
        assert_eq!(
            kind(Some("Intel"), &[], &["Living Room TV"], false),
            DeviceKind::Tv
        );
        assert_eq!(
            kind(Some("Intelligent Systems"), &[], &[], false),
            DeviceKind::Unknown
        );
    }
}
