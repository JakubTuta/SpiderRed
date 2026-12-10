//! Who made a network chip: the bundled IEEE OUI list (MA-L), see ADR-018.
//!
//! The first three bytes of a hardware address name the maker. Private (randomized) and group
//! addresses carry no maker, so they get none.

use std::sync::LazyLock;

use crate::model::MacAddress;

/// The bundled list: `AABBCC<TAB>Registered name`, sorted, with `#` comment lines.
const LIST: &str = include_str!("../data/oui.tsv");

/// Longest maker name shown, in characters.
const MAX_SHORT_NAME_CHARS: usize = 40;

static TABLE: LazyLock<Vec<(u32, &'static str)>> = LazyLock::new(|| parse(LIST));

fn parse(text: &'static str) -> Vec<(u32, &'static str)> {
    let mut table: Vec<(u32, &'static str)> = text
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let (prefix, name) = line.split_once('\t')?;
            Some((u32::from_str_radix(prefix, 16).ok()?, name.trim()))
        })
        .collect();
    table.sort_by_key(|(prefix, _)| *prefix);
    table
}

/// The maker's name as the IEEE registered it, for example `Apple, Inc.`.
///
/// `None` for private (locally administered) and group addresses, and for makers that are not
/// in the list.
pub fn vendor(mac: MacAddress) -> Option<&'static str> {
    if mac.is_locally_administered() || mac.is_multicast() {
        return None;
    }
    let [a, b, c, ..] = mac.octets();
    let prefix = u32::from_be_bytes([0, a, b, c]);
    let table = &*TABLE;
    let at = table
        .binary_search_by_key(&prefix, |(known, _)| *known)
        .ok()?;
    table.get(at).map(|(_, name)| *name)
}

/// The maker's name in a form that fits a device card: `Apple`, `Samsung`, `Hon Hai Precision`.
pub(crate) fn vendor_name(mac: MacAddress) -> Option<String> {
    vendor(mac)
        .map(short_vendor)
        .filter(|name| !name.is_empty())
}

/// Brands that appear in many registered names, with the name to show. The first entry whose
/// key is contained in the registered name (ignoring case) wins.
const BRANDS: [(&str, &str); 44] = [
    ("apple", "Apple"),
    ("samsung", "Samsung"),
    ("huawei", "Huawei"),
    ("xiaomi", "Xiaomi"),
    ("google", "Google"),
    ("amazon", "Amazon"),
    ("sony interactive", "Sony Interactive"),
    ("sony", "Sony"),
    ("lg electronics", "LG"),
    ("tp-link", "TP-Link"),
    ("netgear", "Netgear"),
    ("asustek", "ASUS"),
    ("intel", "Intel"),
    ("microsoft", "Microsoft"),
    ("espressif", "Espressif"),
    ("hewlett packard", "HP"),
    ("hp inc", "HP"),
    ("dell", "Dell"),
    ("lenovo", "Lenovo"),
    ("realtek", "Realtek"),
    ("raspberry pi", "Raspberry Pi"),
    ("nintendo", "Nintendo"),
    ("sonos", "Sonos"),
    ("philips", "Philips"),
    ("signify", "Signify"),
    ("allterco", "Shelly"),
    ("shelly", "Shelly"),
    ("tuya", "Tuya"),
    ("roku", "Roku"),
    ("canon", "Canon"),
    ("brother industries", "Brother"),
    ("seiko epson", "Epson"),
    ("synology", "Synology"),
    ("qnap", "QNAP"),
    ("ubiquiti", "Ubiquiti"),
    ("cisco", "Cisco"),
    ("avm", "AVM"),
    ("hikvision", "Hikvision"),
    ("guangdong oppo", "OPPO"),
    ("oneplus", "OnePlus"),
    ("motorola", "Motorola"),
    ("d-link", "D-Link"),
    ("mikrotik", "MikroTik"),
    ("zyxel", "Zyxel"),
];

/// Words at the end of a registered name that only say what kind of company it is.
const COMPANY_WORDS: [&str; 22] = [
    "inc",
    "inc.",
    "corp",
    "corp.",
    "corporation",
    "corporate",
    "co",
    "co.",
    "company",
    "ltd",
    "ltd.",
    "limited",
    "llc",
    "gmbh",
    "ag",
    "sa",
    "s.a.",
    "bv",
    "b.v.",
    "pte",
    "pty",
    "plc",
];

