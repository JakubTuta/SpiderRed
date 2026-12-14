//! The live feed (ADR-043): what happens on the network, one line at a time, in plain words.
//!
//! Pure: the server tells [`Feed`] what it sees and when, and asks for the lines. The feed keeps
//! the last [`KEPT`] lines in memory and never writes them anywhere.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::IpAddr;
use std::sync::LazyLock;
use std::time::Duration;

use jiff::Timestamp;

use crate::api::{Connection, Device, FeedEntry, FeedKind, OpenConnection, RemoteKind};
use crate::devices::clients_by_address;
use crate::open_connections::OpenTracker;
use crate::plain;

/// How many lines are kept. Older ones are forgotten.
pub const KEPT: usize = 2000;

/// How many lines one answer holds at most.
pub const LISTED: usize = 300;

/// A program that opened the same kind of connection again within this time is not told twice.
const SAME_CONNECTION: Duration = Duration::from_secs(60);

/// A program that looked up the same name again within this time is not told twice.
const SAME_PROGRAM_LOOKUP: Duration = Duration::from_secs(30);

/// A device that looked up the same name again within this time is not told twice.
const SAME_DEVICE_LOOKUP: Duration = Duration::from_secs(10);

/// What a program moved is added up for this long before a line is made of it.
const DATA_WINDOW: Duration = Duration::from_secs(10);

/// Less than this moved with one place in a window is not worth a line.
const DATA_WORTH_A_LINE: u64 = 100_000;

/// The gate forgets what it saw longer ago than this.
const GATE_MEMORY: Duration = Duration::from_mins(10);

/// The gate looks for things to forget when it holds more than this many.
const GATE_PRUNE_AT: usize = 4096;

static PORTS: LazyLock<HashMap<u16, &'static str>> = LazyLock::new(|| {
    include_str!("../data/ports.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let (port, words) = line.split_once('\t')?;
            Some((port.trim().parse().ok()?, words.trim()))
        })
        .collect()
});

/// What a port is for, in words that finish "for …": "secure web pages". `None` for a port that
/// is not well known.
pub fn port_words(port: u16) -> Option<&'static str> {
    PORTS.get(&port).copied()
}

/// The other side of a connection or of traffic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    /// The name shown for it, as [`crate::connections::RemoteNamer`] gives it.
    pub name: String,
    /// What it is.
    pub kind: RemoteKind,
    /// Its address.
    pub address: IpAddr,
}

impl Remote {
    /// How a sentence names it.
    fn phrase(&self) -> String {
        match self.kind {
            RemoteKind::Website | RemoteKind::Device => self.name.clone(),
            RemoteKind::ThisPc => "this PC".to_owned(),
            RemoteKind::LocalUnknown => "an unknown device on your network".to_owned(),
            RemoteKind::Internet => "a server on the internet".to_owned(),
        }
    }
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A program on this PC opened a connection.
    Opened {
        /// The program.
        program: String,
        /// The other side.
        remote: Remote,
        /// The port on the other side.
        port: u16,
    },
    /// A program on this PC looked up a name.
    ProgramLookup {
        /// The program.
        program: String,
        /// The name.
        name: String,
    },
    /// A device at home looked up a name through the home name server.
    DeviceLookup {
        /// The address the lookup came from.
        client: IpAddr,
        /// The name.
        name: String,
        /// A rule or a list answered it with nothing.
        blocked: bool,
    },
    /// A program moved data.
    Moved {
        /// The program.
        program: String,
        /// The other side.
        remote: Remote,
        /// Bytes received.
        received: u64,
        /// Bytes sent.
        sent: u64,
    },
    /// A device joined the network or left it.
    Presence {
        /// The device.
        device: i64,
        /// It is online now.
        online: bool,
    },
}

/// A line that was added: the event with its number and time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    /// Grows with every line.
    pub id: u64,
    /// When it happened.
    pub at: Timestamp,
    /// What happened.
    pub event: Event,
}

