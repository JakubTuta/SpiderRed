//! Remembers which name an address belongs to, from the lookups programs on this PC made.
//!
//! A connection only has an address. The lookup that came before it has the name: "this program
//! asked for `www.youtube.com` and got `142.250.74.46`". Remembering that turns "Internet" into
//! a website name (ADR-021).
//!
//! The mapping is a guess. Several names can share one address (a CDN), and an answer can carry
//! addresses of other names, so the name seen most recently wins. Encrypted DNS and programs
//! that ship their own resolver leave no lookup to remember, and those addresses stay unnamed.
//! Everything is kept in memory only, and forgotten after an hour.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Duration;

use jiff::Timestamp;

use crate::etw::dns_client::DnsAnswer;

/// A name is forgotten this long after it was last seen.
pub(crate) const MAX_AGE: Duration = Duration::from_hours(1);

/// The most addresses remembered. When there are more, the oldest go first.
pub(crate) const MAX_ENTRIES: usize = 10_000;

struct Entry {
    name: String,
    seen: Timestamp,
}

/// Address → name.
#[derive(Default)]
pub struct DnsCache {
    names: HashMap<IpAddr, Entry>,
}

impl DnsCache {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Remembers an answer: each address in it now belongs to the name that was asked for.
    pub fn record(&mut self, answer: &DnsAnswer, now: Timestamp) {
        for address in &answer.addresses {
            self.names.insert(
                *address,
                Entry {
                    name: answer.name.clone(),
                    seen: now,
                },
            );
        }
        if self.names.len() > MAX_ENTRIES {
            self.prune(now);
        }
    }

    /// The name last seen for `address`, unless it is too old.
    pub fn name_for(&self, address: IpAddr, now: Timestamp) -> Option<&str> {
        let entry = self.names.get(&address.to_canonical())?;
        is_fresh(entry, now).then_some(entry.name.as_str())
    }

    /// How many addresses are remembered, old ones included.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Whether nothing is remembered.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Forgets what is too old, and then the oldest of the rest until it fits.
    pub fn prune(&mut self, now: Timestamp) {
        self.names.retain(|_, entry| is_fresh(entry, now));
        if self.names.len() <= MAX_ENTRIES {
            return;
        }
        // Make room for a tenth more, so pruning does not run on every answer.
        let keep = MAX_ENTRIES - MAX_ENTRIES / 10;
        let mut by_age: Vec<(Timestamp, IpAddr)> = self
            .names
            .iter()
            .map(|(address, entry)| (entry.seen, *address))
            .collect();
        by_age.sort_unstable();
        let forget = by_age.len() - keep;
        for (_, address) in by_age.into_iter().take(forget) {
            self.names.remove(&address);
        }
    }
}

fn is_fresh(entry: &Entry, now: Timestamp) -> bool {
    // A clock that went back gives a negative age: the name is as good as new.
    let age_ms = now
        .as_millisecond()
        .saturating_sub(entry.seen.as_millisecond())
        .max(0);
    u128::try_from(age_ms).is_ok_and(|age| age <= MAX_AGE.as_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap()
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn answer(name: &str, addresses: &[&str]) -> DnsAnswer {
        DnsAnswer {
            pid: 1,
            name: name.to_owned(),
            addresses: addresses.iter().map(|text| ip(text)).collect(),
        }
    }

    #[test]
    fn names_every_address_of_an_answer() {
        let mut cache = DnsCache::new();
        cache.record(
            &answer("youtube.com", &["142.250.74.46", "2a00:1450::200e"]),
            at(100),
        );
        assert_eq!(
            cache.name_for(ip("142.250.74.46"), at(101)),
            Some("youtube.com")
        );
        assert_eq!(
            cache.name_for(ip("2a00:1450::200e"), at(101)),
            Some("youtube.com")
        );
        assert_eq!(cache.name_for(ip("1.1.1.1"), at(101)), None);
    }

    #[test]
    fn finds_an_ipv4_address_written_inside_an_ipv6_one() {
        let mut cache = DnsCache::new();
        cache.record(&answer("a.test", &["10.1.2.3"]), at(0));
        assert_eq!(cache.name_for(ip("::ffff:10.1.2.3"), at(1)), Some("a.test"));
    }

    #[test]
    fn the_newest_name_wins() {
        let mut cache = DnsCache::new();
        cache.record(&answer("old.test", &["10.0.0.1"]), at(0));
        cache.record(&answer("new.test", &["10.0.0.1"]), at(10));
        assert_eq!(cache.name_for(ip("10.0.0.1"), at(11)), Some("new.test"));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn forgets_a_name_after_an_hour() {
        let mut cache = DnsCache::new();
        cache.record(&answer("a.test", &["10.0.0.1"]), at(0));
        assert_eq!(cache.name_for(ip("10.0.0.1"), at(3600)), Some("a.test"));
        assert_eq!(cache.name_for(ip("10.0.0.1"), at(3601)), None);
        // Seeing the address again keeps it.
        cache.record(&answer("a.test", &["10.0.0.1"]), at(3000));
        assert_eq!(cache.name_for(ip("10.0.0.1"), at(6000)), Some("a.test"));
    }

    #[test]
    fn a_clock_that_went_back_does_not_forget_anything() {
        let mut cache = DnsCache::new();
        cache.record(&answer("a.test", &["10.0.0.1"]), at(1000));
        assert_eq!(cache.name_for(ip("10.0.0.1"), at(500)), Some("a.test"));
    }

    #[test]
    fn stays_within_its_limit_by_dropping_the_oldest() {
        let mut cache = DnsCache::new();
        for n in 0..=MAX_ENTRIES {
            let address = IpAddr::from(u32::try_from(n).unwrap().to_be_bytes());
            // Ten answers a second, so everything stays within the hour.
            let seconds = i64::try_from(n / 10).unwrap();
            cache.record(
                &answer(&format!("host{n}.test"), &[&address.to_string()]),
                at(seconds),
            );
        }
        assert!(cache.len() <= MAX_ENTRIES);
        assert!(cache.len() >= MAX_ENTRIES - MAX_ENTRIES / 10);
        let now = at(i64::try_from(MAX_ENTRIES / 10).unwrap());
        // The newest is kept, the oldest is gone.
        let newest = IpAddr::from(u32::try_from(MAX_ENTRIES).unwrap().to_be_bytes());
        assert!(cache.name_for(newest, now).is_some());
        assert_eq!(cache.name_for(IpAddr::from(0_u32.to_be_bytes()), now), None);
    }

    #[test]
    fn prune_drops_old_names() {
        let mut cache = DnsCache::new();
        cache.record(&answer("a.test", &["10.0.0.1"]), at(0));
        cache.record(&answer("b.test", &["10.0.0.2"]), at(5000));
        cache.prune(at(5001));
        assert_eq!(cache.len(), 1);
        assert!(!cache.is_empty());
    }
}
