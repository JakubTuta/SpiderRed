//! Connections that are open right now (ADR-048): when each one opened, how long it has been
//! open and how much data its program moved with that place meanwhile.
//!
//! Pure and in memory only. The server tells [`OpenTracker`] what it sees, once per look at the
//! network, and asks for the rows. Nothing is written anywhere.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

use jiff::Timestamp;

use crate::api::{Connection, OpenConnection, RemoteKind};

/// The most pairs of program and address whose bytes are kept without an open connection.
const WAITING_LIMIT: usize = 4096;

/// A connection is told apart by who has it and both ends.
type ConnectionKey = (String, IpAddr, u16, u16);

/// A row is a program and the address it is connected to.
type RowKey = (String, IpAddr);

/// What is known about one open connection.
#[derive(Debug, Clone)]
struct Seen {
    at: Timestamp,
    /// Open when SpiderRed first looked, so it opened before `at`.
    earlier: bool,
    kind: RemoteKind,
    name: String,
    service: Option<String>,
}

/// Data that came and went with one place.
#[derive(Debug, Clone, Copy, Default)]
struct Bytes {
    received: u64,
    sent: u64,
    /// Added since the last look at the network. See [`OpenTracker::observe`].
    fresh: bool,
}

/// The open connections, and what moved with them.
#[derive(Debug, Default)]
pub struct OpenTracker {
    /// The first look at the connections is done.
    known: bool,
    connections: HashMap<ConnectionKey, Seen>,
    bytes: HashMap<RowKey, Bytes>,
}

impl OpenTracker {
    /// A tracker that has seen nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Looks at the connections that are open at `now`: starts the clock of each new one and
    /// forgets the ones that are gone. The first look only learns what is there, so those
    /// connections are marked as opened earlier.
    ///
    /// Data that arrived for a place without an open connection is kept for one more look, so
    /// the first seconds of a connection are counted when its row appears a moment after its
    /// data.
    pub fn observe(&mut self, now: Timestamp, connections: &[Connection]) {
        let mut open = HashMap::with_capacity(connections.len());
        for connection in connections {
            let Ok(address) = connection.remote_address.parse::<IpAddr>() else {
                continue;
            };
            let key = (
                connection.program.clone(),
                address.to_canonical(),
                connection.remote_port,
                connection.local_port,
            );
            let before = self.connections.remove(&key);
            // The name can come later than the connection, so the newest is the best guess. But
            // the lookups are forgotten after an hour while a connection can stay open for days:
            // a name that was known is not swapped for "Internet".
            let (kind, name) = match &before {
                Some(old)
                    if old.kind == RemoteKind::Website
                        && connection.remote_kind == RemoteKind::Internet =>
                {
                    (old.kind, old.name.clone())
                }
                _ => (connection.remote_kind, connection.remote_name.clone()),
            };
            let (at, earlier) = before
                .as_ref()
                .map_or((now, !self.known), |old| (old.at, old.earlier));
            open.insert(
                key,
                Seen {
                    at,
                    earlier,
                    kind,
                    name,
                    service: connection.service.clone(),
                },
            );
        }
        self.connections = open;
        self.known = true;

        let rows: HashSet<RowKey> = self
            .connections
            .keys()
            .map(|(program, address, _, _)| (program.clone(), *address))
            .collect();
        self.bytes
            .retain(|key, bytes| rows.contains(key) || bytes.fresh);
        for bytes in self.bytes.values_mut() {
            bytes.fresh = false;
        }
    }

    /// Adds data that `program` moved with `address`.
    pub fn add_bytes(&mut self, program: &str, address: IpAddr, received: u64, sent: u64) {
        let key = (program.to_owned(), address.to_canonical());
        if !self.bytes.contains_key(&key) && self.bytes.len() >= WAITING_LIMIT {
            return;
        }
        let bytes = self.bytes.entry(key).or_default();
        bytes.received = bytes.received.saturating_add(received);
        bytes.sent = bytes.sent.saturating_add(sent);
        bytes.fresh = true;
    }

