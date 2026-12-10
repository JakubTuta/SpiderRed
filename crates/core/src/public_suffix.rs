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
}
