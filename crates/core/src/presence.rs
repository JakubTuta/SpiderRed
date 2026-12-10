//! Who is online: a device counts as online for a while after it was last confirmed.
//!
//! The neighbor table forgets quiet devices within about 30 seconds, so a phone that sleeps
//! between replies would flicker offline. A device is online when it was confirmed in the last
//! [`PRESENCE_WINDOW`].

use std::collections::HashMap;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};

use crate::devices::Sighting;
use crate::model::{DeviceId, MacAddress};

/// How long a device stays online after it was last confirmed.
pub(crate) const PRESENCE_WINDOW: SignedDuration = SignedDuration::from_mins(10);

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
    pub(crate) fn is_online(&self, mac: MacAddress, now: Timestamp) -> bool {
        self.last_confirmed
            .get(&mac)
            .is_some_and(|at| now.duration_since(*at) <= PRESENCE_WINDOW)
    }

    /// The device was confirmed after `since`, by the neighbor table or by a search.
    pub fn confirmed_since(&self, mac: MacAddress, since: Timestamp) -> bool {
        self.last_confirmed.get(&mac).is_some_and(|at| *at > since)
    }

    /// Forgets devices whose window has passed.
    pub fn prune(&mut self, now: Timestamp) {
        self.last_confirmed
            .retain(|_, at| now.duration_since(*at) <= PRESENCE_WINDOW);
    }
}

/// A stretch of time a device was online, for the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnlineSpan {
    /// The device.
    pub device: DeviceId,
    /// When the stretch began.
    pub from: Timestamp,
    /// When it ended.
    pub to: Timestamp,
}

/// Works out which online time goes into the history.
///
/// A device shows as online for [`PRESENCE_WINDOW`] after its last confirmation, but the history
/// books time only up to a confirmation. Otherwise every time a device leaves, the ten minutes
/// of waiting would count as time online. A device that is confirmed again within the window was
/// online in between, so the time since its last confirmation is booked then.
#[derive(Debug, Default)]
pub struct OnlineTime {
    booked_until: HashMap<DeviceId, Timestamp>,
}

impl OnlineTime {
    /// Nothing booked yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The devices in `confirmed` were confirmed since the reading before this one, which was
    /// `elapsed` ago, at `at`. Returns the time to book for each of them.
    pub fn book(
        &mut self,
        at: Timestamp,
        elapsed: Duration,
        confirmed: &[DeviceId],
    ) -> Vec<OnlineSpan> {
        let last_reading = at.checked_sub(elapsed).unwrap_or(at);
        let spans = confirmed
            .iter()
            .map(|device| {
                let from = self
                    .booked_until
                    .get(device)
                    .copied()
                    .filter(|until| *until < at && at.duration_since(*until) <= PRESENCE_WINDOW)
                    .unwrap_or(last_reading);
                OnlineSpan {
                    device: *device,
                    from,
                    to: at,
                }
            })
            .collect();
        for device in confirmed {
            self.booked_until.insert(*device, at);
        }
        self.booked_until
            .retain(|_, until| at.duration_since(*until) <= PRESENCE_WINDOW);
        spans
    }

    /// Forgets what was booked, because the readings are not in a row any more (the PC slept).
    pub fn forget(&mut self) {
        self.booked_until.clear();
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

    #[test]
    fn tells_whether_a_device_was_confirmed_after_a_time() {
        let mut presence = Presence::new();
        presence.confirm(PHONE, at_secs(100));
        assert!(presence.confirmed_since(PHONE, at_secs(99)));
        assert!(!presence.confirmed_since(PHONE, at_secs(100)));
        assert!(!presence.confirmed_since(TV, at_secs(0)));
    }

    const PHONE_ID: DeviceId = DeviceId(1);
    const TV_ID: DeviceId = DeviceId(2);

    fn span(device: DeviceId, from: i64, to: i64) -> OnlineSpan {
        OnlineSpan {
            device,
            from: at_secs(from),
            to: at_secs(to),
        }
    }

    #[test]
    fn books_the_time_since_the_last_reading_for_a_device_that_was_just_found() {
        let mut online = OnlineTime::new();
        let spans = online.book(at_secs(1_005), Duration::from_secs(5), &[PHONE_ID]);
        assert_eq!(spans, [span(PHONE_ID, 1_000, 1_005)]);
    }

    #[test]
    fn books_nothing_while_a_device_is_not_confirmed() {
        let mut online = OnlineTime::new();
        online.book(at_secs(1_005), Duration::from_secs(5), &[PHONE_ID]);
        for at in [1_010, 1_015, 1_020] {
            assert!(
                online
                    .book(at_secs(at), Duration::from_secs(5), &[])
                    .is_empty()
            );
        }
    }

    #[test]
    fn books_the_wait_when_a_device_is_confirmed_again_inside_the_window() {
        let mut online = OnlineTime::new();
        online.book(at_secs(1_005), Duration::from_secs(5), &[PHONE_ID]);
        online.book(at_secs(1_300), Duration::from_secs(5), &[]);

        let spans = online.book(at_secs(1_305), Duration::from_secs(5), &[PHONE_ID]);

        assert_eq!(
            spans,
            [span(PHONE_ID, 1_005, 1_305)],
            "it was there all the time"
        );
    }

    #[test]
    fn does_not_book_the_wait_when_a_device_comes_back_after_the_window() {
        let mut online = OnlineTime::new();
        online.book(at_secs(1_005), Duration::from_secs(5), &[PHONE_ID]);

        let spans = online.book(at_secs(1_005 + 601), Duration::from_secs(5), &[PHONE_ID]);

        assert_eq!(spans, [span(PHONE_ID, 1_601, 1_606)]);
    }

    #[test]
    fn books_each_device_by_its_own_last_confirmation() {
        let mut online = OnlineTime::new();
        online.book(at_secs(1_005), Duration::from_secs(5), &[PHONE_ID]);
        online.book(at_secs(1_100), Duration::from_secs(5), &[TV_ID]);

        let spans = online.book(at_secs(1_105), Duration::from_secs(5), &[PHONE_ID, TV_ID]);

        assert_eq!(
            spans,
            [span(PHONE_ID, 1_005, 1_105), span(TV_ID, 1_100, 1_105)]
        );
    }

    #[test]
    fn starts_over_after_the_readings_were_not_in_a_row() {
        let mut online = OnlineTime::new();
        online.book(at_secs(1_005), Duration::from_secs(5), &[PHONE_ID]);
        online.forget();

        let spans = online.book(at_secs(1_300), Duration::from_secs(10), &[PHONE_ID]);

        assert_eq!(spans, [span(PHONE_ID, 1_290, 1_300)]);
    }
}
