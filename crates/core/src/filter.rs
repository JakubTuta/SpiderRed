//! The filter that answers "no" to a blocked website name (ADR-032).
//!
//! Everything here is pure. The Blocker of the server builds a [`DnsFilter`] from the rules and
//! the block lists and hands it to the name server, which asks [`DnsFilter::judge`] for each
//! lookup. A lookup costs a few binary searches in memory and never waits for anything.

use std::borrow::Cow;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::api::{Rule, RuleAction, RuleMode, RuleSubject};
use crate::control::protection::is_never_blocked;
use crate::control::timing::is_active;
use crate::model::{DeviceId, RuleId};

/// The most names one [`NameSet`] holds. A block list is refused long before this (ADR-033).
pub(crate) const MAX_SET_NAMES: usize = 1_000_000;

/// The longest name there is (RFC 1035) without the dot at the end.
const MAX_NAME_CHARS: usize = 253;

/// A set of names is too big to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a set of names holds at most {MAX_SET_NAMES} names")]
pub struct NameSetTooBig;

/// A set of website names. A name is either exact or a suffix: `example.com` as a suffix covers
/// itself and every name below it (`ads.example.com`), as an exact name it covers itself only.
/// Each kind is kept as one sorted block of text and a list of where each name ends. That is
/// about 25 bytes a name, and a lookup is a few binary searches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameSet {
    suffixes: Sorted,
    exact: Sorted,
    /// Every name is in the set, the way a device rule covers the whole internet (ADR-034).
    everything: bool,
}

/// Names in one sorted block of text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Sorted {
    text: String,
    ends: Vec<u32>,
}

/// A name as it is compared: no spaces, no dot at either end, lower case.
fn clean(raw: &str) -> Cow<'_, str> {
    let name = raw.trim().trim_matches('.');
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
    }
}

impl Sorted {
    /// Cleans, sorts and de-duplicates. A name that is empty or longer than 253 characters is
    /// left out. `room` is how many names may still be added in all.
    fn new<I, S>(names: I, room: usize) -> Result<Self, NameSetTooBig>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut all: Vec<String> = Vec::new();
        for raw in names {
            let name = clean(raw.as_ref());
            if name.is_empty() || name.len() > MAX_NAME_CHARS {
                continue;
            }
            if all.len() >= room {
                return Err(NameSetTooBig);
            }
            all.push(name.into_owned());
        }
        all.sort_unstable();
        all.dedup();
        let mut text = String::with_capacity(all.iter().map(String::len).sum());
        let mut ends = Vec::with_capacity(all.len());
        for name in &all {
            text.push_str(name);
            ends.push(u32::try_from(text.len()).map_err(|_| NameSetTooBig)?);
        }
        Ok(Self { text, ends })
    }

    fn len(&self) -> usize {
        self.ends.len()
    }

    fn approx_bytes(&self) -> usize {
        self.text.len() + self.ends.len() * std::mem::size_of::<u32>()
    }

    fn iter(&self) -> impl Iterator<Item = &str> {
        (0..self.ends.len()).filter_map(|index| self.name_at(index))
    }

    fn name_at(&self, index: usize) -> Option<&str> {
        let end = usize::try_from(*self.ends.get(index)?).ok()?;
        let start = match index.checked_sub(1) {
            Some(before) => usize::try_from(*self.ends.get(before)?).ok()?,
            None => 0,
        };
        self.text.get(start..end)
    }

    fn contains(&self, name: &str) -> bool {
        let (mut low, mut high) = (0, self.ends.len());
        while low < high {
            let middle = low + (high - low) / 2;
            let Some(probe) = self.name_at(middle) else {
                return false;
            };
            match probe.cmp(name) {
                std::cmp::Ordering::Equal => return true,
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
            }
        }
        false
    }

    /// Whether `name`, or a name above it, is in the block.
    fn covers(&self, name: &str) -> bool {
        let mut rest = name;
        loop {
            if self.contains(rest) {
                return true;
            }
            match rest.split_once('.') {
                Some((_, parent)) => rest = parent,
                None => return false,
            }
        }
    }
}