/// Remembers what was told when, so the same thing is not told again and again.
#[derive(Debug, Default)]
struct Gate {
    told: HashMap<String, Timestamp>,
}

impl Gate {
    /// Whether `key` may be told now, given that it was not told within `window` before. Says
    /// yes only once per window.
    fn allow(&mut self, key: String, now: Timestamp, window: Duration) -> bool {
        if self.told.len() > GATE_PRUNE_AT {
            self.told
                .retain(|_, at| elapsed(*at, now).is_some_and(|passed| passed < GATE_MEMORY));
        }
        if self
            .told
            .get(&key)
            .is_some_and(|at| elapsed(*at, now).is_some_and(|passed| passed < window))
        {
            return false;
        }
        self.told.insert(key, now);
        true
    }
}

/// The time from `before` to `now`. `None` when `now` is earlier.
fn elapsed(before: Timestamp, now: Timestamp) -> Option<Duration> {
    let passed = now.duration_since(before);
    (!passed.is_negative()).then(|| passed.unsigned_abs())
}

/// What one program moved with one place, added up over a window.
#[derive(Debug)]
struct Flow {
    remote: Remote,
    received: u64,
    sent: u64,
}

/// Adds up what programs move, and makes a line of the flows that moved enough.
#[derive(Debug, Default)]
struct Tally {
    since: Option<Timestamp>,
    flows: HashMap<(String, IpAddr), Flow>,
}

impl Tally {
    fn add(&mut self, now: Timestamp, program: &str, remote: Remote, received: u64, sent: u64) {
        self.since.get_or_insert(now);
        let flow = self
            .flows
            .entry((program.to_owned(), remote.address))
            .or_insert(Flow {
                remote,
                received: 0,
                sent: 0,
            });
        flow.received = flow.received.saturating_add(received);
        flow.sent = flow.sent.saturating_add(sent);
    }

    /// The events of the window, when it is over. The biggest flow comes first.
    fn take(&mut self, now: Timestamp) -> Vec<Event> {
        let over = self
            .since
            .is_some_and(|since| elapsed(since, now).is_none_or(|passed| passed >= DATA_WINDOW));
        if !over {
            return Vec::new();
        }
        self.since = None;
        let mut flows: Vec<_> = self.flows.drain().collect();
        flows.sort_by(|a, b| {
            let total = |flow: &Flow| flow.received.saturating_add(flow.sent);
            total(&b.1).cmp(&total(&a.1)).then_with(|| a.0.cmp(&b.0))
        });
        flows
            .into_iter()
            .filter(|(_, flow)| flow.received.saturating_add(flow.sent) >= DATA_WORTH_A_LINE)
            .map(|((program, _), flow)| Event::Moved {
                program,
                remote: flow.remote,
                received: flow.received,
                sent: flow.sent,
            })
            .collect()
    }
}

/// Sees what changed between two views of the network.
#[derive(Debug, Default)]
struct Observer {
    connections_known: bool,
    devices_known: bool,
    open: HashSet<(String, String, u16, u16)>,
    online: HashMap<i64, bool>,
}

impl Observer {
    /// The connections that are new and the devices that came or went. The first view of each
    /// only teaches what is there, so starting the app is not a flood of news. `connections` is
    /// `None` while they have not been read yet.
    fn observe(&mut self, connections: Option<&[Connection]>, devices: &[Device]) -> Vec<Event> {
        let mut events = Vec::new();
        if let Some(connections) = connections {
            let mut open = HashSet::with_capacity(connections.len());
            for connection in connections {
                let key = (
                    connection.program.clone(),
                    connection.remote_address.clone(),
                    connection.remote_port,
                    connection.local_port,
                );
                if self.connections_known
                    && !self.open.contains(&key)
                    && let Ok(address) = connection.remote_address.parse()
                {
                    events.push(Event::Opened {
                        program: connection.program.clone(),
                        remote: Remote {
                            name: connection.remote_name.clone(),
                            kind: connection.remote_kind,
                            address,
                        },
                        port: connection.remote_port,
                    });
                }
                open.insert(key);
            }
            self.open = open;
            self.connections_known = true;
        }

        let mut online = HashMap::with_capacity(devices.len());
        for device in devices.iter().filter(|device| !device.is_this_pc) {
            let before = self.online.get(&device.id).copied();
            if self.devices_known && before.unwrap_or(false) != device.online {
                events.push(Event::Presence {
                    device: device.id,
                    online: device.online,
                });
            }
            online.insert(device.id, device.online);
        }
        self.online = online;
        self.devices_known = true;
        events
    }
}

