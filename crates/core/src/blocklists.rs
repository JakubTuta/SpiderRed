//! The block lists people can switch on (ADR-033): a fixed catalog of well-known lists, and a
//! reader that turns the text of one into the names it blocks.
//!
//! Everything here is pure. The desktop app downloads a list, the service keeps it, and this
//! module only says which lists exist and what a text of one means. A list that is too big, or
//! that does not look like a list, is refused as a whole. It is never cut.

use std::collections::HashSet;
use std::net::IpAddr;

use jiff::Timestamp;

use crate::control::rules::website_name;
use crate::filter::{NameSet, NameSetTooBig};

/// The biggest text of a list that is read, in bytes.
pub const MAX_LIST_BYTES: usize = 16 * 1024 * 1024;

/// The most lines a list may have.
pub(crate) const MAX_LIST_LINES: usize = 1_000_000;

/// The most names one list may block.
pub(crate) const MAX_LIST_NAMES: usize = 400_000;

/// A block list that SpiderRed knows. Nothing else can be downloaded (ADR-033).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListSource {
    /// The list's id, in lower case with dashes. Used in the API and as a file name.
    pub id: &'static str,
    /// The name people see.
    pub title: &'static str,
    /// What the list is for, in plain words.
    pub description: &'static str,
    /// Where the desktop app downloads it. Always `https`.
    pub url: &'static str,
    /// The page of the people who make it.
    pub homepage: &'static str,
    /// The license of the list, as an SPDX name.
    pub license: &'static str,
    /// Something to know about the license, or an empty text.
    pub license_note: &'static str,
}

/// Every list people can choose from.
pub const SOURCES: &[ListSource] = &[
    ListSource {
        id: "stevenblack",
        title: "Ads and trackers (StevenBlack)",
        description: "A well-known list of websites that show ads or follow people around. It joins several lists into one.",
        url: "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts",
        homepage: "https://github.com/StevenBlack/hosts",
        license: "MIT",
        license_note: "The list joins lists of other people, and each of those has its own license.",
    },
    ListSource {
        id: "hagezi-light",
        title: "Ads and trackers, light (HaGeZi)",
        description: "Blocks ads, trackers and telemetry without going overboard. Made to break as few websites as possible.",
        url: "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/wildcard/light-onlydomains.txt",
        homepage: "https://github.com/hagezi/dns-blocklists",
        license: "GPL-3.0",
        license_note: "",
    },
    ListSource {
        id: "adguard-dns",
        title: "AdGuard DNS filter",
        description: "Made for blocking ads where a device asks for a name. It joins several well-known ad and tracker lists.",
        url: "https://adguardteam.github.io/HostlistsRegistry/assets/filter_1.txt",
        homepage: "https://github.com/AdguardTeam/AdGuardSDNSFilter",
        license: "GPL-3.0",
        license_note: "",
    },
];

/// The list with this id, or `None` when SpiderRed does not know it.
pub fn source(id: &str) -> Option<&'static ListSource> {
    SOURCES.iter().find(|source| source.id == id)
}

/// A copy older than this many days is called old. It is still used.
pub(crate) const OLD_AFTER_DAYS: i64 = 30;

/// A copy that arrived at `updated` is old at `now`.
pub fn is_old(updated: Timestamp, now: Timestamp) -> bool {
    now.as_millisecond()
        .saturating_sub(updated.as_millisecond())
        > OLD_AFTER_DAYS * 86_400_000
}

/// A copy of a list that is switched on is replaced when it is this many days old.
pub(crate) const REFRESH_AFTER_DAYS: i64 = 7;

/// A list that is switched on needs a new copy at `now`: it has none, or its copy is
/// [`REFRESH_AFTER_DAYS`] old.
pub fn is_due(updated: Option<Timestamp>, now: Timestamp) -> bool {
    updated.is_none_or(|updated| {
        now.as_millisecond()
            .saturating_sub(updated.as_millisecond())
            >= REFRESH_AFTER_DAYS * 86_400_000
    })
}