    /// The rows, the ones that moved the most data first, then the newest. `usage_measured` is
    /// `false` when data per program is not measured: the rows then have no bytes.
    pub fn rows(&self, usage_measured: bool) -> Vec<OpenConnection> {
        let mut groups: HashMap<RowKey, Vec<(&ConnectionKey, &Seen)>> = HashMap::new();
        for (key, seen) in &self.connections {
            groups
                .entry((key.0.clone(), key.1))
                .or_default()
                .push((key, seen));
        }
        let mut rows: Vec<OpenConnection> = groups
            .into_iter()
            .filter_map(|(row_key, mut members)| {
                // The oldest connection tells when the row opened. Ports break a tie, so the
                // order never depends on the map.
                members.sort_by(|a, b| a.1.at.cmp(&b.1.at).then_with(|| a.0.cmp(b.0)));
                let (key, oldest) = *members.first()?;
                let bytes = self.bytes.get(&row_key).copied().unwrap_or_default();
                Some(OpenConnection {
                    program: row_key.0,
                    remote_kind: oldest.kind,
                    remote_name: oldest.name.clone(),
                    address: row_key.1.to_string(),
                    port: key.2,
                    service: oldest.service.clone(),
                    connections: u32::try_from(members.len()).unwrap_or(u32::MAX),
                    opened_at: oldest.at,
                    opened_before_start: oldest.earlier,
                    received_bytes: usage_measured.then_some(bytes.received),
                    sent_bytes: usage_measured.then_some(bytes.sent),
                })
            })
            .collect();
        rows.sort_by(|a, b| {
            let moved = |row: &OpenConnection| {
                row.received_bytes
                    .unwrap_or(0)
                    .saturating_add(row.sent_bytes.unwrap_or(0))
            };
            moved(b)
                .cmp(&moved(a))
                .then_with(|| b.opened_at.cmp(&a.opened_at))
                .then_with(|| a.program.cmp(&b.program))
                .then_with(|| a.address.cmp(&b.address))
        });
        rows
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::UNIX_EPOCH
            .checked_add(SignedDuration::from_secs(seconds))
            .unwrap()
    }

    fn connection(program: &str, remote: &str, port: u16, local_port: u16) -> Connection {
        Connection {
            program: program.to_owned(),
            process_id: 1,
            local_address: "192.168.1.5".to_owned(),
            local_port,
            remote_address: remote.to_owned(),
            remote_port: port,
            remote_kind: RemoteKind::Internet,
            remote_name: "Internet".to_owned(),
            service: None,
        }
    }