/// The last lines, and what it takes to make them.
#[derive(Debug, Default)]
pub struct Feed {
    next_id: u64,
    lines: VecDeque<Logged>,
    gate: Gate,
    tally: Tally,
    observer: Observer,
    open: OpenTracker,
}

impl Feed {
    /// An empty feed.
    pub fn new() -> Self {
        Self::default()
    }

    /// The id of the newest line, or 0 when none was ever added.
    pub fn latest_id(&self) -> u64 {
        self.next_id
    }

    /// Looks at the network as it is now and adds a line for each connection that is new, and
    /// each device that came or went. `connections` is `None` while they have not been read
    /// yet. Returns how many lines it added.
    pub fn observe(
        &mut self,
        now: Timestamp,
        connections: Option<&[Connection]>,
        devices: &[Device],
    ) -> usize {
        if let Some(connections) = connections {
            self.open.observe(now, connections);
        }
        let mut added = 0;
        for event in self.observer.observe(connections, devices) {
            if let Event::Opened {
                program,
                remote,
                port,
            } = &event
            {
                let place = match remote.kind {
                    RemoteKind::Internet => remote.address.to_string(),
                    _ => remote.name.clone(),
                };
                if !self
                    .gate
                    .allow(format!("o|{program}|{place}|{port}"), now, SAME_CONNECTION)
                {
                    continue;
                }
            }
            self.add(now, event);
            added += 1;
        }
        added
    }

    /// A program on this PC looked up `name`. Returns whether a line was added.
    pub fn program_lookup(&mut self, now: Timestamp, program: &str, name: &str) -> bool {
        if !self
            .gate
            .allow(format!("p|{program}|{name}"), now, SAME_PROGRAM_LOOKUP)
        {
            return false;
        }
        self.add(
            now,
            Event::ProgramLookup {
                program: program.to_owned(),
                name: name.to_owned(),
            },
        );
        true
    }

    /// A device at `client` looked up `name` through the home name server. Returns whether a
    /// line was added.
    pub fn device_lookup(
        &mut self,
        now: Timestamp,
        client: IpAddr,
        name: &str,
        blocked: bool,
    ) -> bool {
        if !self.gate.allow(
            format!("d|{client}|{name}|{blocked}"),
            now,
            SAME_DEVICE_LOOKUP,
        ) {
            return false;
        }
        self.add(
            now,
            Event::DeviceLookup {
                client,
                name: name.to_owned(),
                blocked,
            },
        );
        true
    }

    /// A program moved data with a place. It becomes a line once the window is over and enough
    /// moved.
    pub fn moved(
        &mut self,
        now: Timestamp,
        program: &str,
        remote: Remote,
        received: u64,
        sent: u64,
    ) {
        self.open.add_bytes(program, remote.address, received, sent);
        self.tally.add(now, program, remote, received, sent);
    }

    /// The connections that are open now, the ones that moved the most data first (ADR-048).
    /// `usage_measured` is `false` when data per program is not measured.
    pub fn open_connections(&self, usage_measured: bool) -> Vec<OpenConnection> {
        self.open.rows(usage_measured)
    }