impl NameSet {
    /// Builds a set of suffixes: each name covers itself and every name below it. Names are
    /// cleaned up (lower case, no dot at the end), a name that is empty or longer than 253
    /// characters is left out and a name that is there twice counts once.
    pub fn new<I, S>(names: I) -> Result<Self, NameSetTooBig>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Self::with_exact(names, std::iter::empty::<&str>())
    }

    /// A set from the lines of a bundled data file: one name a line, with `#` comment lines and
    /// empty lines left out.
    pub(crate) fn from_data(data: &str) -> Self {
        Self::new(
            data.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#')),
        )
        .unwrap_or_default()
    }

    /// Builds a set of suffixes and exact names. An exact name covers itself only: that is what
    /// a line of a hosts file means.
    pub(crate) fn with_exact<I, S, J, T>(suffixes: I, exact: J) -> Result<Self, NameSetTooBig>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
        J: IntoIterator<Item = T>,
        T: AsRef<str>,
    {
        let suffixes = Sorted::new(suffixes, MAX_SET_NAMES)?;
        // An exact name under a suffix of the set adds nothing, so it is not kept.
        let exact = exact
            .into_iter()
            .filter(|name| !suffixes.covers(&clean(name.as_ref())));
        let exact = Sorted::new(exact, MAX_SET_NAMES.saturating_sub(suffixes.len()))?;
        Ok(Self {
            suffixes,
            exact,
            everything: false,
        })
    }

    /// A set that covers every name. A rule that blocks a whole device uses it.
    pub fn everything() -> Self {
        Self {
            everything: true,
            ..Self::default()
        }
    }

    /// How many names the set holds.
    pub fn len(&self) -> usize {
        self.suffixes.len() + self.exact.len()
    }

    /// Whether the set holds no name and covers nothing.
    pub fn is_empty(&self) -> bool {
        !self.everything && self.len() == 0
    }

    /// About how many bytes of memory the set takes.
    pub(crate) fn approx_bytes(&self) -> usize {
        self.suffixes.approx_bytes() + self.exact.approx_bytes()
    }

    /// The names, sorted.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        let mut all: Vec<&str> = self.suffixes.iter().chain(self.exact.iter()).collect();
        all.sort_unstable();
        all.into_iter()
    }

    /// The names that cover the names below them too, sorted.
    pub(crate) fn suffix_names(&self) -> impl Iterator<Item = &str> {
        self.suffixes.iter()
    }

    /// The names that cover themselves only, sorted.
    pub(crate) fn exact_names(&self) -> impl Iterator<Item = &str> {
        self.exact.iter()
    }

    /// Whether `name` itself is in the set, as a suffix or as an exact name.
    pub fn contains(&self, name: &str) -> bool {
        let name = clean(name);
        self.suffixes.contains(&name) || self.exact.contains(&name)
    }

    /// Whether the set covers `name`: it is an exact name, or it or a name above it is a suffix.
    pub fn covers(&self, name: &str) -> bool {
        self.covers_clean(&clean(name))
    }

    fn covers_clean(&self, name: &str) -> bool {
        self.everything || self.exact.contains(name) || self.suffixes.covers(name)
    }
}

/// A rule about websites or about a whole device, ready to be asked (ADR-032, ADR-034).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameRule {
    /// The rule it comes from, to count what it did.
    pub id: RuleId,
    /// The device it is for, or `None` for the whole home.
    pub device: Option<DeviceId>,
    /// The rule lets names through. Otherwise it blocks them.
    pub allow: bool,
    /// The rule only counts what it would have done.
    pub watch_only: bool,
    /// The names it covers.
    pub names: NameSet,
}

/// A block list, ready to be asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameList {
    /// The list's id, to count what it did.
    pub id: Arc<str>,
    /// The list only counts what it would have done.
    pub watch_only: bool,
    /// The names the list blocks.
    pub blocked: Arc<NameSet>,
    /// The names the list lets through even if another line of it blocks them. They free a name
    /// from this list and from nothing else.
    pub exceptions: Arc<NameSet>,
}

/// What stopped a lookup, or would have.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Hit {
    /// One of the rules.
    Rule(RuleId),
    /// One of the block lists.
    List(Arc<str>),
}

/// What to do with one lookup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// What blocks it. `None` when the lookup goes on to the name server as usual.
    pub block: Option<Hit>,
    /// The rules and lists that only watch and that would have blocked it. Empty when the lookup
    /// is blocked anyway: the watched rule would have changed nothing.
    pub would_block: Vec<Hit>,
}

impl Verdict {
    /// Whether the lookup is answered with "no".
    pub fn is_blocked(&self) -> bool {
        self.block.is_some()
    }
}

/// The rules and lists that decide what happens to a lookup, at one moment. The Blocker builds a
/// new one when something changes and swaps it in whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DnsFilter {
    clients: HashMap<IpAddr, DeviceId>,
    rules: Vec<NameRule>,
    lists: Vec<NameList>,
}

impl DnsFilter {
    /// A filter from rules, lists and the table that says which device an address belongs to.
    pub fn new(
        clients: HashMap<IpAddr, DeviceId>,
        rules: Vec<NameRule>,
        lists: Vec<NameList>,
    ) -> Self {
        Self {
            clients,
            rules,
            lists,
        }
    }