/// Why the text of a list was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    /// The text is longer than [`MAX_LIST_BYTES`].
    #[error("the list is bigger than {} MB", MAX_LIST_BYTES / (1024 * 1024))]
    TooBig,
    /// More than [`MAX_LIST_LINES`] lines.
    #[error("the list has more than {MAX_LIST_LINES} lines")]
    TooManyLines,
    /// More than [`MAX_LIST_NAMES`] names.
    #[error("the list blocks more than {MAX_LIST_NAMES} names")]
    TooManyNames,
    /// No line of it is a website name.
    #[error("no line of the list is a website name")]
    NoNames,
    /// Most lines are something else than website names: this is not a block list.
    #[error("most lines of the list are not website names")]
    NotAList,
}

impl ListError {
    /// What to tell the person, in plain words.
    pub const fn detail(self) -> &'static str {
        match self {
            Self::TooBig | Self::TooManyLines | Self::TooManyNames => {
                "This list is too big for SpiderRed. It was not used."
            }
            Self::NoNames | Self::NotAList => {
                "This does not look like a block list of website names. It was not used."
            }
        }
    }
}

/// What a list says: the names it blocks, and the names it lets through.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedList {
    /// The names the list blocks. A name from a hosts line covers itself only, any other name
    /// also covers every name below it.
    pub blocked: NameSet,
    /// The names the list lets through, even if another line of it blocks them.
    pub exceptions: NameSet,
    /// Lines that were left out because they say something else (a pattern, a path, a rule with
    /// options), not counting empty lines and comments.
    pub skipped_lines: usize,
}

impl ParsedList {
    /// The list as plain text that [`parse`] reads back to the same names: one name a line,
    /// `0.0.0.0 name` for a name that is blocked on its own, and `@@||name^` for a name that is
    /// let through.
    pub fn to_text(&self) -> String {
        let mut text = String::with_capacity(self.blocked.approx_bytes() + self.blocked.len());
        for name in self.blocked.suffix_names() {
            text.push_str(name);
            text.push('\n');
        }
        for name in self.blocked.exact_names() {
            text.push_str("0.0.0.0 ");
            text.push_str(name);
            text.push('\n');
        }
        for name in self.exceptions.iter() {
            text.push_str("@@||");
            text.push_str(name);
            text.push_str("^\n");
        }
        text
    }
}

/// What one line of a list means.
enum Line {
    /// Nothing: empty, a comment or a header.
    Nothing,
    /// Blocks these names and every name below them.
    Block(Vec<String>),
    /// Blocks exactly these names: the line of a hosts file.
    BlockExact(Vec<String>),
    /// Lets this name through.
    Allow(String),
    /// Says something that SpiderRed does not use.
    Skipped,
}