/// Shortens a registered name for display: a known brand name, else the name without company
/// words such as `Inc.` and `Co.,Ltd`, in normal capitals, at most 40 characters.
pub(crate) fn short_vendor(registered: &str) -> String {
    let lower = registered.to_lowercase();
    if let Some((_, brand)) = BRANDS.iter().find(|(key, _)| mentions(&lower, key)) {
        return (*brand).to_owned();
    }

    let without_notes = strip_parentheses(registered);
    let mut words: Vec<&str> = without_notes
        .split(|c: char| c.is_whitespace() || c == ',' || c == '\u{FF0C}')
        .filter(|word| !word.is_empty())
        .collect();
    while words.len() > 1
        && words
            .last()
            .is_some_and(|last| COMPANY_WORDS.contains(&last.to_lowercase().as_str()))
    {
        words.pop();
    }

    let shout = words
        .iter()
        .all(|word| !word.chars().any(char::is_lowercase));
    let mut name = words
        .iter()
        .map(|word| {
            if shout && word.chars().count() > 3 {
                title_case(word)
            } else {
                (*word).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if name.chars().count() > MAX_SHORT_NAME_CHARS {
        name = name.chars().take(MAX_SHORT_NAME_CHARS).collect();
        if let Some(cut) = name.rfind(' ') {
            name.truncate(cut);
        }
    }
    name.trim().trim_end_matches(['.', ',']).to_owned()
}

/// Whether the lowercase registered name is about the brand `key`. Keys with a space or a dash
/// must appear as written. Other keys must be a whole word, or (when long) the start of one, so
/// that `intel` does not match `Intelligent`.
fn mentions(lower: &str, key: &str) -> bool {
    if key.contains([' ', '-']) {
        return lower.contains(key);
    }
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word == key || (key.len() >= 6 && word.starts_with(key)))
}

fn strip_parentheses(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// `XEROX` becomes `Xerox`, `ELECTRO-MECHANICS` becomes `Electro-Mechanics`.
fn title_case(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut at_start = true;
    for c in word.chars() {
        if at_start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        at_start = !c.is_alphanumeric();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac(bytes: [u8; 6]) -> MacAddress {
        MacAddress::new(bytes)
    }

    #[test]
    fn finds_the_maker_of_a_known_prefix() {
        let found = vendor(mac([0x00, 0x00, 0x0c, 0x12, 0x34, 0x56])).unwrap();
        assert!(found.to_lowercase().contains("cisco"), "{found}");
        assert_eq!(
            vendor_name(mac([0x00, 0x00, 0x0c, 1, 2, 3])).as_deref(),
            Some("Cisco")
        );
    }

    #[test]
    fn gives_no_maker_for_private_group_and_unknown_addresses() {
        assert_eq!(
            vendor(mac([0x02, 0x00, 0x0c, 1, 2, 3])),
            None,
            "private address"
        );
        assert_eq!(
            vendor(mac([0x01, 0x00, 0x0c, 1, 2, 3])),
            None,
            "group address"
        );
        // Any prefix that is not in the list, for a normal (not private, not group) address.
        let unlisted = (0u32..0x0100_0000)
            .find(|prefix| {
                (prefix >> 16).trailing_zeros() >= 2
                    && TABLE
                        .binary_search_by_key(prefix, |(known, _)| *known)
                        .is_err()
            })
            .unwrap();
        let [_, a, b, c] = unlisted.to_be_bytes();
        assert_eq!(vendor(mac([a, b, c, 1, 2, 3])), None, "unlisted");
    }

    #[test]
    fn the_bundled_list_is_sorted_and_big() {
        let table = &*TABLE;
        assert!(table.len() > 30_000, "{} entries", table.len());
        assert!(table.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn shortens_well_known_brands() {
        for (registered, shown) in [
            ("Apple, Inc.", "Apple"),
            ("SAMSUNG ELECTRO-MECHANICS(THAILAND)", "Samsung"),
            ("Samsung Electronics Co.,Ltd", "Samsung"),
            ("Intel Corporate", "Intel"),
            ("Espressif Inc.", "Espressif"),
            ("Realtek Semiconductor Corp.", "Realtek"),
            ("TP-LINK TECHNOLOGIES CO.,LTD.", "TP-Link"),
            ("Sony Interactive Entertainment Inc.", "Sony Interactive"),
            ("ASUSTek COMPUTER INC.", "ASUS"),
        ] {
            assert_eq!(short_vendor(registered), shown, "{registered}");
        }
    }

    #[test]
    fn drops_company_words_and_fixes_capitals_for_other_makers() {
        assert_eq!(short_vendor("XEROX CORPORATION"), "Xerox");
        assert_eq!(
            short_vendor("Hon Hai Precision Ind. Co.,Ltd."),
            "Hon Hai Precision Ind"
        );
        assert_eq!(short_vendor("Acme Gadgets GmbH"), "Acme Gadgets");
        assert_eq!(short_vendor("IBM Corp."), "IBM");
        assert_eq!(
            short_vendor("Murata Manufacturing Co., Ltd."),
            "Murata Manufacturing"
        );
    }

    #[test]
    fn does_not_mistake_a_longer_word_for_a_brand() {
        assert_eq!(
            short_vendor("Intelligent Systems Ltd"),
            "Intelligent Systems"
        );
        assert_eq!(short_vendor("Mikrotikls SIA"), "MikroTik");
        assert_eq!(short_vendor("Cisco-Linksys, LLC"), "Cisco");
    }

    #[test]
    fn treats_a_full_width_comma_like_a_comma() {
        assert_eq!(
            short_vendor("Shenzhen Bilian Electronic Co.\u{FF0C}Ltd"),
            "Shenzhen Bilian Electronic"
        );
    }

    #[test]
    fn keeps_one_word_even_when_it_looks_like_a_company_word() {
        assert_eq!(short_vendor("Co."), "Co");
        assert_eq!(short_vendor(""), "");
    }

    #[test]
    fn cuts_very_long_names_at_a_word() {
        let long = "Alpha Beta Gamma Delta Epsilon Zeta Eta Theta Iota Kappa Lambda";
        let short = short_vendor(long);
        assert!(short.chars().count() <= MAX_SHORT_NAME_CHARS);
        assert!(long.starts_with(&short), "{short}");
    }
}