    /// Whether the filter has nothing to ask. Every lookup then goes on.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.lists.is_empty()
    }

    /// The rules in the filter.
    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    /// What to do with a lookup of `name` that `client` sent. See [`DnsFilter::decide`] for the
    /// order the rules are read in.
    pub fn judge(&self, client: IpAddr, name: &str) -> Verdict {
        if self.is_empty() {
            return Verdict::default();
        }
        self.decide(self.device_of(client), name).verdict
    }

    /// The device that an address belongs to, if the filter knows it.
    pub fn device_of(&self, client: IpAddr) -> Option<DeviceId> {
        self.clients.get(&client.to_canonical()).copied()
    }

    /// Whether a block list that is switched on holds `name`, so that SpiderRed can call it ads
    /// or tracking (ADR-046). Rules do not count, and neither does a name that is never blocked.
    pub fn is_listed(&self, name: &str) -> bool {
        let name = clean(name);
        !is_never_blocked(&name)
            && self.lists.iter().any(|list| {
                list.blocked.covers_clean(&name) && !list.exceptions.covers_clean(&name)
            })
    }

    /// What to do with a lookup of `name` from `device`, and why. In this order, the first line
    /// that matches decides: an allow rule for the device or the whole home lets it go on; a
    /// block rule for the device, then one for the whole home, blocks it; a block list blocks it
    /// unless the list lets it through; anything else goes on. A name that is never blocked goes
    /// on whatever the lines before said.
    pub fn decide(&self, device: Option<DeviceId>, name: &str) -> Decision {
        let name = clean(name);
        let applies = |rule: &NameRule| rule.device.is_none() || rule.device == device;
        let matches = |rule: &&NameRule| applies(rule) && rule.names.covers_clean(&name);

        if let Some(rule) = self
            .rules
            .iter()
            .filter(|rule| rule.allow)
            .find(|rule| matches(rule))
        {
            return Decision {
                allowed_by: Some(rule.id),
                ..Decision::default()
            };
        }

        let mut verdict = Verdict::default();
        let mut record = |watch_only: bool, hit: Hit| {
            if watch_only {
                verdict.would_block.push(hit);
            } else if verdict.block.is_none() {
                verdict.block = Some(hit);
            }
        };
        // A rule for one device is more specific than a rule for the whole home, so it is the
        // one that gets the credit.
        for for_one_device in [true, false] {
            for rule in self
                .rules
                .iter()
                .filter(|rule| !rule.allow && rule.device.is_some() == for_one_device)
                .filter(matches)
            {
                record(rule.watch_only, Hit::Rule(rule.id));
            }
        }
        for list in &self.lists {
            if list.blocked.covers_clean(&name) && !list.exceptions.covers_clean(&name) {
                record(list.watch_only, Hit::List(Arc::clone(&list.id)));
            }
        }

        if verdict.block.is_some() {
            verdict.would_block.clear();
        }
        let hit = verdict
            .block
            .clone()
            .or_else(|| verdict.would_block.first().cloned());
        match hit {
            Some(hit) if is_never_blocked(&name) => Decision {
                spared: Some(hit),
                ..Decision::default()
            },
            _ => Decision {
                verdict,
                ..Decision::default()
            },
        }
    }

    /// What to do with an answer for `name` whose alias records (CNAME) lead to `targets`. A
    /// site can hide an ad server behind a name of its own, so a target that is blocked blocks
    /// the answer. An allow rule for `name` itself ends the check: the person said it is fine.
    pub fn judge_aliases(&self, client: IpAddr, name: &str, targets: &[String]) -> Verdict {
        if self.is_empty() || targets.is_empty() {
            return Verdict::default();
        }
        let device = self.device_of(client);
        if self.decide(device, name).allowed_by.is_some() {
            return Verdict::default();
        }
        let mut watched: Vec<Hit> = Vec::new();
        for target in targets {
            let verdict = self.decide(device, target).verdict;
            if verdict.is_blocked() {
                return verdict;
            }
            for hit in verdict.would_block {
                if !watched.contains(&hit) {
                    watched.push(hit);
                }
            }
        }
        Verdict {
            block: None,
            would_block: watched,
        }
    }

    /// Whether the filter should answer the canary name `name` for `client` (see
    /// [`is_canary_name`]): something that acts, not only watches, applies to the device. Then
    /// a program that offers encrypted lookups is told to keep them off on this network.
    pub fn answers_canary(&self, client: IpAddr, name: &str) -> bool {
        if self.is_empty() || !is_canary_name(name) {
            return false;
        }
        let device = self.device_of(client);
        self.lists.iter().any(|list| !list.watch_only)
            || self.rules.iter().any(|rule| {
                !rule.allow && !rule.watch_only && (rule.device.is_none() || rule.device == device)
            })
    }
}

/// What the filter decided about one lookup, and what else mattered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decision {
    /// What to do with the lookup.
    pub verdict: Verdict,
    /// The allow rule that let the name through. The verdict is empty then.
    pub allowed_by: Option<RuleId>,
    /// What would have stopped the lookup, if SpiderRed did not keep the name working (see
    /// [`is_never_blocked`]). The verdict is empty then.
    pub spared: Option<Hit>,
}

/// Names that programs ask for to learn whether a network wants them to keep their lookups
/// private (RFC 8484 section 8.2 and the browsers' own pages): Firefox turns its encrypted
/// lookups off when `use-application-dns.net` does not exist, and Apple's Private Relay does the
/// same for `mask.icloud.com` and `mask-h2.icloud.com`.
const CANARY_NAMES: [&str; 3] = [
    "use-application-dns.net",
    "mask.icloud.com",
    "mask-h2.icloud.com",
];

/// Whether `name` is one of the [`CANARY_NAMES`], ignoring case and a dot at the end.
pub fn is_canary_name(name: &str) -> bool {
    let name = name.trim_end_matches('.');
    CANARY_NAMES
        .iter()
        .any(|canary| name.eq_ignore_ascii_case(canary))
}

/// The rules about websites and about whole devices that apply at `now`, ready to be asked. A
/// rule that is off, whose timing says no or that is an allow rule that only watches (it would
/// count nothing) is left out. Pausing is not handled here: when blocking is paused the caller
/// builds no filter.
pub fn name_rules(rules: &[Rule], now: Timestamp, zone: &TimeZone) -> Vec<NameRule> {
    rules
        .iter()
        .filter_map(|rule| {
            let (device, names) = match &rule.subject {
                RuleSubject::Websites { names, device_id } => {
                    (device_id.map(DeviceId), NameSet::new(names).ok()?)
                }
                RuleSubject::Device { device_id } => {
                    (Some(DeviceId(*device_id)), NameSet::everything())
                }
                RuleSubject::Program { .. } => return None,
            };
            let allow = rule.action == RuleAction::Allow;
            let watch_only = rule.mode == RuleMode::WatchOnly;
            if !rule.enabled || (allow && watch_only) || !is_active(&rule.timing, now, zone) {
                return None;
            }
            Some(NameRule {
                id: RuleId(rule.id),
                device,
                allow,
                watch_only,
                names,
            })
        })
        .collect()
}

/// How many lookups one rule or list stopped, and how many it would have stopped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HitCount {
    /// Lookups it blocked.
    pub blocked: u64,
    /// Lookups it would have blocked, because it only watches.
    pub would_block: u64,
}

/// Counts what the rules and the lists did, until it is taken away to be written down. It holds
/// one number pair for each rule and list, never a name or a device.
#[derive(Debug, Clone, Default)]
pub struct HitTally {
    counts: HashMap<Hit, HitCount>,
}