/// Reads the text of a list. It knows three kinds of lines, which lists mix freely:
///
/// - hosts lines: `0.0.0.0 ads.example.com`, which block that host and nothing below it, as a
///   hosts file does,
/// - plain names: `ads.example.com` or `*.ads.example.com`, which block the name and every name
///   below it, as a list of domains does,
/// - the simplest ad blocker rules: `||ads.example.com^` blocks the name and every name below
///   it, `@@||ads.example.com^` lets it through, each optionally with `$important`.
///
/// Everything else is skipped, and counted. A list that is too big, or that is mostly something
/// else, is refused whole.
pub fn parse(bytes: &[u8]) -> Result<ParsedList, ListError> {
    if bytes.len() > MAX_LIST_BYTES {
        return Err(ListError::TooBig);
    }
    // A byte order mark in front of the first line is no part of it. A newline at the very end
    // ends the last line; it does not start another.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    // Sets, so that a name that a list repeats counts once.
    let mut blocked: HashSet<String> = HashSet::new();
    let mut blocked_exact: HashSet<String> = HashSet::new();
    let mut allowed: HashSet<String> = HashSet::new();
    let mut skipped = 0_usize;
    for (index, raw) in bytes.split(|byte| *byte == b'\n').enumerate() {
        if index >= MAX_LIST_LINES {
            return Err(ListError::TooManyLines);
        }
        let line = match std::str::from_utf8(raw) {
            Ok(text) => read_line(text.trim()),
            Err(_) => Line::Skipped,
        };
        match line {
            Line::Nothing => {}
            Line::Block(names) => blocked.extend(names),
            Line::BlockExact(names) => blocked_exact.extend(names),
            Line::Allow(name) => {
                allowed.insert(name);
            }
            Line::Skipped => skipped += 1,
        }
        if blocked.len() + blocked_exact.len() > MAX_LIST_NAMES || allowed.len() > MAX_LIST_NAMES {
            return Err(ListError::TooManyNames);
        }
    }
    let kept = blocked.len() + blocked_exact.len() + allowed.len();
    if kept == 0 {
        return Err(ListError::NoNames);
    }
    if skipped > kept {
        return Err(ListError::NotAList);
    }
    let blocked = NameSet::with_exact(blocked, blocked_exact)
        .map_err(|NameSetTooBig| ListError::TooManyNames)?;
    if blocked.len() > MAX_LIST_NAMES {
        return Err(ListError::TooManyNames);
    }
    Ok(ParsedList {
        blocked,
        exceptions: NameSet::new(allowed).map_err(|NameSetTooBig| ListError::TooManyNames)?,
        skipped_lines: skipped,
    })
}

fn read_line(line: &str) -> Line {
    if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
        return Line::Nothing;
    }
    // The header of an ad blocker list: `[Adblock Plus 2.0]`.
    if line.starts_with('[') && line.ends_with(']') {
        return Line::Nothing;
    }
    if let Some(rule) = line.strip_prefix("@@||") {
        return match adblock_name(rule) {
            Some(name) => Line::Allow(name),
            None => Line::Skipped,
        };
    }
    if let Some(rule) = line.strip_prefix("||") {
        return match adblock_name(rule) {
            Some(name) => Line::Block(vec![name]),
            None => Line::Skipped,
        };
    }
    if line.contains(char::is_whitespace) {
        return hosts_line(line);
    }
    match plain_name(line) {
        Some(name) => Line::Block(vec![name]),
        None => Line::Skipped,
    }
}

/// `name^` or `name^$important`: the rest of a `||name^` rule.
fn adblock_name(rule: &str) -> Option<String> {
    let (name, options) = rule.split_once('^')?;
    if !(options.is_empty() || options.eq_ignore_ascii_case("$important")) {
        return None;
    }
    website_name(name).filter(|_| !name.contains('*') && !name.starts_with('.'))
}

/// `0.0.0.0 ads.example.com other.example.com # a comment`.
fn hosts_line(line: &str) -> Line {
    let mut words = line.split_whitespace();
    let Some(address) = words.next() else {
        return Line::Nothing;
    };
    if address.parse::<IpAddr>().is_err() {
        return Line::Skipped;
    }
    let names: Vec<String> = words
        .take_while(|word| !word.starts_with('#'))
        .filter_map(plain_name)
        .collect();
    if names.is_empty() {
        // `127.0.0.1 localhost` and the like: the line is fine, there is just nothing to block.
        Line::Nothing
    } else {
        Line::BlockExact(names)
    }
}