    fn address(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn marks_what_was_open_at_the_first_look_as_opened_earlier() {
        let mut tracker = OpenTracker::new();
        tracker.observe(at(10), &[connection("chrome", "8.8.8.8", 443, 5000)]);
        tracker.observe(
            at(20),
            &[
                connection("chrome", "8.8.8.8", 443, 5000),
                connection("chrome", "1.1.1.1", 443, 5001),
            ],
        );

        let rows = tracker.rows(false);

        let old = rows.iter().find(|row| row.address == "8.8.8.8").unwrap();
        assert!(old.opened_before_start);
        assert_eq!(old.opened_at, at(10));
        let new = rows.iter().find(|row| row.address == "1.1.1.1").unwrap();
        assert!(!new.opened_before_start);
        assert_eq!(new.opened_at, at(20));
    }

    #[test]
    fn keeps_the_time_a_connection_opened_while_it_stays_open() {
        let mut tracker = OpenTracker::new();
        tracker.observe(at(0), &[]);
        let still = connection("chrome", "8.8.8.8", 443, 5000);
        tracker.observe(at(5), std::slice::from_ref(&still));
        tracker.observe(at(50), std::slice::from_ref(&still));

        assert_eq!(tracker.rows(false)[0].opened_at, at(5));
    }

    #[test]
    fn forgets_a_connection_that_is_gone_and_starts_again_when_it_comes_back() {
        let mut tracker = OpenTracker::new();
        tracker.observe(at(0), &[]);
        let one = connection("chrome", "8.8.8.8", 443, 5000);
        tracker.observe(at(5), std::slice::from_ref(&one));
        tracker.observe(at(10), &[]);
        assert!(tracker.rows(false).is_empty());

        tracker.observe(at(30), std::slice::from_ref(&one));

        assert_eq!(tracker.rows(false)[0].opened_at, at(30));
    }

    #[test]
    fn makes_one_row_of_the_connections_of_a_program_to_one_address() {
        let mut tracker = OpenTracker::new();
        tracker.observe(at(0), &[]);
        tracker.observe(at(5), &[connection("chrome", "8.8.8.8", 443, 5000)]);
        tracker.observe(
            at(9),
            &[
                connection("chrome", "8.8.8.8", 443, 5000),
                connection("chrome", "8.8.8.8", 443, 5001),
                connection("edge", "8.8.8.8", 443, 5002),
            ],
        );

        let rows = tracker.rows(false);

        assert_eq!(rows.len(), 2, "a second program is a second row");
        let chrome = rows.iter().find(|row| row.program == "chrome").unwrap();
        assert_eq!(chrome.connections, 2);
        assert_eq!(chrome.opened_at, at(5), "the oldest connection tells");
    }

    #[test]
    fn counts_data_for_a_row_and_orders_the_busiest_first() {
        let mut tracker = OpenTracker::new();
        tracker.observe(at(0), &[]);
        tracker.observe(
            at(5),
            &[
                connection("chrome", "8.8.8.8", 443, 5000),
                connection("chrome", "1.1.1.1", 443, 5001),
            ],
        );
        tracker.add_bytes("chrome", address("1.1.1.1"), 3000, 100);
        tracker.add_bytes("chrome", address("1.1.1.1"), 2000, 50);
        tracker.add_bytes("chrome", address("8.8.8.8"), 10, 10);

        let rows = tracker.rows(true);

        assert_eq!(rows[0].address, "1.1.1.1");
        assert_eq!(rows[0].received_bytes, Some(5000));
        assert_eq!(rows[0].sent_bytes, Some(150));
        assert_eq!(rows[1].received_bytes, Some(10));
    }

    #[test]
    fn has_no_bytes_when_data_per_program_is_not_measured() {
        let mut tracker = OpenTracker::new();
        tracker.observe(at(0), &[connection("chrome", "8.8.8.8", 443, 5000)]);
        tracker.add_bytes("chrome", address("8.8.8.8"), 10, 10);

        let rows = tracker.rows(false);

        assert_eq!(rows[0].received_bytes, None);
        assert_eq!(rows[0].sent_bytes, None);
    }

    #[test]
    fn counts_data_that_arrived_before_its_connection_was_seen() {
        // The data of a poll can come before the look that sees the connection.
        let mut tracker = OpenTracker::new();
        tracker.observe(at(0), &[]);
        tracker.add_bytes("chrome", address("8.8.8.8"), 700, 0);
        tracker.observe(at(2), &[connection("chrome", "8.8.8.8", 443, 5000)]);

        assert_eq!(tracker.rows(true)[0].received_bytes, Some(700));
    }

    #[test]
    fn keeps_data_for_one_look_without_its_connection() {
        let mut tracker = OpenTracker::new();
        tracker.observe(at(0), &[]);
        tracker.add_bytes("chrome", address("8.8.8.8"), 700, 0);
        tracker.observe(at(2), &[]);
        tracker.observe(at(4), &[connection("chrome", "8.8.8.8", 443, 5000)]);

        assert_eq!(tracker.rows(true)[0].received_bytes, Some(700));
    }

    #[test]
    fn drops_the_data_of_a_row_that_closed() {
        let mut tracker = OpenTracker::new();
        let one = connection("chrome", "8.8.8.8", 443, 5000);
        tracker.observe(at(0), std::slice::from_ref(&one));
        tracker.add_bytes("chrome", address("8.8.8.8"), 900, 0);
        tracker.observe(at(2), &[]);
        tracker.observe(at(4), &[]);
        tracker.observe(at(6), std::slice::from_ref(&one));

        assert_eq!(
            tracker.rows(true)[0].received_bytes,
            Some(0),
            "a new connection does not inherit what an old one moved"
        );
    }

    #[test]
    fn uses_the_newest_name_of_the_other_side() {
        let mut tracker = OpenTracker::new();
        let mut one = connection("chrome", "8.8.8.8", 443, 5000);
        tracker.observe(at(0), std::slice::from_ref(&one));
        one.remote_kind = RemoteKind::Website;
        one.remote_name = "dns.google".to_owned();
        tracker.observe(at(2), std::slice::from_ref(&one));

        let row = &tracker.rows(false)[0];

        assert_eq!(row.remote_kind, RemoteKind::Website);
        assert_eq!(row.remote_name, "dns.google");
    }

    #[test]
    fn keeps_a_website_name_when_the_lookup_is_forgotten_while_the_connection_stays() {
        let mut tracker = OpenTracker::new();
        let mut one = connection("chrome", "8.8.8.8", 443, 5000);
        one.remote_kind = RemoteKind::Website;
        one.remote_name = "dns.google".to_owned();
        tracker.observe(at(0), std::slice::from_ref(&one));
        one.remote_kind = RemoteKind::Internet;
        one.remote_name = "Internet".to_owned();
        tracker.observe(at(3600), std::slice::from_ref(&one));

        let row = &tracker.rows(false)[0];

        assert_eq!(row.remote_kind, RemoteKind::Website);
        assert_eq!(row.remote_name, "dns.google");
    }

    #[test]
    fn treats_a_mapped_address_as_the_plain_one() {
        let mut tracker = OpenTracker::new();
        tracker.observe(at(0), &[connection("chrome", "::ffff:8.8.8.8", 443, 5000)]);
        tracker.add_bytes("chrome", address("8.8.8.8"), 5, 6);

        let rows = tracker.rows(true);

        assert_eq!(rows[0].address, "8.8.8.8");
        assert_eq!(rows[0].received_bytes, Some(5));
    }

    #[test]
    fn skips_a_connection_with_an_address_it_cannot_read() {
        let mut tracker = OpenTracker::new();
        tracker.observe(at(0), &[connection("chrome", "not an address", 443, 5000)]);

        assert!(tracker.rows(false).is_empty());
    }

    #[test]
    fn keeps_at_most_a_limit_of_pairs_that_are_not_open() {
        let mut tracker = OpenTracker::new();
        for n in 0..(WAITING_LIMIT + 50) {
            let address = IpAddr::from([
                10,
                0,
                u8::try_from(n / 256).unwrap(),
                u8::try_from(n % 256).unwrap(),
            ]);
            tracker.add_bytes("chrome", address, 1, 1);
        }

        assert_eq!(tracker.bytes.len(), WAITING_LIMIT);
    }
}