impl HitTally {
    /// Counts one verdict.
    pub fn record(&mut self, verdict: &Verdict) {
        if let Some(hit) = &verdict.block {
            let count = self.counts.entry(hit.clone()).or_default();
            count.blocked = count.blocked.saturating_add(1);
        }
        for hit in &verdict.would_block {
            let count = self.counts.entry(hit.clone()).or_default();
            count.would_block = count.would_block.saturating_add(1);
        }
    }

    /// Whether nothing was counted since the last [`take`](Self::take).
    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }

    /// Hands over what was counted and starts again from zero.
    pub fn take(&mut self) -> Vec<(Hit, HitCount)> {
        self.counts.drain().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::RuleTiming;

    fn set(names: &[&str]) -> NameSet {
        NameSet::new(names).unwrap()
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn rule(
        id: i64,
        names: &[&str],
        device: Option<i64>,
        allow: bool,
        watch_only: bool,
    ) -> NameRule {
        NameRule {
            id: RuleId(id),
            device: device.map(DeviceId),
            allow,
            watch_only,
            names: set(names),
        }
    }

    fn list(id: &str, blocked: &[&str], exceptions: &[&str], watch_only: bool) -> NameList {
        NameList {
            id: Arc::from(id),
            watch_only,
            blocked: Arc::new(set(blocked)),
            exceptions: Arc::new(set(exceptions)),
        }
    }

    /// Two devices: 10 is the phone at .20, 11 the TV at .21.
    fn clients() -> HashMap<IpAddr, DeviceId> {
        HashMap::from([
            (ip("192.168.1.20"), DeviceId(10)),
            (ip("192.168.1.21"), DeviceId(11)),
        ])
    }

    const PHONE: &str = "192.168.1.20";
    const TV: &str = "192.168.1.21";
    const STRANGER: &str = "192.168.1.99";

    #[test]
    fn covers_a_name_and_everything_below_it_but_not_a_longer_label() {
        let names = set(&["example.com", "ads.tracker.net"]);
        assert!(names.covers("example.com"));
        assert!(names.covers("www.example.com"));
        assert!(names.covers("a.b.c.example.com"));
        assert!(names.covers("ads.tracker.net"));
        assert!(!names.covers("tracker.net"), "the parent is not covered");
        assert!(!names.covers("notexample.com"));
        assert!(!names.covers("example.com.evil.org"));
        assert!(!names.covers("com"));
        assert!(!names.covers(""));
    }

    #[test]
    fn compares_names_without_regard_to_case_or_the_dot_at_the_end() {
        let names = set(&["Example.COM.", " tracker.net "]);
        assert_eq!(names.len(), 2);
        assert!(names.contains("example.com"));
        assert!(names.covers("WWW.EXAMPLE.COM."));
        assert!(names.covers("tracker.net"));
    }

    #[test]
    fn counts_a_name_once_and_leaves_out_what_is_not_a_name() {
        let long = "a".repeat(254);
        let names = NameSet::new(["x.com", "X.com", "", ".", "  ", long.as_str()]).unwrap();
        assert_eq!(names.len(), 1);
        assert!(!names.is_empty());
        assert!(NameSet::default().is_empty());
        assert!(!NameSet::default().covers("x.com"));
    }

    #[test]
    fn finds_every_name_of_a_large_set_in_little_memory() {
        let count = 400_000_u32;
        let names = NameSet::new(
            (0..count).map(|index| format!("host{index}.tracker{}.example", index % 997)),
        )
        .unwrap();
        assert_eq!(usize::try_from(count).unwrap(), names.len());
        assert!(
            names.approx_bytes() < 16 * 1024 * 1024,
            "{}",
            names.approx_bytes()
        );
        for index in [0, 1, 999, 123_456, count - 1] {
            let name = format!("host{index}.tracker{}.example", index % 997);
            assert!(names.contains(&name), "{name}");
            assert!(names.covers(&format!("www.{name}")), "{name}");
        }
        assert!(!names.covers("host0.tracker1.example"));
        assert!(!names.covers("host400000.tracker0.example"));
        assert!(!names.covers("example"));
    }

    #[test]
    fn covers_an_exact_name_and_not_the_names_below_it() {
        let names = NameSet::with_exact(["tracker.net"], ["ads.example.com"]).unwrap();

        assert!(names.covers("ads.example.com"));
        assert!(names.covers("ADS.example.com."));
        assert!(
            !names.covers("www.ads.example.com"),
            "a hosts line names one host"
        );
        assert!(!names.covers("example.com"));
        assert!(names.covers("a.b.tracker.net"), "a suffix covers below");
        assert!(names.contains("ads.example.com"));
        assert_eq!(names.len(), 2);
        assert_eq!(
            names.iter().collect::<Vec<_>>(),
            ["ads.example.com", "tracker.net"]
        );
    }

    #[test]
    fn leaves_out_an_exact_name_that_a_suffix_covers_already() {
        let names = NameSet::with_exact(
            "example.com".split(' '),
            ["example.com", "www.example.com", "other.org"],
        )
        .unwrap();

        assert_eq!(names.len(), 2);
        assert_eq!(names.suffix_names().collect::<Vec<_>>(), ["example.com"]);
        assert_eq!(names.exact_names().collect::<Vec<_>>(), ["other.org"]);
    }

    #[test]
    fn counts_both_kinds_towards_the_limit() {
        let suffixes = (0..MAX_SET_NAMES).map(|index| format!("n{index}.example"));
        assert_eq!(
            NameSet::with_exact(suffixes, ["one-more.example"]),
            Err(NameSetTooBig)
        );
    }

    #[test]
    fn lists_its_names_in_order() {
        let names = set(&["b.example", "A.example", "c.example", "b.example"]);
        assert_eq!(
            names.iter().collect::<Vec<_>>(),
            ["a.example", "b.example", "c.example"]
        );
        assert_eq!(NameSet::default().iter().count(), 0);
    }

    #[test]
    fn refuses_a_set_that_is_too_big() {
        let names = (0..=MAX_SET_NAMES).map(|index| format!("n{index}.example"));
        assert_eq!(NameSet::new(names), Err(NameSetTooBig));
    }

    #[test]
    fn lets_everything_through_when_it_has_nothing_to_ask() {
        let filter = DnsFilter::default();
        assert!(filter.is_empty());
        assert_eq!(
            filter.judge(ip(PHONE), "ads.example.com"),
            Verdict::default()
        );
    }

    #[test]
    fn blocks_a_name_for_the_whole_home_and_for_a_stranger() {
        let filter = DnsFilter::new(
            clients(),
            vec![rule(1, &["ads.example.com"], None, false, false)],
            vec![],
        );
        for client in [PHONE, TV, STRANGER] {
            let verdict = filter.judge(ip(client), "tracker.ads.example.com");
            assert_eq!(verdict.block, Some(Hit::Rule(RuleId(1))), "{client}");
            assert!(verdict.would_block.is_empty());
        }
        assert!(!filter.judge(ip(PHONE), "example.com").is_blocked());
    }

    #[test]
    fn blocks_a_name_for_one_device_only() {
        let filter = DnsFilter::new(
            clients(),
            vec![rule(2, &["video.example"], Some(11), false, false)],
            vec![],
        );
        assert!(filter.judge(ip(TV), "video.example").is_blocked());
        assert!(!filter.judge(ip(PHONE), "video.example").is_blocked());
        assert!(!filter.judge(ip(STRANGER), "video.example").is_blocked());
    }

    #[test]
    fn knows_a_device_by_its_address_in_any_spelling() {
        let filter = DnsFilter::new(
            clients(),
            vec![rule(2, &["video.example"], Some(11), false, false)],
            vec![],
        );
        // An IPv4 address that came in on an IPv6 socket is the same device.
        assert!(
            filter
                .judge(ip("::ffff:192.168.1.21"), "video.example")
                .is_blocked()
        );
    }

    #[test]
    fn credits_the_rule_for_the_device_before_the_rule_for_the_home() {
        let filter = DnsFilter::new(
            clients(),
            vec![
                rule(1, &["video.example"], None, false, false),
                rule(2, &["video.example"], Some(11), false, false),
            ],
            vec![],
        );
        assert_eq!(
            filter.judge(ip(TV), "video.example").block,
            Some(Hit::Rule(RuleId(2)))
        );
        assert_eq!(
            filter.judge(ip(PHONE), "video.example").block,
            Some(Hit::Rule(RuleId(1)))
        );
    }

    #[test]
    fn lets_an_allow_rule_win_over_a_block_rule_and_a_list() {
        let filter = DnsFilter::new(
            clients(),
            vec![
                rule(1, &["example.com"], None, false, false),
                rule(2, &["shop.example.com"], None, true, false),
                rule(3, &["video.example.com"], Some(10), true, false),
            ],
            vec![list("ads", &["example.com"], &[], false)],
        );
        assert!(filter.judge(ip(PHONE), "example.com").is_blocked());
        assert!(!filter.judge(ip(PHONE), "www.shop.example.com").is_blocked());
        assert!(!filter.judge(ip(TV), "www.shop.example.com").is_blocked());
        // An allow rule for the phone does not free the TV.
        assert!(!filter.judge(ip(PHONE), "video.example.com").is_blocked());
        assert!(filter.judge(ip(TV), "video.example.com").is_blocked());
    }

    #[test]
    fn blocks_with_a_list_unless_the_list_has_an_exception() {
        let filter = DnsFilter::new(
            clients(),
            vec![],
            vec![list(
                "ads",
                &["tracker.example", "cdn.example"],
                &["cdn.example"],
                false,
            )],
        );
        assert_eq!(
            filter.judge(ip(PHONE), "x.tracker.example").block,
            Some(Hit::List(Arc::from("ads")))
        );
        assert!(!filter.judge(ip(PHONE), "cdn.example").is_blocked());
    }

    #[test]
    fn keeps_the_exception_of_one_list_from_freeing_a_name_another_rule_blocks() {
        let filter = DnsFilter::new(
            clients(),
            vec![rule(1, &["cdn.example"], None, false, false)],
            vec![list("ads", &["cdn.example"], &["cdn.example"], false)],
        );
        assert_eq!(
            filter.judge(ip(PHONE), "cdn.example").block,
            Some(Hit::Rule(RuleId(1)))
        );
    }

    #[test]
    fn says_a_name_is_listed_when_a_list_holds_it_and_lets_no_exception_through() {
        let filter = DnsFilter::new(
            clients(),
            vec![rule(1, &["rule-only.example"], None, false, false)],
            vec![
                list(
                    "ads",
                    &["tracker.example"],
                    &["fine.tracker.example"],
                    false,
                ),
                list(
                    "watched",
                    &["only-watched.example", "github.com"],
                    &[],
                    true,
                ),
            ],
        );
        assert!(filter.is_listed("tracker.example"));
        assert!(filter.is_listed("A.Tracker.example."));
        assert!(
            filter.is_listed("only-watched.example"),
            "a list that only watches still counts"
        );
        assert!(
            !filter.is_listed("fine.tracker.example"),
            "the list lets it through"
        );
        assert!(!filter.is_listed("rule-only.example"), "rules do not count");
        assert!(
            !filter.is_listed("api.github.com"),
            "never blocked, so never called ads"
        );
        assert!(!filter.is_listed("example.org"));
        assert!(!DnsFilter::default().is_listed("tracker.example"));
    }

    #[test]
    fn never_blocks_a_name_that_windows_and_spiderred_need() {
        let filter = DnsFilter::new(
            clients(),
            vec![rule(1, &["github.com"], None, false, false)],
            vec![list(
                "ads",
                &["microsoft.com", "windowsupdate.com", "printer"],
                &[],
                false,
            )],
        );
        for name in [
            "github.com",
            "api.github.com",
            "download.windowsupdate.com",
            "printer",
        ] {
            assert_eq!(filter.judge(ip(PHONE), name), Verdict::default(), "{name}");
        }
        // The same list still blocks what is not on the never list.
        assert!(filter.judge(ip(PHONE), "www.microsoft.com").is_blocked());
    }

    #[test]
    fn counts_what_a_watched_rule_would_have_blocked_and_blocks_nothing() {
        let filter = DnsFilter::new(
            clients(),
            vec![rule(5, &["video.example"], None, false, true)],
            vec![list("ads", &["tracker.example"], &[], true)],
        );
        let verdict = filter.judge(ip(PHONE), "video.example");
        assert_eq!(verdict.block, None);
        assert_eq!(verdict.would_block, vec![Hit::Rule(RuleId(5))]);
        let verdict = filter.judge(ip(PHONE), "tracker.example");
        assert_eq!(verdict.block, None);
        assert_eq!(verdict.would_block, vec![Hit::List(Arc::from("ads"))]);
    }

    #[test]
    fn counts_nothing_for_a_watched_rule_when_another_rule_blocks_the_lookup() {
        let filter = DnsFilter::new(
            clients(),
            vec![
                rule(1, &["video.example"], None, false, false),
                rule(2, &["video.example"], Some(10), false, true),
            ],
            vec![],
        );
        let verdict = filter.judge(ip(PHONE), "video.example");
        assert_eq!(verdict.block, Some(Hit::Rule(RuleId(1))));
        assert!(verdict.would_block.is_empty());
    }

    #[test]
    fn counts_every_watched_rule_that_matches_when_nothing_blocks() {
        let filter = DnsFilter::new(
            clients(),
            vec![
                rule(1, &["video.example"], None, false, true),
                rule(2, &["video.example"], Some(10), false, true),
            ],
            vec![],
        );
        let verdict = filter.judge(ip(PHONE), "video.example");
        assert_eq!(verdict.block, None);
        assert_eq!(
            verdict.would_block,
            vec![Hit::Rule(RuleId(2)), Hit::Rule(RuleId(1))]
        );
    }

    #[test]
    fn counts_hits_per_rule_and_list_and_starts_again_when_taken() {
        let mut tally = HitTally::default();
        assert!(tally.is_empty());
        let blocked = Verdict {
            block: Some(Hit::Rule(RuleId(1))),
            would_block: vec![],
        };
        let watched = Verdict {
            block: None,
            would_block: vec![Hit::Rule(RuleId(1)), Hit::List(Arc::from("ads"))],
        };
        tally.record(&blocked);
        tally.record(&blocked);
        tally.record(&watched);
        tally.record(&Verdict::default());
        let mut taken = tally.take();
        taken.sort_by_key(|(hit, _)| format!("{hit:?}"));
        assert_eq!(
            taken,
            vec![
                (
                    Hit::List(Arc::from("ads")),
                    HitCount {
                        blocked: 0,
                        would_block: 1
                    }
                ),
                (
                    Hit::Rule(RuleId(1)),
                    HitCount {
                        blocked: 2,
                        would_block: 1
                    }
                ),
            ]
        );
        assert!(tally.is_empty());
        assert!(tally.take().is_empty());
    }

    fn website_rule(
        id: i64,
        names: &[&str],
        action: RuleAction,
        mode: RuleMode,
        timing: RuleTiming,
    ) -> Rule {
        Rule {
            id,
            subject: RuleSubject::Websites {
                names: names.iter().map(|name| (*name).to_owned()).collect(),
                device_id: Some(10),
            },
            action,
            mode,
            timing,
            enabled: true,
            in_effect: true,
            created_at: now(),
            blocked_lookups: 0,
            would_block_lookups: 0,
        }
    }

    fn now() -> Timestamp {
        "2026-12-03T10:00:00Z".parse().unwrap()
    }

    #[test]
    fn builds_the_rules_that_apply_now_and_leaves_out_the_others() {
        let mut off = website_rule(
            2,
            &["b.example"],
            RuleAction::Block,
            RuleMode::Enforce,
            RuleTiming::Always,
        );
        off.enabled = false;
        let rules = [
            website_rule(
                1,
                &["a.example"],
                RuleAction::Block,
                RuleMode::Enforce,
                RuleTiming::Always,
            ),
            off,
            website_rule(
                3,
                &["c.example"],
                RuleAction::Block,
                RuleMode::Enforce,
                RuleTiming::Until { until: now() },
            ),
            website_rule(
                4,
                &["d.example"],
                RuleAction::Allow,
                RuleMode::WatchOnly,
                RuleTiming::Always,
            ),
            website_rule(
                5,
                &["e.example"],
                RuleAction::Allow,
                RuleMode::Enforce,
                RuleTiming::Always,
            ),
            website_rule(
                6,
                &["f.example"],
                RuleAction::Block,
                RuleMode::WatchOnly,
                RuleTiming::Always,
            ),
            Rule {
                subject: RuleSubject::Program {
                    program: "chrome".to_owned(),
                },
                ..website_rule(
                    7,
                    &[],
                    RuleAction::Block,
                    RuleMode::Enforce,
                    RuleTiming::Always,
                )
            },
        ];
        let built = name_rules(&rules, now(), &TimeZone::UTC);
        let ids: Vec<i64> = built.iter().map(|rule| rule.id.0).collect();
        assert_eq!(ids, vec![1, 5, 6]);
        let first = built.first().unwrap();
        assert_eq!(first.device, Some(DeviceId(10)));
        assert!(!first.allow && !first.watch_only);
        assert!(first.names.covers("www.a.example"));
        assert!(built.iter().any(|rule| rule.allow));
        assert!(built.iter().any(|rule| rule.watch_only));
    }

    fn device_rule(id: i64, device: i64, mode: RuleMode) -> Rule {
        Rule {
            subject: RuleSubject::Device { device_id: device },
            ..website_rule(id, &[], RuleAction::Block, mode, RuleTiming::Always)
        }
    }

    fn client(last: u8) -> IpAddr {
        IpAddr::from([192, 168, 1, last])
    }

    fn filter_with(rules: &[Rule]) -> DnsFilter {
        let clients = HashMap::from([(client(20), DeviceId(10)), (client(21), DeviceId(11))]);
        DnsFilter::new(
            clients,
            name_rules(rules, now(), &TimeZone::UTC),
            Vec::new(),
        )
    }

    #[test]
    fn a_device_rule_blocks_every_name_for_that_device_only() {
        let filter = filter_with(&[device_rule(1, 10, RuleMode::Enforce)]);
        let blocked = filter.judge(client(20), "www.anything.example");
        assert_eq!(blocked.block, Some(Hit::Rule(RuleId(1))));
        assert!(
            filter
                .judge(client(21), "www.anything.example")
                .block
                .is_none()
        );
        // An address nobody knows is no device, so it is not blocked.
        assert!(
            filter
                .judge(client(99), "www.anything.example")
                .block
                .is_none()
        );
    }

    #[test]
    fn a_device_rule_leaves_the_names_that_must_work() {
        let filter = filter_with(&[device_rule(1, 10, RuleMode::Enforce)]);
        for name in ["time.windows.com", "ctldl.windowsupdate.com"] {
            assert!(
                filter.judge(client(20), name).block.is_none(),
                "{name} must pass"
            );
        }
    }

    #[test]
    fn an_allow_rule_lets_a_name_through_a_device_rule() {
        let allow = Rule {
            action: RuleAction::Allow,
            ..website_rule(
                2,
                &["school.example"],
                RuleAction::Allow,
                RuleMode::Enforce,
                RuleTiming::Always,
            )
        };
        let filter = filter_with(&[device_rule(1, 10, RuleMode::Enforce), allow]);
        assert!(
            filter
                .judge(client(20), "www.school.example")
                .block
                .is_none()
        );
        assert!(filter.judge(client(20), "game.example").is_blocked());
    }

    #[test]
    fn a_device_rule_that_only_watches_counts_and_blocks_nothing() {
        let filter = filter_with(&[device_rule(1, 10, RuleMode::WatchOnly)]);
        let verdict = filter.judge(client(20), "game.example");
        assert!(verdict.block.is_none());
        assert_eq!(verdict.would_block, vec![Hit::Rule(RuleId(1))]);
    }

    #[test]
    fn a_device_rule_gets_the_credit_before_a_wider_rule() {
        let home = Rule {
            subject: RuleSubject::Websites {
                names: vec!["game.example".to_owned()],
                device_id: None,
            },
            ..website_rule(
                2,
                &[],
                RuleAction::Block,
                RuleMode::Enforce,
                RuleTiming::Always,
            )
        };
        let filter = filter_with(&[home, device_rule(1, 10, RuleMode::Enforce)]);
        assert_eq!(
            filter.judge(client(20), "game.example").block,
            Some(Hit::Rule(RuleId(1)))
        );
    }

    #[test]
    fn says_which_rule_or_list_stopped_a_name_and_which_rule_freed_it() {
        let filter = DnsFilter::new(
            clients(),
            vec![
                rule(1, &["shop.example"], None, false, false),
                rule(2, &["shop.example"], Some(11), true, false),
                rule(3, &["video.example"], None, false, true),
            ],
            vec![list("ads", &["tracker.example"], &[], false)],
        );
        let phone = Some(DeviceId(10));
        let tv = Some(DeviceId(11));
        assert_eq!(
            filter.decide(phone, "shop.example").verdict.block,
            Some(Hit::Rule(RuleId(1)))
        );
        let freed = filter.decide(tv, "shop.example");
        assert_eq!(freed.allowed_by, Some(RuleId(2)));
        assert_eq!(freed.verdict, Verdict::default());
        assert_eq!(
            filter.decide(None, "tracker.example").verdict.block,
            Some(Hit::List(Arc::from("ads")))
        );
        let watched = filter.decide(None, "video.example");
        assert_eq!(watched.verdict.would_block, vec![Hit::Rule(RuleId(3))]);
        assert_eq!(filter.decide(None, "plain.example"), Decision::default());
    }

    #[test]
    fn says_what_a_never_blocked_name_would_have_met() {
        let filter = DnsFilter::new(
            clients(),
            vec![],
            vec![list("ads", &["github.com", "tracker.example"], &[], false)],
        );
        let spared = filter.decide(None, "api.github.com");
        assert_eq!(spared.verdict, Verdict::default());
        assert_eq!(spared.spared, Some(Hit::List(Arc::from("ads"))));
        assert_eq!(filter.decide(None, "plain.example").spared, None);
    }

    #[test]
    fn blocks_an_answer_whose_alias_leads_to_a_blocked_name() {
        let filter = DnsFilter::new(
            clients(),
            vec![rule(2, &["ok.example"], None, true, false)],
            vec![list("ads", &["tracker.example"], &[], false)],
        );
        let leads_to = |name: &str, targets: &[&str]| {
            let targets: Vec<String> = targets.iter().map(|t| (*t).to_owned()).collect();
            filter.judge_aliases(ip(PHONE), name, &targets)
        };
        let blocked = leads_to(
            "www.shop.example",
            &["edge.cdn.example", "x.tracker.example"],
        );
        assert_eq!(blocked.block, Some(Hit::List(Arc::from("ads"))));
        assert_eq!(
            leads_to("www.shop.example", &["edge.cdn.example"]),
            Verdict::default()
        );
        assert_eq!(leads_to("www.shop.example", &[]), Verdict::default());
        assert_eq!(
            leads_to("ok.example", &["x.tracker.example"]),
            Verdict::default(),
            "a name the person allowed is not checked further"
        );
        assert_eq!(
            DnsFilter::default().judge_aliases(ip(PHONE), "a.example", &["b.example".to_owned()]),
            Verdict::default()
        );
    }

    #[test]
    fn counts_what_a_watched_list_would_have_blocked_behind_an_alias() {
        let filter = DnsFilter::new(
            clients(),
            vec![],
            vec![list("ads", &["tracker.example"], &[], true)],
        );
        let targets = vec![
            "a.tracker.example".to_owned(),
            "b.tracker.example".to_owned(),
        ];
        let verdict = filter.judge_aliases(ip(PHONE), "www.shop.example", &targets);
        assert!(!verdict.is_blocked());
        assert_eq!(verdict.would_block, vec![Hit::List(Arc::from("ads"))]);
    }

    #[test]
    fn knows_the_names_that_programs_use_to_ask_whether_to_keep_lookups_private() {
        for name in [
            "use-application-dns.net",
            "USE-APPLICATION-DNS.NET.",
            "mask.icloud.com",
            "mask-h2.icloud.com",
        ] {
            assert!(is_canary_name(name), "{name}");
        }
        for name in [
            "www.icloud.com",
            "x.mask.icloud.com",
            "application-dns.net",
            "",
        ] {
            assert!(!is_canary_name(name), "{name}");
        }
    }

    #[test]
    fn answers_a_canary_only_for_a_device_that_something_blocks_for() {
        let canary = "use-application-dns.net";
        let nothing = DnsFilter::default();
        assert!(!nothing.answers_canary(ip(PHONE), canary));

        let whole_home = DnsFilter::new(
            clients(),
            vec![],
            vec![list("ads", &["a.example"], &[], false)],
        );
        assert!(whole_home.answers_canary(ip(PHONE), canary));
        assert!(!whole_home.answers_canary(ip(PHONE), "www.example.com"));

        let watching = DnsFilter::new(
            clients(),
            vec![rule(1, &["a.example"], None, false, true)],
            vec![list("ads", &["a.example"], &[], true)],
        );
        assert!(
            !watching.answers_canary(ip(PHONE), canary),
            "watching changes nothing"
        );

        let one_device = DnsFilter::new(
            clients(),
            vec![rule(1, &["a.example"], Some(11), false, false)],
            vec![],
        );
        assert!(one_device.answers_canary(ip(TV), canary));
        assert!(!one_device.answers_canary(ip(PHONE), canary));

        let allow_only = DnsFilter::new(
            clients(),
            vec![rule(1, &["a.example"], None, true, false)],
            vec![],
        );
        assert!(!allow_only.answers_canary(ip(PHONE), canary));
    }

    #[test]
    fn a_set_for_everything_covers_every_name() {
        let everything = NameSet::everything();
        assert!(!everything.is_empty());
        assert!(everything.covers("a.b.example"));
        assert!(!NameSet::default().covers("a.example"));
    }

    /// Three big lists (ADR-033 allows a few million names in all), and how long a lookup takes.
    /// Run by hand: `cargo test -p spiderred-core --release -- --ignored judges_fast`. Every
    /// lookup of every device goes through `judge`, so it must stay far below a millisecond.
    #[test]
    #[ignore = "a timing check, run by hand"]
    fn judges_fast_with_three_lists_of_four_hundred_thousand_names() {
        let names = |list: usize| {
            (0..400_000).map(move |n| format!("host{n}.list{list}-domain{}.example", n % 5_000))
        };
        let lists: Vec<NameList> = (0..3)
            .map(|index| NameList {
                id: Arc::from(format!("list{index}")),
                watch_only: false,
                blocked: Arc::new(NameSet::new(names(index)).unwrap()),
                exceptions: Arc::new(NameSet::default()),
            })
            .collect();
        let filter = DnsFilter::new(clients(), Vec::new(), lists);

        let lookups = [
            "host7.list1-domain7.example",
            "www.not-on-any-list.example.com",
            "deep.sub.domain.of.a.long.name.not.blocked.example.org",
        ];
        let rounds = 20_000_u32;
        let started = std::time::Instant::now();
        let mut blocked = 0_u32;
        for _ in 0..rounds {
            for name in lookups {
                blocked += u32::from(filter.judge(client(20), name).is_blocked());
            }
        }
        let each = started.elapsed() / (rounds * 3);
        assert_eq!(blocked, rounds, "only the first name is on a list");
        println!("one lookup takes {each:?}");
        assert!(each < std::time::Duration::from_micros(200), "{each:?}");
    }
}