    /// Makes lines of what was added up, when the window is over. Returns how many were added.
    pub fn settle(&mut self, now: Timestamp) -> usize {
        let events = self.tally.take(now);
        let added = events.len();
        for event in events {
            self.add(now, event);
        }
        added
    }

    /// Forgets every line. The numbers go on, so a reader that asks for `after=<id>` is not
    /// confused.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.gate = Gate::default();
        self.tally = Tally::default();
    }

    /// The newest lines with an id above `after`, oldest first, at most [`LISTED`], with the words
    /// for each. `devices` names the devices.
    pub fn entries(&self, after: u64, devices: &[Device]) -> Vec<FeedEntry> {
        let newer = self.lines.iter().filter(|line| line.id > after);
        let skip = newer.clone().count().saturating_sub(LISTED);
        let names = Names::new(devices);
        newer
            .skip(skip)
            .map(|line| describe(line, &names))
            .collect()
    }

    fn add(&mut self, at: Timestamp, event: Event) {
        self.next_id += 1;
        if self.lines.len() >= KEPT {
            self.lines.pop_front();
        }
        self.lines.push_back(Logged {
            id: self.next_id,
            at,
            event,
        });
    }
}

/// Who a device is called, by its id and by an address it has.
struct Names<'a> {
    by_id: HashMap<i64, &'a str>,
    by_address: HashMap<IpAddr, i64>,
}

impl<'a> Names<'a> {
    fn new(devices: &'a [Device]) -> Self {
        Self {
            by_id: devices
                .iter()
                .map(|device| (device.id, device.name.as_str()))
                .collect(),
            by_address: clients_by_address(devices)
                .into_iter()
                .map(|(address, id)| (address, id.0))
                .collect(),
        }
    }

    fn device(&self, id: i64) -> String {
        self.by_id
            .get(&id)
            .map_or_else(|| "A device".to_owned(), |name| (*name).to_owned())
    }

    fn client(&self, address: IpAddr) -> String {
        self.by_address
            .get(&address.to_canonical())
            .map_or_else(|| "An unknown device".to_owned(), |id| self.device(*id))
    }
}

/// The words for a line.
fn describe(line: &Logged, names: &Names<'_>) -> FeedEntry {
    let mut entry = FeedEntry {
        id: line.id,
        at: line.at,
        kind: FeedKind::Connection,
        who: String::new(),
        text: String::new(),
        program: None,
        website: None,
        address: None,
        port: None,
        service: None,
        bytes: None,
    };
    match &line.event {
        Event::Opened {
            program,
            remote,
            port,
        } => {
            let service = port_words(*port);
            entry.who.clone_from(program);
            entry.text = format!(
                "{program} connected to {}{}.",
                remote.phrase(),
                service.map_or_else(String::new, |words| format!(" for {words}"))
            );
            entry.program = Some(program.clone());
            entry.website = website_of(remote);
            entry.address = Some(remote.address.to_string());
            entry.port = Some(*port);
            entry.service = service.map(str::to_owned);
        }
        Event::ProgramLookup { program, name } => {
            entry.kind = FeedKind::Lookup;
            entry.who.clone_from(program);
            entry.text = format!("{program} looked up {name}.");
            entry.program = Some(program.clone());
            entry.website = Some(name.clone());
        }
        Event::DeviceLookup {
            client,
            name,
            blocked,
        } => {
            let who = names.client(*client);
            entry.kind = if *blocked {
                FeedKind::Blocked
            } else {
                FeedKind::Lookup
            };
            entry.text = if *blocked {
                format!("{name} was blocked for {who}.")
            } else {
                format!("{who} looked up {name}.")
            };
            entry.who = who;
            entry.website = Some(name.clone());
            entry.address = Some(client.to_string());
        }
        Event::Moved {
            program,
            remote,
            received,
            sent,
        } => {
            entry.kind = FeedKind::Data;
            entry.who.clone_from(program);
            entry.text = moved_text(program, remote, *received, *sent);
            entry.program = Some(program.clone());
            entry.website = website_of(remote);
            entry.address = Some(remote.address.to_string());
            entry.bytes = Some(received.saturating_add(*sent));
        }
        Event::Presence { device, online } => {
            entry.kind = FeedKind::Device;
            let who = names.device(*device);
            entry.text = if *online {
                format!("{who} joined the network.")
            } else {
                format!("{who} left the network.")
            };
            entry.who = who;
        }
    }
    entry
}

