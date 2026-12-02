//! Turns names that devices announce into names fit to show.

use std::net::IpAddr;

use crate::model::MAX_DEVICE_NAME_CHARS;

/// Endings that say where a name came from, not what the device is called.
const NETWORK_SUFFIXES: [&str; 6] = [
    ".home.arpa",
    ".localdomain",
    ".fritz.box",
    ".local",
    ".home",
    ".lan",
];

/// Cleans a name a device announced: trims it, drops a trailing dot and network endings such
/// as `.local` or `.lan`, and refuses names that say nothing.
///
/// `None` for an empty name, a name that is only an address, a name with control characters or
/// a name longer than 64 characters.
pub fn clean_name(raw: &str) -> Option<String> {
    let mut name = raw.trim().trim_end_matches('.');
    'strip: loop {
        for suffix in NETWORK_SUFFIXES {
            if let Some(stem) = strip_suffix_ignore_case(name, suffix) {
                name = stem.trim_end_matches('.');
                continue 'strip;
            }
        }
        break;
    }
    let name = name.trim();

    if name.is_empty()
        || name.chars().any(char::is_control)
        || name.chars().count() > MAX_DEVICE_NAME_CHARS
        || name.parse::<IpAddr>().is_ok()
        || looks_like_address(name)
    {
        return None;
    }
    Some(name.to_owned())
}

/// `192-168-1-30` or `192.168.1.30`, as routers sometimes name devices that never said a name.
fn looks_like_address(name: &str) -> bool {
    name.split(['.', '-'])
        .filter(|part| !part.is_empty())
        .all(|part| part.chars().all(|c| c.is_ascii_digit()))
}

fn strip_suffix_ignore_case<'a>(name: &'a str, suffix: &str) -> Option<&'a str> {
    let split = name.len().checked_sub(suffix.len())?;
    let (stem, tail) = (name.get(..split)?, name.get(split..)?);
    tail.eq_ignore_ascii_case(suffix).then_some(stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_network_endings_and_the_trailing_dot() {
        assert_eq!(
            clean_name("Galaxy-S23.local").as_deref(),
            Some("Galaxy-S23")
        );
        assert_eq!(
            clean_name("Galaxy-S23.local.").as_deref(),
            Some("Galaxy-S23")
        );
        assert_eq!(clean_name("nas.LAN").as_deref(), Some("nas"));
        assert_eq!(clean_name("tv.home.arpa").as_deref(), Some("tv"));
        assert_eq!(
            clean_name("fritz-repeater.fritz.box").as_deref(),
            Some("fritz-repeater")
        );
        assert_eq!(clean_name("pc.localdomain").as_deref(), Some("pc"));
        assert_eq!(clean_name("pc.lan.local").as_deref(), Some("pc"));
    }

    #[test]
    fn keeps_spaces_and_apostrophes() {
        assert_eq!(
            clean_name("  Jakub's iPhone ").as_deref(),
            Some("Jakub's iPhone")
        );
    }

    #[test]
    fn refuses_names_that_say_nothing() {
        assert_eq!(clean_name(""), None);
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(".local"), None);
        assert_eq!(clean_name("192.168.1.30"), None);
        assert_eq!(clean_name("192-168-1-30"), None);
        assert_eq!(clean_name("fe80::1"), None);
    }

    #[test]
    fn refuses_control_characters_and_long_names() {
        assert_eq!(clean_name("bad\u{7}name"), None);
        assert_eq!(clean_name("line\nbreak"), None);
        assert_eq!(clean_name(&"x".repeat(65)), None);
        assert!(clean_name(&"x".repeat(64)).is_some());
    }

    #[test]
    fn does_not_cut_a_name_that_merely_contains_an_ending() {
        assert_eq!(clean_name("lanparty").as_deref(), Some("lanparty"));
        assert_eq!(clean_name("My.Local.Box").as_deref(), Some("My.Local.Box"));
    }
}