/// `name`, `*.name` or `.name`.
fn plain_name(word: &str) -> Option<String> {
    let name = word.strip_prefix('.').unwrap_or(word);
    if name.contains([
        '/', ':', '|', '^', '$', '@', '?', '=', '[', ']', '(', ')', '\\',
    ]) {
        return None;
    }
    website_name(name).filter(|name| name != "localhost.localdomain")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::protection::is_never_blocked;

    #[test]
    fn calls_a_copy_old_after_thirty_days() {
        let day = 86_400_000;
        let start = Timestamp::from_millisecond(1_000).unwrap();
        let at = |days: i64| Timestamp::from_millisecond(1_000 + days * day).unwrap();
        assert!(!is_old(start, at(30)));
        assert!(is_old(
            start,
            Timestamp::from_millisecond(1_001 + 30 * day).unwrap()
        ));
        assert!(!is_old(at(5), start));
    }

    #[test]
    fn needs_a_new_copy_when_there_is_none_or_it_is_a_week_old() {
        let day = 86_400_000;
        let start = Timestamp::from_millisecond(1_000).unwrap();
        let at = |ms: i64| Timestamp::from_millisecond(1_000 + ms).unwrap();
        assert!(is_due(None, start));
        assert!(!is_due(Some(start), at(7 * day - 1)));
        assert!(is_due(Some(start), at(7 * day)));
        assert!(
            !is_due(Some(at(5)), start),
            "a copy from the future is not due"
        );
    }

    fn parsed(text: &str) -> ParsedList {
        parse(text.as_bytes()).unwrap()
    }

    fn blocked(list: &ParsedList) -> Vec<&str> {
        list.blocked.iter().collect()
    }

    #[test]
    fn reads_hosts_lines_and_leaves_out_the_names_of_this_pc() {
        let list = parsed(
            "# Title: a hosts list\n\
             127.0.0.1 localhost\n\
             127.0.0.1 localhost.localdomain\n\
             255.255.255.255 broadcasthost\n\
             ::1 ip6-localhost\n\
             fe80::1%lo0 localhost\n\
             0.0.0.0 ads.example.com\n\
             0.0.0.0 Tracker.Example.NET  # a trailing comment\n\
             0.0.0.0 a b.example.org c.example.org\n\
             \n",
        );
        assert_eq!(
            blocked(&list),
            [
                "ads.example.com",
                "b.example.org",
                "c.example.org",
                "tracker.example.net"
            ]
        );
        assert!(list.exceptions.is_empty());
    }

    #[test]
    fn reads_plain_names_with_and_without_a_star() {
        let list =
            parsed("ads.example.com\n*.tracker.example.net\n.old.example.org\r\nEXAMPLE.io\n");
        assert_eq!(
            blocked(&list),
            [
                "ads.example.com",
                "example.io",
                "old.example.org",
                "tracker.example.net"
            ]
        );
    }

    #[test]
    fn reads_the_simple_ad_blocker_rules_and_their_exceptions() {
        let list = parsed(
            "[Adblock Plus 2.0]\n\
             ! Title: a list\n\
             ||ads.example.com^\n\
             ||tracker.example.net^$important\n\
             @@||shop.example.com^\n\
             @@||cdn.example.net^$important\n",
        );
        assert_eq!(blocked(&list), ["ads.example.com", "tracker.example.net"]);
        assert_eq!(
            list.exceptions.iter().collect::<Vec<_>>(),
            ["cdn.example.net", "shop.example.com"]
        );
        assert_eq!(list.skipped_lines, 0);
    }

    #[test]
    fn skips_what_it_does_not_use_and_counts_it() {
        let list = parsed(
            "||ads.example.com^\n\
             ||part.example.com\n\
             ||x.example.com^$badfilter\n\
             ||x.example.com^$dnsrewrite=1.2.3.4\n\
             @@||x.example.com^|\n\
             ||*.example.com^\n\
             /^139\\.45\\.197\\.2(4[0-9])/\n\
             http://example.com/ads\n\
             example.com##.banner\n\
             user@example.com\n\
             10.0.0.1\n\
             1.2.3.4 5.6.7.8\n\
             n1.example.com\nn2.example.com\nn3.example.com\nn4.example.com\n\
             n5.example.com\nn6.example.com\nn7.example.com\nn8.example.com\n\
             n9.example.com\nn10.example.com\nn11.example.com\nn12.example.com\n",
        );
        assert!(list.blocked.contains("ads.example.com"));
        assert_eq!(list.blocked.len(), 13);
        assert_eq!(list.skipped_lines, 10);
    }

    #[test]
    fn skips_a_line_that_is_not_text() {
        let mut text = b"ads.example.com\n".to_vec();
        text.extend_from_slice(&[0xFF, 0xFE, b'\n']);
        text.extend_from_slice(b"tracker.example.net\n");
        let list = parse(&text).unwrap();
        assert_eq!(blocked(&list), ["ads.example.com", "tracker.example.net"]);
        assert_eq!(list.skipped_lines, 1);
    }

    #[test]
    fn counts_a_name_once() {
        let list = parsed("ads.example.com\n0.0.0.0 ads.example.com\n||ads.example.com^\n");
        assert_eq!(list.blocked.len(), 1);
    }

    #[test]
    fn blocks_the_host_of_a_hosts_line_and_not_the_names_below_it() {
        let list = parsed(
            "0.0.0.0 ads.example.com\n\
             tracker.example.net\n\
             *.cdn.example.org\n\
             ||metrics.example.io^\n",
        );

        assert!(list.blocked.covers("ads.example.com"));
        assert!(
            !list.blocked.covers("www.ads.example.com"),
            "a hosts file names one host"
        );
        assert!(list.blocked.covers("www.tracker.example.net"));
        assert!(list.blocked.covers("img.cdn.example.org"));
        assert!(list.blocked.covers("a.b.metrics.example.io"));
    }

    #[test]
    fn skips_a_name_that_a_whole_country_or_company_shares() {
        let list = parsed(
            "co.uk\n\
             ||com.au^\n\
             *.co.jp\n\
             0.0.0.0 ads.example.co.uk\n\
             ads.example.com\n\
             ||tracker.example.net^\n\
             metrics.example.org\n",
        );

        assert!(!list.blocked.covers("bbc.co.uk"));
        assert!(!list.blocked.covers("shop.com.au"));
        assert!(!list.blocked.covers("example.co.jp"));
        assert!(list.blocked.covers("ads.example.co.uk"));
        assert!(list.blocked.covers("ads.example.com"));
        assert_eq!(list.skipped_lines, 3);
    }

    #[test]
    fn gives_back_text_that_reads_as_the_same_list() {
        let list =
            parsed("0.0.0.0 ads.example.com\n||tracker.example.net^\n@@||cdn.example.net^\n");
        let text = list.to_text();
        assert_eq!(
            text,
            "tracker.example.net\n0.0.0.0 ads.example.com\n@@||cdn.example.net^\n"
        );
        assert_eq!(parsed(&text), list);
    }

    #[test]
    fn refuses_a_text_with_no_names() {
        for text in ["", "\n\n", "# only a comment\n", "127.0.0.1 localhost\n"] {
            assert_eq!(parse(text.as_bytes()), Err(ListError::NoNames), "{text:?}");
        }
    }

    #[test]
    fn refuses_a_page_that_is_not_a_list() {
        let page = "<!DOCTYPE html>\n<html>\n<head><title>404</title></head>\n<body>\nNot found\nexample.com\n</body>\n</html>\n";
        assert_eq!(parse(page.as_bytes()), Err(ListError::NotAList));
    }

    #[test]
    fn counts_lines_without_the_empty_end_after_the_last_newline() {
        let at_the_limit = format!("a.example\n{}", "\n".repeat(MAX_LIST_LINES - 1));
        assert_eq!(at_the_limit.lines().count(), MAX_LIST_LINES);
        assert!(parse(at_the_limit.as_bytes()).is_ok());

        let one_more = format!("a.example\n{}", "\n".repeat(MAX_LIST_LINES));
        assert_eq!(parse(one_more.as_bytes()), Err(ListError::TooManyLines));
    }

    #[test]
    fn counts_a_name_that_repeats_once() {
        let text = "ads.example.com\n".repeat(MAX_LIST_NAMES + 1);

        let list = parse(text.as_bytes()).unwrap();

        assert_eq!(list.blocked.len(), 1);
    }

    #[test]
    fn reads_the_first_line_after_a_byte_order_mark() {
        let list = parsed("\u{feff}ads.example.com\ntracker.example.net\n");

        assert!(list.blocked.covers("ads.example.com"));
        assert_eq!(list.skipped_lines, 0);
    }

    #[test]
    fn refuses_a_list_that_is_too_big_instead_of_cutting_it() {
        let too_long = vec![b'#'; MAX_LIST_BYTES + 1];
        assert_eq!(parse(&too_long), Err(ListError::TooBig));

        let too_many_lines = "\n".repeat(MAX_LIST_LINES + 1);
        assert_eq!(
            parse(too_many_lines.as_bytes()),
            Err(ListError::TooManyLines)
        );

        let names = (0..=MAX_LIST_NAMES)
            .map(|index| format!("n{index}.example\n"))
            .collect::<Vec<_>>()
            .concat();
        assert_eq!(parse(names.as_bytes()), Err(ListError::TooManyNames));
    }

    #[test]
    fn takes_a_list_of_the_biggest_size_that_is_allowed() {
        let names = (0..MAX_LIST_NAMES)
            .map(|index| format!("0.0.0.0 n{index}.tracker.example\n"))
            .collect::<Vec<_>>()
            .concat();
        let list = parse(names.as_bytes()).unwrap();
        assert_eq!(list.blocked.len(), MAX_LIST_NAMES);
        assert!(list.blocked.covers("n399999.tracker.example"));
        assert!(!list.blocked.covers("n400000.tracker.example"));
    }

    #[test]
    fn reads_a_trimmed_copy_of_the_real_lists() {
        let hosts = "# Title: StevenBlack/hosts\n127.0.0.1 localhost\n0.0.0.0 0.0.0.0\n\n# [Start]\n0.0.0.0 ad.example\n0.0.0.0 ads.example.org\n";
        assert_eq!(blocked(&parsed(hosts)), ["ad.example", "ads.example.org"]);
        let wildcard =
            "# Title: HaGeZi\n# Syntax: Domains\n#\ntelemetry.001-studio.com\nad.001zb.com\n";
        assert_eq!(
            blocked(&parsed(wildcard)),
            ["ad.001zb.com", "telemetry.001-studio.com"]
        );
        let adguard = "!\n! Title: AdGuard DNS filter\n||velvetrill.xyz^\n@@||ad.10010.com^\n||adsrvmedia.adk2.co^$important\n.bbelements.com^\n";
        let list = parsed(adguard);
        assert_eq!(blocked(&list), ["adsrvmedia.adk2.co", "velvetrill.xyz"]);
        assert_eq!(list.exceptions.iter().collect::<Vec<_>>(), ["ad.10010.com"]);
        assert_eq!(list.skipped_lines, 1);
    }

    #[test]
    fn has_a_catalog_of_known_lists_with_https_addresses() {
        assert!(!SOURCES.is_empty());
        for source in SOURCES {
            assert!(source.url.starts_with("https://"), "{}", source.id);
            assert!(source.homepage.starts_with("https://"), "{}", source.id);
            assert!(!source.title.is_empty() && !source.description.is_empty());
            assert!(!source.license.is_empty(), "{}", source.id);
            assert!(
                source
                    .id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{}",
                source.id
            );
        }
        let mut ids: Vec<&str> = SOURCES.iter().map(|source| source.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), SOURCES.len(), "an id is used twice");
        assert_eq!(source("hagezi-light").map(|s| s.license), Some("GPL-3.0"));
        assert!(source("my-own-list").is_none());
    }

    #[test]
    fn never_lets_a_list_block_the_address_it_comes_from() {
        for source in SOURCES {
            let host = source
                .url
                .strip_prefix("https://")
                .and_then(|rest| rest.split('/').next())
                .unwrap();
            assert!(is_never_blocked(host), "{host}");
        }
    }

    #[test]
    fn explains_every_refusal_in_plain_words() {
        for error in [
            ListError::TooBig,
            ListError::TooManyLines,
            ListError::TooManyNames,
            ListError::NoNames,
            ListError::NotAList,
        ] {
            let text = error.detail();
            assert!(text.len() < 120, "{text}");
            for word in ["threat", "attack", "dangerous", "malware"] {
                assert!(!text.to_lowercase().contains(word), "{text}");
            }
            assert!(!error.to_string().is_empty());
        }
    }
}