fn website_of(remote: &Remote) -> Option<String> {
    (remote.kind == RemoteKind::Website).then(|| remote.name.clone())
}

fn moved_text(program: &str, remote: &Remote, received: u64, sent: u64) -> String {
    let place = remote.phrase();
    match (received > 0, sent > 0) {
        (true, true) => format!(
            "{program} moved {} with {place}: {} down, {} up.",
            plain::bytes(received.saturating_add(sent)),
            plain::bytes(received),
            plain::bytes(sent)
        ),
        (true, false) => format!(
            "{program} downloaded {} from {place}.",
            plain::bytes(received)
        ),
        _ => format!("{program} sent {} to {place}.", plain::bytes(sent)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::DeviceKind;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + seconds).unwrap()
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn connection(program: &str, address: &str, kind: RemoteKind, name: &str) -> Connection {
        Connection {
            program: program.to_owned(),
            process_id: 1,
            local_address: "192.168.1.57".to_owned(),
            local_port: 50_000,
            remote_address: address.to_owned(),
            remote_port: 443,
            remote_kind: kind,
            remote_name: name.to_owned(),
            service: None,
        }
    }

    fn website(program: &str, address: &str, name: &str) -> Connection {
        connection(program, address, RemoteKind::Website, name)
    }

    fn device(id: i64, name: &str, address: &str, online: bool) -> Device {
        Device {
            id,
            mac: format!("00:00:00:00:00:{id:02x}"),
            other_macs: vec![],
            name: name.to_owned(),
            user_name: None,
            discovered_name: None,
            model: None,
            vendor: None,
            kind: DeviceKind::Unknown,
            is_router: false,
            is_this_pc: false,
            uses_private_address: false,
            online,
            ips: vec![address.to_owned()],
            first_seen: at(0),
            last_seen: at(0),
            link: None,
        }
    }

    fn remote(name: &str, address: &str) -> Remote {
        Remote {
            name: name.to_owned(),
            kind: RemoteKind::Website,
            address: ip(address),
        }
    }

    fn texts(feed: &Feed, devices: &[Device]) -> Vec<String> {
        feed.entries(0, devices)
            .into_iter()
            .map(|entry| entry.text)
            .collect()
    }

    #[test]
    fn knows_what_the_common_ports_are_for() {
        assert_eq!(port_words(443), Some("secure web pages"));
        assert_eq!(port_words(25565), Some("Minecraft"));
        assert_eq!(port_words(49_999), None);
    }

    #[test]
    fn says_nothing_about_what_was_already_there_when_it_starts_looking() {
        let mut feed = Feed::new();
        let devices = [device(2, "Phone", "192.168.1.20", true)];
        let connections = [website("chrome", "1.1.1.1", "example.com")];

        let added = feed.observe(at(0), Some(&connections), &devices);

        assert_eq!(added, 0);
        assert_eq!(feed.latest_id(), 0);
    }

    #[test]
    fn does_not_mistake_the_first_reading_of_connections_for_news_when_devices_came_first() {
        let mut feed = Feed::new();
        let phone = device(2, "Phone", "192.168.1.20", true);
        // Devices are read before connections are.
        feed.observe(at(0), None, std::slice::from_ref(&phone));

        let added = feed.observe(
            at(2),
            Some(&[website("chrome", "1.1.1.1", "example.com")]),
            &[phone],
        );

        assert_eq!(added, 0);
    }

    #[test]
    fn tells_about_a_connection_that_opens_in_plain_words() {
        let mut feed = Feed::new();
        feed.observe(at(0), Some(&[]), &[]);

        feed.observe(
            at(2),
            Some(&[website("Chrome", "1.1.1.1", "youtube.com")]),
            &[],
        );

        let lines = feed.entries(0, &[]);
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].text,
            "Chrome connected to youtube.com for secure web pages."
        );
        assert_eq!(lines[0].kind, FeedKind::Connection);
        assert_eq!(lines[0].who, "Chrome");
        assert_eq!(lines[0].program.as_deref(), Some("Chrome"));
        assert_eq!(lines[0].website.as_deref(), Some("youtube.com"));
        assert_eq!(lines[0].address.as_deref(), Some("1.1.1.1"));
        assert_eq!(lines[0].port, Some(443));
        assert_eq!(lines[0].service.as_deref(), Some("secure web pages"));
    }

    #[test]
    fn names_the_other_side_honestly_when_it_is_not_known() {
        let mut feed = Feed::new();
        feed.observe(at(0), Some(&[]), &[]);
        let mut unnamed = connection("Chrome", "8.8.4.4", RemoteKind::Internet, "Internet");
        unnamed.remote_port = 50_123;
        let mut at_home = connection("Chrome", "192.168.1.9", RemoteKind::LocalUnknown, "?");
        at_home.remote_port = 8008;

        feed.observe(at(2), Some(&[unnamed, at_home]), &[]);

        assert_eq!(
            texts(&feed, &[]),
            [
                "Chrome connected to a server on the internet.",
                "Chrome connected to an unknown device on your network."
            ]
        );
    }

    #[test]
    fn does_not_tell_about_the_same_connection_twice() {
        let mut feed = Feed::new();
        feed.observe(at(0), Some(&[]), &[]);
        let same = [website("Chrome", "1.1.1.1", "youtube.com")];

        feed.observe(at(2), Some(&same), &[]);
        feed.observe(at(4), Some(&same), &[]);

        assert_eq!(feed.entries(0, &[]).len(), 1);
    }

    #[test]
    fn tells_again_after_a_minute_about_the_same_kind_of_connection() {
        let mut feed = Feed::new();
        feed.observe(at(0), Some(&[]), &[]);
        let mut another = website("Chrome", "1.1.1.1", "youtube.com");
        another.local_port = 50_001;

        feed.observe(
            at(2),
            Some(&[website("Chrome", "1.1.1.1", "youtube.com")]),
            &[],
        );
        feed.observe(
            at(10),
            Some(&[website("Chrome", "1.1.1.1", "youtube.com"), another.clone()]),
            &[],
        );
        assert_eq!(
            feed.entries(0, &[]).len(),
            1,
            "a second connection to the same place is not news within a minute"
        );

        feed.observe(at(70), Some(&[]), &[]);
        feed.observe(at(80), Some(&[another]), &[]);
        assert_eq!(feed.entries(0, &[]).len(), 2);
    }

    #[test]
    fn tells_about_a_device_that_joins_and_leaves() {
        let mut feed = Feed::new();
        let mut phone = device(2, "Anna's phone", "192.168.1.20", false);
        feed.observe(at(0), Some(&[]), &[phone.clone()]);

        phone.online = true;
        feed.observe(at(2), Some(&[]), &[phone.clone()]);
        phone.online = false;
        feed.observe(at(4), Some(&[]), &[phone.clone()]);

        assert_eq!(
            texts(&feed, &[phone]),
            [
                "Anna's phone joined the network.",
                "Anna's phone left the network."
            ]
        );
    }

    #[test]
    fn tells_about_a_device_that_is_new_and_online_but_not_about_this_pc() {
        let mut feed = Feed::new();
        feed.observe(at(0), Some(&[]), &[]);
        let mut this_pc = device(1, "This PC", "192.168.1.57", true);
        this_pc.is_this_pc = true;
        let tv = device(3, "Living room TV", "192.168.1.30", true);

        feed.observe(at(2), Some(&[]), &[this_pc.clone(), tv.clone()]);

        assert_eq!(
            texts(&feed, &[this_pc, tv]),
            ["Living room TV joined the network."]
        );
    }

    #[test]
    fn tells_about_a_program_lookup_once_in_half_a_minute() {
        let mut feed = Feed::new();

        assert!(feed.program_lookup(at(0), "Chrome", "youtube.com"));
        assert!(!feed.program_lookup(at(5), "Chrome", "youtube.com"));
        assert!(feed.program_lookup(at(5), "Chrome", "google.com"));
        assert!(feed.program_lookup(at(31), "Chrome", "youtube.com"));

        assert_eq!(
            texts(&feed, &[]),
            [
                "Chrome looked up youtube.com.",
                "Chrome looked up google.com.",
                "Chrome looked up youtube.com."
            ]
        );
    }

    #[test]
    fn names_the_device_that_looked_up_a_website_and_says_when_it_was_blocked() {
        let mut feed = Feed::new();
        let devices = [device(2, "Anna's phone", "192.168.1.20", true)];

        feed.device_lookup(at(0), ip("192.168.1.20"), "tiktok.com", false);
        feed.device_lookup(at(1), ip("192.168.1.20"), "ads.example.com", true);
        feed.device_lookup(at(2), ip("192.168.1.99"), "example.com", false);

        let lines = feed.entries(0, &devices);
        assert_eq!(lines[0].text, "Anna's phone looked up tiktok.com.");
        assert_eq!(lines[0].kind, FeedKind::Lookup);
        assert_eq!(
            lines[1].text,
            "ads.example.com was blocked for Anna's phone."
        );
        assert_eq!(lines[1].kind, FeedKind::Blocked);
        assert_eq!(lines[1].who, "Anna's phone");
        assert_eq!(lines[2].text, "An unknown device looked up example.com.");
        assert_eq!(lines[2].address.as_deref(), Some("192.168.1.99"));
    }

    #[test]
    fn follows_a_device_that_was_renamed_when_the_lines_are_read() {
        let mut feed = Feed::new();
        feed.device_lookup(at(0), ip("192.168.1.20"), "tiktok.com", false);

        let before = [device(2, "Device 20", "192.168.1.20", true)];
        let after = [device(2, "Anna's phone", "192.168.1.20", true)];

        assert_eq!(feed.entries(0, &before)[0].who, "Device 20");
        assert_eq!(feed.entries(0, &after)[0].who, "Anna's phone");
    }

    #[test]
    fn tells_a_device_lookup_again_after_ten_seconds_and_a_blocked_one_apart_from_an_allowed_one() {
        let mut feed = Feed::new();
        let client = ip("192.168.1.20");

        assert!(feed.device_lookup(at(0), client, "x.com", false));
        assert!(!feed.device_lookup(at(9), client, "x.com", false));
        assert!(feed.device_lookup(at(9), client, "x.com", true));
        assert!(feed.device_lookup(at(11), client, "x.com", false));
    }

    #[test]
    fn adds_up_data_for_ten_seconds_and_makes_one_line_of_it() {
        let mut feed = Feed::new();
        let place = remote("youtube.com", "1.1.1.1");

        feed.moved(at(0), "Chrome", place.clone(), 1_200_000, 20_000);
        assert_eq!(feed.settle(at(5)), 0, "the window is not over");
        feed.moved(at(6), "Chrome", place, 2_000_000, 0);
        assert_eq!(feed.settle(at(10)), 1);

        let lines = feed.entries(0, &[]);
        assert_eq!(
            lines[0].text,
            "Chrome moved 3.2 MB with youtube.com: 3.2 MB down, 20.0 KB up."
        );
        assert_eq!(lines[0].kind, FeedKind::Data);
        assert_eq!(lines[0].bytes, Some(3_220_000));
    }

    #[test]
    fn says_download_or_upload_when_only_one_way_moved() {
        let mut feed = Feed::new();
        feed.moved(
            at(0),
            "Chrome",
            remote("youtube.com", "1.1.1.1"),
            5_000_000,
            0,
        );
        feed.moved(
            at(0),
            "Dropbox",
            remote("dropbox.com", "2.2.2.2"),
            0,
            4_000_000,
        );
        feed.settle(at(10));

        assert_eq!(
            texts(&feed, &[]),
            [
                "Chrome downloaded 5.0 MB from youtube.com.",
                "Dropbox sent 4.0 MB to dropbox.com."
            ]
        );
    }

    #[test]
    fn leaves_out_data_that_is_too_little_to_be_news() {
        let mut feed = Feed::new();
        feed.moved(
            at(0),
            "Chrome",
            remote("youtube.com", "1.1.1.1"),
            50_000,
            10_000,
        );

        assert_eq!(feed.settle(at(10)), 0);
        assert!(feed.entries(0, &[]).is_empty());
    }

    #[test]
    fn keeps_two_places_of_one_program_apart() {
        let mut feed = Feed::new();
        feed.moved(
            at(0),
            "Chrome",
            remote("youtube.com", "1.1.1.1"),
            3_000_000,
            0,
        );
        feed.moved(
            at(1),
            "Chrome",
            remote("google.com", "2.2.2.2"),
            1_000_000,
            0,
        );
        feed.settle(at(10));

        assert_eq!(
            texts(&feed, &[]),
            [
                "Chrome downloaded 3.0 MB from youtube.com.",
                "Chrome downloaded 1.0 MB from google.com."
            ],
            "the busiest first"
        );
    }

    #[test]
    fn keeps_the_newest_lines_only() {
        let mut feed = Feed::new();
        for number in 0..KEPT + 5 {
            feed.program_lookup(at(0), "Chrome", &format!("site{number}.com"));
        }

        let all = feed.entries(0, &[]);

        assert_eq!(feed.latest_id(), u64::try_from(KEPT + 5).unwrap());
        assert_eq!(all.len(), LISTED);
        assert_eq!(all.last().map(|line| line.id), Some(feed.latest_id()));
        assert_eq!(
            all[0].id,
            feed.latest_id() - u64::try_from(LISTED).unwrap() + 1
        );
    }

    #[test]
    fn gives_only_the_lines_after_the_one_the_reader_has() {
        let mut feed = Feed::new();
        feed.program_lookup(at(0), "Chrome", "a.com");
        feed.program_lookup(at(0), "Chrome", "b.com");
        feed.program_lookup(at(0), "Chrome", "c.com");

        let newer = feed.entries(1, &[]);

        assert_eq!(newer.iter().map(|line| line.id).collect::<Vec<_>>(), [2, 3]);
        assert!(feed.entries(3, &[]).is_empty());
    }

    #[test]
    fn forgets_every_line_but_goes_on_counting() {
        let mut feed = Feed::new();
        feed.program_lookup(at(0), "Chrome", "a.com");
        feed.moved(at(0), "Chrome", remote("a.com", "1.1.1.1"), 5_000_000, 0);

        feed.clear();
        feed.settle(at(20));
        feed.program_lookup(at(21), "Chrome", "a.com");

        let lines = feed.entries(0, &[]);
        assert_eq!(lines.len(), 1, "what was added up is gone too");
        assert_eq!(lines[0].id, 2);
    }

    #[test]
    fn does_not_stop_telling_when_the_clock_goes_backwards() {
        let mut feed = Feed::new();
        assert!(feed.program_lookup(at(100), "Chrome", "a.com"));

        assert!(feed.program_lookup(at(0), "Chrome", "a.com"));
    }
}
