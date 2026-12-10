//! Names that many owners share: `com`, `co.uk`, `com.au`. They come from the ICANN section of
//! the bundled Public Suffix List (<https://publicsuffix.org>, Mozilla Public License 2.0).
//!
//! A website is something below such a name, so a name that is one of them is no website.
//! Blocking `co.uk` would block every website of a country.

use std::collections::HashSet;
use std::sync::LazyLock;

/// The bundled list: one rule a line (`co.uk`, `*.ck`, `!www.ck`), with `#` comment lines.
const LIST: &str = include_str!("../data/public_suffixes.txt");

struct Rules {
    /// `co.uk`: this name is a public suffix.
    exact: HashSet<&'static str>,
    /// `*.ck`: every name directly below `ck` is a public suffix.
    wildcard: HashSet<&'static str>,
    /// `!www.ck`: this name is not one, although a wildcard says so.
    exceptions: HashSet<&'static str>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let mut rules = Rules {
        exact: HashSet::new(),
        wildcard: HashSet::new(),
        exceptions: HashSet::new(),
    };
    for line in LIST.lines().filter(|line| !line.starts_with('#')) {
        if let Some(name) = line.strip_prefix('!') {
            rules.exceptions.insert(name);
        } else if let Some(name) = line.strip_prefix("*.") {
            rules.wildcard.insert(name);
        } else if !line.is_empty() {
            rules.exact.insert(line);
        }
    }
    rules
});

/// Whether `name` is a public suffix. `name` is lower case, as [`crate::control::rules::website_name`]
/// leaves it, without a dot at either end.
pub(crate) fn is_public_suffix(name: &str) -> bool {
    let rules = &*RULES;
    if rules.exceptions.contains(name) {
        return false;
    }
    if rules.exact.contains(name) {
        return true;
    }
    name.split_once('.')
        .is_some_and(|(_, parent)| rules.wildcard.contains(parent))
}

/// The part of `name` that one owner registered: the public suffix and the label before it.
/// `tracker.eu.example.co.uk` gives `example.co.uk`. `None` when `name` is itself a public suffix
/// or has only one label. A name under a suffix that the list does not know counts its last label
/// as the suffix.
pub(crate) fn registrable_domain(name: &str) -> Option<&str> {
    let mut previous: Option<usize> = None;
    let mut start = 0;
    loop {
        if is_public_suffix(&name[start..]) {
            break;
        }
        match name[start..].find('.') {
            Some(dot) => {
                previous = Some(start);
                start += dot + 1;
            }
            None => break,
        }
    }
    previous.map(|from| &name[from..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_names_that_many_owners_share() {
        for name in ["com", "co.uk", "com.au", "org.pl", "net"] {
            assert!(is_public_suffix(name), "{name}");
        }
    }

    #[test]
    fn knows_a_website_is_below_such_a_name() {
        for name in [
            "example.com",
            "bbc.co.uk",
            "www.example.com.au",
            "allegro.pl",
        ] {
            assert!(!is_public_suffix(name), "{name}");
        }
    }

    #[test]
    fn follows_a_wildcard_and_its_exception() {
        // `*.ck` makes every name below `ck` a suffix, except `www.ck`.
        assert!(is_public_suffix("anything.ck"));
        assert!(!is_public_suffix("www.ck"));
        assert!(!is_public_suffix("a.anything.ck"));
    }

    #[test]
    fn leaves_out_the_names_of_private_owners() {
        // A site host such as `github.io` is the choice of whoever blocks it, not a country.
        assert!(!is_public_suffix("github.io"));
        assert!(!is_public_suffix("blogspot.com"));
    }

    #[test]
    fn is_not_fooled_by_what_is_not_a_name() {
        assert!(!is_public_suffix(""));
        assert!(!is_public_suffix("."));
        assert!(!is_public_suffix("COM"), "names are compared in lower case");
    }

    #[test]
    fn finds_what_one_owner_registered() {
        assert_eq!(registrable_domain("example.com"), Some("example.com"));
        assert_eq!(registrable_domain("www.example.com"), Some("example.com"));
        assert_eq!(
            registrable_domain("r3---sn-abc.eu.example.co.uk"),
            Some("example.co.uk")
        );
        assert_eq!(registrable_domain("a.b.allegro.pl"), Some("allegro.pl"));
    }

    #[test]
    fn finds_nothing_for_a_suffix_or_a_single_label() {
        for name in ["com", "co.uk", "localhost", ""] {
            assert_eq!(registrable_domain(name), None, "{name}");
        }
    }

    #[test]
    fn counts_the_last_label_as_the_suffix_when_the_list_does_not_know_it() {
        assert_eq!(registrable_domain("printer.lan"), Some("printer.lan"));
        assert_eq!(registrable_domain("a.printer.lan"), Some("printer.lan"));
    }

    #[test]
    fn follows_a_wildcard_and_its_exception_for_the_registered_part() {
        // `*.ck` makes `b.ck` a suffix, so the owner registered `a.b.ck`. `www.ck` is no suffix.
        assert_eq!(registrable_domain("x.a.b.ck"), Some("a.b.ck"));
        assert_eq!(registrable_domain("x.www.ck"), Some("www.ck"));
    }

    #[test]
    fn keeps_hosts_of_private_owners_whole_below_their_suffix() {
        // Private suffixes (`github.io`) are not in the ICANN section, so this is by design.
        assert_eq!(registrable_domain("someone.github.io"), Some("github.io"));
    }
}
