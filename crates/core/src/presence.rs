//! Who is online: a device counts as online for a while after it was last confirmed.
//!
//! The neighbor table forgets quiet devices within about 30 seconds, so a phone that sleeps
//! between replies would flicker offline. A device is online when it was confirmed in the last
//! [`PRESENCE_WINDOW`].

use std::collections::HashMap;

use jiff::{SignedDuration, Timestamp};

use crate::devices::Sighting;
use crate::model::MacAddress;

/// How long a device stays online after it was last confirmed.
pub const PRESENCE_WINDOW: SignedDuration = SignedDuration::from_mins(10);

/// Remembers when each device was last confirmed on the network. Kept in memory only: after a
/// restart every device is offline until it is seen again.
#[derive(Debug, Default)]
pub struct Presence {
    last_confirmed: HashMap<MacAddress, Timestamp>,
}

impl Presence {
    /// An empty record: nobody is online.
    pub fn new() -> Self {
        Self::default()
    }

    /// The device answered at `at`. An older time never replaces a newer one.
    pub fn confirm(&mut self, mac: MacAddress, at: Timestamp) {
        self.last_confirmed
            .entry(mac)
            .and_modify(|last| *last = (*last).max(at))
            .or_insert(at);
    }

    /// Confirms every sighting that is confirmed.
    pub fn confirm_seen(&mut self, sightings: &[Sighting], at: Timestamp) {
        for sighting in sightings.iter().filter(|s| s.confirmed) {
            self.confirm(sighting.mac, at);
        }
    }

    /// The device was confirmed within the last [`PRESENCE_WINDOW`].
    pub fn is_online(&self, mac: MacAddress, now: Timestamp) -> bool {
        self.last_confirmed
            .get(&mac)
            .is_some_and(|at| now.duration_since(*at) <= PRESENCE_WINDOW)
    }

    /// Forgets devices whose window has passed.
    pub fn prune(&mut self, now: Timestamp) {
        self.last_confirmed
            .retain(|_, at| now.duration_since(*at) <= PRESENCE_WINDOW);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e]);
    const TV: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5f]);

    fn at_secs(secs: i64) -> Timestamp {
        Timestamp::from_second(secs).unwrap()
    }

    #[test]
    fn is_offline_when_never_confirmed() {
        assert!(!Presence::new().is_online(PHONE, at_secs(0)));
    }

    #[test]
    fn is_online_when_confirmed_inside_the_window() {
        let mut presence = Presence::new();
        presence.confirm(PHONE, at_secs(1_000));
        assert!(presence.is_online(PHONE, at_secs(1_000)));
        assert!(presence.is_online(PHONE, at_secs(1_000 + 599)));
    }

    #[test]
    fn is_online_at_the_edge_and_offline_just_after() {
        let mut presence = Presence::new();
        presence.confirm(PHONE, at_secs(1_000));
        assert!(presence.is_online(PHONE, at_secs(1_000 + 600)));
        assert!(!presence.is_online(PHONE, at_secs(1_000 + 601)));
    }

    #[test]
    fn keeps_the_newest_confirmation_when_an_older_one_arrives() {
        let mut presence = Presence::new();
        presence.confirm(PHONE, at_secs(2_000));
        presence.confirm(PHONE, at_secs(1_000));
        assert!(presence.is_online(PHONE, at_secs(2_000 + 600)));
    }

    #[test]
    fn confirm_seen_skips_sightings_that_are_not_confirmed() {
        let sighting = |mac, confirmed| Sighting {
            mac,
            ips: vec![],
            confirmed,
            is_this_pc: false,
        };
        let mut presence = Presence::new();
        presence.confirm_seen(&[sighting(PHONE, true), sighting(TV, false)], at_secs(5));
        assert!(presence.is_online(PHONE, at_secs(5)));
        assert!(!presence.is_online(TV, at_secs(5)));
    }

    #[test]
    fn prune_forgets_only_expired_devices() {
        let mut presence = Presence::new();
        presence.confirm(PHONE, at_secs(0));
        presence.confirm(TV, at_secs(500));
        presence.prune(at_secs(700));
        assert!(!presence.is_online(PHONE, at_secs(0)), "forgotten entry");
        assert!(presence.is_online(TV, at_secs(700)));
        assert_eq!(presence.last_confirmed.len(), 1);
    }
}
