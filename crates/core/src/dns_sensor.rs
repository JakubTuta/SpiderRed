//! The rules of the DNS sensor (ADR-027): who may ask this PC, where a lookup goes, and which
//! lookups are counted.
//!
//! Nothing here touches a socket. The server task moves bytes; this module decides.

use std::collections::{BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::LazyLock;
use std::time::Duration;

use jiff::Timestamp;

use crate::api::{Device, DeviceRef, DnsCoverage, DnsSensorChecks};
use crate::discovery::in_own_subnet;
use crate::filter::NameSet;
use crate::model::{DeviceId, IpScope, ip_scope};
use crate::net_source::{HostFacts, RawNetwork};

/// A reserved name (RFC 6761) that never reaches a real website. SpiderRed asks its own listener
/// for it to see whether the sensor answers. It is never counted.
pub const SELF_TEST_NAME: &str = "spiderred-check.invalid";

/// Most name servers a lookup is passed on to.
const MAX_UPSTREAMS: usize = 4;

/// Most lookups that wait for an answer at the same time.
pub(crate) const MAX_IN_FLIGHT: usize = 256;

/// Most lookups of one device that wait for an answer at the same time.
pub(crate) const MAX_PER_CLIENT: usize = 32;

/// Most pairs of device and name kept per minute. Further pairs only count in the total.
pub(crate) const MAX_PAIRS_PER_MINUTE: usize = 500;

/// Most devices remembered as "asked lately".
const MAX_RECENT_CLIENTS: usize = 256;

/// The longest name on the wire, without the dots at the ends (RFC 1035).
const MAX_NAME_CHARS: usize = 253;

/// Names of public name servers that offer encrypted lookups, one per line, `#` for comments.
const ENCRYPTED_DNS_DATA: &str = include_str!("../data/encrypted_dns.tsv");

/// The name servers a lookup is passed on to, in the order they are tried.
///
/// These are the IPv4 name servers this PC is given, without this PC's own addresses: once the
/// router hands out this PC as the name server, this PC would otherwise ask itself. When none is
/// left, the router is used. Empty when the PC is offline or has nothing to ask.
pub fn upstreams(net: &RawNetwork) -> Vec<Ipv4Addr> {
    let own = own_ipv4(net);
    let usable = |ip: &Ipv4Addr| {
        !own.contains(ip) && matches!(ip_scope(IpAddr::V4(*ip)), IpScope::Lan | IpScope::Internet)
    };
    let mut chosen: Vec<Ipv4Addr> = Vec::new();
    for ip in v4_only(&net.dns_servers).filter(usable) {
        if !chosen.contains(&ip) && chosen.len() < MAX_UPSTREAMS {
            chosen.push(ip);
        }
    }
    if chosen.is_empty() {
        chosen.extend(v4_only(&net.gateways).find(usable));
    }
    chosen
}

/// The address the sensor listens on: this PC's first private IPv4 address. `None` when this PC
/// has none (offline, or only a link-local address).
pub fn listen_address(net: &RawNetwork) -> Option<Ipv4Addr> {
    own_ipv4(net).into_iter().find(Ipv4Addr::is_private)
}

/// The address to set as the backup name server: the router. `None` without an IPv4 router.
pub fn backup_address(net: &RawNetwork) -> Option<Ipv4Addr> {
    let own = own_ipv4(net);
    v4_only(&net.gateways).find(|ip| !own.contains(ip))
}

/// What the health page warns about, from this PC's network and what Windows says about the PC.
pub fn checks(net: Option<&RawNetwork>, facts: &HostFacts) -> DnsSensorChecks {
    let (mut pc_uses_itself, mut backup_name_server, mut ipv6_name_server) = (None, None, None);
    if let Some(net) = net {
        let own = own_ipv4(net);
        let others: Vec<Ipv4Addr> = v4_only(&net.dns_servers)
            .filter(|ip| !own.contains(ip))
            .collect();
        let uses_itself = v4_only(&net.dns_servers).any(|ip| own.contains(&ip));
        pc_uses_itself = Some(uses_itself);
        backup_name_server = uses_itself.then_some(!others.is_empty());
        ipv6_name_server = Some(
            net.dns_servers
                .iter()
                .any(|ip| matches!(ip.to_canonical(), IpAddr::V6(_))),
        );
    }
    DnsSensorChecks {
        pc_uses_itself,
        backup_name_server,
        address_from_router: facts.address_from_router,
        network_is_public: facts.network_is_public,
        has_battery: facts.has_battery,
        // Any idle time shorter than a minute still counts as one minute: 0 means never.
        sleeps_after_minutes: facts
            .sleep_after
            .map(|after| u32::try_from(after.as_secs().div_ceil(60)).unwrap_or(u32::MAX)),
        ipv6_name_server,
    }
}

/// Whether a lookup from `source` is answered.
///
/// Only this PC (by any of its addresses, also loopback) and the other devices of its own
/// private subnet may ask, so the PC never
/// becomes an open resolver for the internet. A name server this PC passes lookups to is
/// refused too: if it asks back, the router was told to use this PC and this PC was told to use
/// the router, and the lookup would go round forever.
pub fn may_ask(source: IpAddr, net: &RawNetwork, upstreams: &[Ipv4Addr]) -> bool {
    let IpAddr::V4(source) = source.to_canonical() else {
        return false;
    };
    if upstreams.contains(&source) {
        return false;
    }
    source.is_loopback() || own_ipv4(net).contains(&source) || in_own_subnet(source, net)
}

/// The name of a lookup in the form that is counted: lower case, without the closing dot.
///
/// `None` for a name that is only counted in the total: one without a dot (a lookup on the
/// home network itself), a reverse lookup (`*.arpa`), the self-test, and anything with
/// characters a website name does not have.
pub(crate) fn countable_name(raw: &str) -> Option<String> {
    let name = raw.trim_end_matches('.').to_ascii_lowercase();
    let valid = !name.is_empty()
        && name.len() <= MAX_NAME_CHARS
        && name.contains('.')
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    // The name is lower case here. `arpa` is the last label of every reverse lookup.
    let reserved = name == SELF_TEST_NAME || name.rsplit('.').next() == Some("arpa");
    (valid && !reserved).then_some(name)
}

/// Whether `name` is (a part of) a public name server that offers encrypted lookups. A device
/// that looks one up may send its lookups around the sensor.
pub fn is_encrypted_dns_name(name: &str) -> bool {
    ENCRYPTED_DNS.covers(name)
}

static ENCRYPTED_DNS: LazyLock<NameSet> = LazyLock::new(|| NameSet::from_data(ENCRYPTED_DNS_DATA));

/// One pair of device and name, and how often it was asked in the minute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookupCount {
    /// The device that asked, by the address it asked from.
    pub client: IpAddr,
    /// The name, as [`countable_name`] gives it.
    pub name: String,
    /// How many lookups.
    pub count: u32,
    /// How many of them a rule or a block list answered with "no".
    pub blocked: u32,
}

/// What a tally holds when it is emptied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LookupBatch {
    /// Every lookup that was answered or tried, also the ones that are not listed by name.
    pub total: u64,
    /// How many of `total` a rule or a block list answered with "no".
    pub blocked: u64,
    /// The pairs of device and name, sorted by device and name.
    pub counts: Vec<LookupCount>,
    /// How long the sensor was listening, in milliseconds. A minute with no lookups still says
    /// that nobody asked, which is not the same as "not measured".
    pub measured_ms: u64,
}

impl LookupBatch {
    /// Whether nothing was asked and nothing was measured.
    pub fn is_empty(&self) -> bool {
        self.total == 0 && self.measured_ms == 0
    }
}

/// Counts the lookups of one stretch of time, normally one minute.
///
/// It keeps counts and nothing else: no times, no addresses that came back. Names are never
/// logged.
#[derive(Debug, Default)]
pub struct LookupTally {
    total: u64,
    blocked: u64,
    measured_ms: u64,
    /// How often, and how often of that blocked.
    counts: HashMap<(IpAddr, String), (u32, u32)>,
    recent: HashMap<IpAddr, Timestamp>,
}

impl LookupTally {
    /// An empty tally.
    pub fn new() -> Self {
        Self::default()
    }

    /// Counts one lookup of `raw_name` from `client`. The self-test is ignored.
    pub fn record(&mut self, client: IpAddr, raw_name: &str, now: Timestamp) {
        self.count(client, raw_name, now, false);
    }

    /// Counts one lookup that a rule or a block list answered with "no".
    pub fn record_blocked(&mut self, client: IpAddr, raw_name: &str, now: Timestamp) {
        self.count(client, raw_name, now, true);
    }

    fn count(&mut self, client: IpAddr, raw_name: &str, now: Timestamp, blocked: bool) {
        if raw_name
            .trim_end_matches('.')
            .eq_ignore_ascii_case(SELF_TEST_NAME)
        {
            return;
        }
        let client = client.to_canonical();
        self.total = self.total.saturating_add(1);
        self.blocked = self.blocked.saturating_add(u64::from(blocked));
        self.remember(client, now);
        let Some(name) = countable_name(raw_name) else {
            return;
        };
        let key = (client, name);
        let more = (1, u32::from(blocked));
        if let Some(count) = self.counts.get_mut(&key) {
            count.0 = count.0.saturating_add(more.0);
            count.1 = count.1.saturating_add(more.1);
        } else if self.counts.len() < MAX_PAIRS_PER_MINUTE {
            self.counts.insert(key, more);
        }
    }

    /// The sensor was listening for `elapsed` more.
    pub fn add_measured(&mut self, elapsed: Duration) {
        let ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        self.measured_ms = self.measured_ms.saturating_add(ms);
    }

    /// Takes what was counted and starts again. Who asked lately is kept.
    pub fn drain(&mut self) -> LookupBatch {
        let mut counts: Vec<LookupCount> = self
            .counts
            .drain()
            .map(|((client, name), (count, blocked))| LookupCount {
                client,
                name,
                count,
                blocked,
            })
            .collect();
        counts.sort_by(|a, b| (a.client, &a.name).cmp(&(b.client, &b.name)));
        LookupBatch {
            total: std::mem::take(&mut self.total),
            blocked: std::mem::take(&mut self.blocked),
            counts,
            measured_ms: std::mem::take(&mut self.measured_ms),
        }
    }

    /// The devices that asked lately and when, newest first.
    pub fn recent_clients(&self) -> Vec<(IpAddr, Timestamp)> {
        let mut recent: Vec<_> = self.recent.iter().map(|(ip, at)| (*ip, *at)).collect();
        recent.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        recent
    }

    fn remember(&mut self, client: IpAddr, now: Timestamp) {
        if self.recent.len() >= MAX_RECENT_CLIENTS
            && !self.recent.contains_key(&client)
            && let Some(oldest) = self
                .recent
                .iter()
                .min_by_key(|(_, at)| **at)
                .map(|(ip, _)| *ip)
        {
            self.recent.remove(&oldest);
        }
        self.recent.insert(client, now);
    }
}

/// Which devices ask through the sensor, from who asked in the last 24 hours.
///
/// `asked` holds the devices that asked for anything, `encrypted` those that asked for the name
/// of an encrypted-name-lookup service ([`is_encrypted_dns_name`]). The router and this PC are
/// left out: they do not tell whether the other devices use the sensor.
pub fn coverage(
    devices: &[Device],
    asked: &BTreeSet<DeviceId>,
    encrypted: &BTreeSet<DeviceId>,
    measured_seconds: u64,
) -> DnsCoverage {
    let others: Vec<&Device> = devices
        .iter()
        .filter(|device| !device.is_router && !device.is_this_pc)
        .collect();
    let list = |wanted: &dyn Fn(&Device) -> bool| -> Vec<DeviceRef> {
        let mut found: Vec<DeviceRef> = others
            .iter()
            .filter(|device| wanted(device))
            .map(|device| DeviceRef {
                id: device.id,
                name: device.name.clone(),
                kind: device.kind,
            })
            .collect();
        found.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
        found
    };
    let using = list(&|device| device.online && asked.contains(&DeviceId(device.id)));
    let not_using = list(&|device| device.online && !asked.contains(&DeviceId(device.id)));
    DnsCoverage {
        devices_online: u32::try_from(using.len() + not_using.len()).unwrap_or(u32::MAX),
        using,
        not_using,
        encrypted_dns: list(&|device| encrypted.contains(&DeviceId(device.id))),
        measured_seconds,
    }
}

/// Most TCP connections open at the same time.
pub const MAX_TCP_CONNECTIONS: usize = 16;

/// Most TCP connections of one device open at the same time.
pub const MAX_TCP_PER_CLIENT: usize = 4;

/// How many lookups wait for an answer, or how many connections are open, in total and per device.
///
/// When a limit is reached the lookup is answered with "server failure" at once, so a device
/// goes to its backup name server and one noisy device cannot use up the sensor.
#[derive(Debug)]
pub struct InFlight {
    total: usize,
    per_client: HashMap<IpAddr, usize>,
    max_total: usize,
    max_per_client: usize,
}

impl Default for InFlight {
    fn default() -> Self {
        Self::new()
    }
}

impl InFlight {
    /// Nothing waits. The limits are those of lookups: [`MAX_IN_FLIGHT`] and [`MAX_PER_CLIENT`].
    pub fn new() -> Self {
        Self::with_limits(MAX_IN_FLIGHT, MAX_PER_CLIENT)
    }

    /// Nothing waits, and at most `max_total` places are taken, `max_per_client` by one device.
    pub fn with_limits(max_total: usize, max_per_client: usize) -> Self {
        Self {
            total: 0,
            per_client: HashMap::new(),
            max_total,
            max_per_client,
        }
    }

    /// Takes a place for a lookup from `client`. `false` when a limit is reached.
    pub fn try_start(&mut self, client: IpAddr) -> bool {
        let client = client.to_canonical();
        let of_client = self.per_client.get(&client).copied().unwrap_or(0);
        if self.total >= self.max_total || of_client >= self.max_per_client {
            return false;
        }
        self.total += 1;
        self.per_client.insert(client, of_client + 1);
        true
    }

    /// Gives the place back.
    pub fn finish(&mut self, client: IpAddr) {
        let client = client.to_canonical();
        self.total = self.total.saturating_sub(1);
        match self.per_client.get_mut(&client) {
            Some(count) if *count > 1 => *count -= 1,
            Some(_) => {
                self.per_client.remove(&client);
            }
            None => {}
        }
    }

    /// How many lookups wait.
    pub fn len(&self) -> usize {
        self.total
    }

    /// Whether no lookup waits.
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }
}

fn own_ipv4(net: &RawNetwork) -> Vec<Ipv4Addr> {
    v4_only(&net.local_ips).collect()
}

fn v4_only(addresses: &[IpAddr]) -> impl Iterator<Item = Ipv4Addr> + '_ {
    addresses.iter().filter_map(|ip| match ip.to_canonical() {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(_) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{AdapterKind, DeviceKind};
    use crate::model::MacAddress;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap()
    }

    fn device(id: i64, name: &str, ips: &[&str], online: bool) -> Device {
        Device {
            id,
            mac: format!("02:00:00:00:00:{id:02x}"),
            other_macs: Vec::new(),
            name: name.to_owned(),
            user_name: None,
            discovered_name: None,
            model: None,
            vendor: None,
            kind: DeviceKind::Phone,
            is_router: false,
            is_this_pc: false,
            uses_private_address: false,
            online,
            ips: ips.iter().map(|text| (*text).to_owned()).collect(),
            first_seen: at(0),
            last_seen: at(0),
            link: None,
        }
    }

    fn net(dns: &[&str]) -> RawNetwork {
        RawNetwork {
            interface_index: 1,
            adapter_name: "Ethernet".to_owned(),
            adapter_description: String::new(),
            kind: AdapterKind::Ethernet,
            mac: MacAddress::new([2, 0, 0, 0, 0, 1]),
            local_ips: vec![ip("192.168.1.57"), ip("fe80::1")],
            ipv4_prefix_len: Some(24),
            gateways: vec![ip("192.168.1.1")],
            dns_servers: dns.iter().map(|text| ip(text)).collect(),
            ipv6_prefixes: Vec::new(),
        }
    }

    #[test]
    fn uses_the_name_servers_of_this_pc_in_order() {
        let net = net(&["192.168.1.1", "1.1.1.1"]);
        assert_eq!(
            upstreams(&net),
            vec![Ipv4Addr::new(192, 168, 1, 1), Ipv4Addr::new(1, 1, 1, 1)]
        );
    }

    #[test]
    fn leaves_out_this_pc_itself_and_what_cannot_answer() {
        let net = net(&[
            "192.168.1.57",
            "127.0.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "fe80::1",
            "1.1.1.1",
            "1.1.1.1",
        ]);
        assert_eq!(upstreams(&net), vec![Ipv4Addr::new(1, 1, 1, 1)]);
    }

    #[test]
    fn falls_back_to_the_router_when_only_this_pc_is_left() {
        let net = net(&["192.168.1.57"]);
        assert_eq!(upstreams(&net), vec![Ipv4Addr::new(192, 168, 1, 1)]);
    }

    #[test]
    fn has_no_upstream_without_a_name_server_or_router() {
        let mut net = net(&["192.168.1.57"]);
        net.gateways.clear();
        assert!(upstreams(&net).is_empty());
    }

    #[test]
    fn keeps_at_most_four_upstreams() {
        let net = net(&["1.1.1.1", "1.0.0.1", "8.8.8.8", "8.8.4.4", "9.9.9.9"]);
        assert_eq!(upstreams(&net).len(), MAX_UPSTREAMS);
    }

    #[test]
    fn answers_this_pc_and_the_own_subnet_only() {
        let net = net(&["192.168.1.1"]);
        let up = upstreams(&net);
        assert!(may_ask(ip("192.168.1.57"), &net, &up), "this PC");
        assert!(may_ask(ip("192.168.1.23"), &net, &up), "a phone");
        assert!(may_ask(ip("::ffff:192.168.1.23"), &net, &up), "mapped form");
        assert!(!may_ask(ip("192.168.2.23"), &net, &up), "another subnet");
        assert!(!may_ask(ip("8.8.8.8"), &net, &up), "the internet");
        assert!(!may_ask(ip("fe80::2"), &net, &up), "IPv6 is not answered");
    }

    #[test]
    fn answers_a_device_of_a_wide_subnet_outside_the_pcs_own_slash_24() {
        let mut net = net(&["10.20.0.1"]);
        net.local_ips = vec![ip("10.20.30.40")];
        net.ipv4_prefix_len = Some(16);
        let up = upstreams(&net);
        assert!(
            may_ask(ip("10.20.99.7"), &net, &up),
            "same /16, another /24"
        );
        assert!(!may_ask(ip("10.21.0.7"), &net, &up), "another /16");
    }

    #[test]
    fn answers_this_pc_when_it_asks_through_loopback() {
        let net = net(&["192.168.1.1"]);
        assert!(may_ask(ip("127.0.0.1"), &net, &upstreams(&net)));
    }

    #[test]
    fn listens_on_the_first_private_address() {
        assert_eq!(
            listen_address(&net(&[])),
            Some(Ipv4Addr::new(192, 168, 1, 57))
        );
        let mut offline = net(&[]);
        offline.local_ips = vec![ip("169.254.3.4"), ip("fe80::1")];
        assert_eq!(
            listen_address(&offline),
            None,
            "link-local is no home address"
        );
        offline.local_ips = vec![ip("8.8.4.4")];
        assert_eq!(
            listen_address(&offline),
            None,
            "a public address is not one either"
        );
    }

    #[test]
    fn suggests_the_router_as_the_backup() {
        assert_eq!(
            backup_address(&net(&[])),
            Some(Ipv4Addr::new(192, 168, 1, 1))
        );
        let mut no_router = net(&[]);
        no_router.gateways.clear();
        assert_eq!(backup_address(&no_router), None);
    }

    #[test]
    fn says_what_the_name_server_list_shows() {
        let facts = HostFacts::default();
        let both = checks(Some(&net(&["192.168.1.57", "192.168.1.1"])), &facts);
        assert_eq!(both.pc_uses_itself, Some(true));
        assert_eq!(both.backup_name_server, Some(true));
        assert_eq!(both.ipv6_name_server, Some(false));

        let alone = checks(Some(&net(&["192.168.1.57"])), &facts);
        assert_eq!(
            alone.backup_name_server,
            Some(false),
            "no backup behind this PC"
        );

        let other = checks(Some(&net(&["192.168.1.1", "fd00::1"])), &facts);
        assert_eq!(other.pc_uses_itself, Some(false));
        assert_eq!(
            other.backup_name_server, None,
            "cannot tell what devices are given"
        );
        assert_eq!(other.ipv6_name_server, Some(true));

        let offline = checks(None, &facts);
        assert_eq!(offline, DnsSensorChecks::default());
    }

    #[test]
    fn passes_on_what_windows_says_about_this_pc() {
        let facts = HostFacts {
            has_battery: Some(true),
            sleep_after: Some(std::time::Duration::from_mins(20)),
            network_is_public: Some(false),
            address_from_router: Some(true),
        };
        let checks = checks(None, &facts);
        assert_eq!(checks.has_battery, Some(true));
        assert_eq!(checks.sleeps_after_minutes, Some(20));
        assert_eq!(checks.network_is_public, Some(false));
        assert_eq!(checks.address_from_router, Some(true));
    }

    #[test]
    fn rounds_a_short_sleep_timer_up_and_keeps_never_as_zero() {
        let minutes = |secs| {
            checks(
                None,
                &HostFacts {
                    sleep_after: Some(std::time::Duration::from_secs(secs)),
                    ..HostFacts::default()
                },
            )
            .sleeps_after_minutes
        };
        assert_eq!(minutes(0), Some(0), "never");
        assert_eq!(minutes(30), Some(1));
        assert_eq!(minutes(61), Some(2));
    }

    #[test]
    fn refuses_a_name_server_that_asks_back() {
        let net = net(&["192.168.1.1"]);
        let up = upstreams(&net);
        assert!(!may_ask(ip("192.168.1.1"), &net, &up));
    }

    #[test]
    fn answers_nobody_without_a_private_network() {
        let mut net = net(&["1.1.1.1"]);
        net.local_ips = vec![ip("8.8.4.4")];
        net.ipv4_prefix_len = Some(24);
        assert!(!may_ask(ip("8.8.4.5"), &net, &[]));
    }

    #[test]
    fn cleans_names_that_are_counted() {
        assert_eq!(
            countable_name("WWW.Example.COM."),
            Some("www.example.com".to_owned())
        );
        assert_eq!(
            countable_name("_dmarc.example.com"),
            Some("_dmarc.example.com".to_owned())
        );
    }

    #[test]
    fn counts_only_the_total_for_names_that_are_not_websites() {
        assert_eq!(countable_name(""), None);
        assert_eq!(countable_name("printer"), None, "no dot");
        assert_eq!(countable_name("4.1.168.192.in-addr.arpa"), None);
        assert_eq!(countable_name("ip6.arpa"), None);
        assert_eq!(countable_name(SELF_TEST_NAME), None);
        assert_eq!(countable_name("a..b"), None);
        assert_eq!(countable_name(".example.com"), None);
        assert_eq!(countable_name("exa mple.com"), None);
        assert_eq!(countable_name("ex\u{e4}mple.com"), None);
        assert_eq!(countable_name(&format!("{}.com", "a".repeat(260))), None);
    }

    #[test]
    fn knows_names_of_encrypted_name_servers() {
        assert!(is_encrypted_dns_name("dns.google"));
        assert!(is_encrypted_dns_name("MOZILLA.CLOUDFLARE-DNS.COM."));
        assert!(is_encrypted_dns_name("abc.dns.nextdns.io"));
        assert!(!is_encrypted_dns_name("notdns.google"));
        assert!(!is_encrypted_dns_name("google.com"));
    }

    #[test]
    fn keeps_the_encrypted_name_list_in_good_form() {
        let mut seen = std::collections::HashSet::new();
        let names = ENCRYPTED_DNS_DATA
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'));
        for name in names {
            assert!(name.contains('.'), "{name} has no dot");
            assert_eq!(name, name.to_ascii_lowercase(), "{name} is not lower case");
            assert!(!name.ends_with('.'), "{name} ends with a dot");
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')),
                "{name} has a strange character"
            );
            assert!(seen.insert(name), "{name} is listed twice");
        }
        assert!(!seen.is_empty());
    }

    #[test]
    fn counts_how_many_of_the_lookups_were_blocked() {
        let mut tally = LookupTally::new();
        let phone = ip("192.168.1.23");
        tally.record(phone, "ads.example.com", at(1));
        tally.record_blocked(phone, "ADS.example.com.", at(2));
        tally.record_blocked(phone, "ads.example.com", at(3));
        tally.record_blocked(phone, "printer", at(4));
        tally.record(phone, "Spiderred-Check.invalid.", at(5));
        let batch = tally.drain();
        assert_eq!((batch.total, batch.blocked), (4, 3));
        assert_eq!(
            batch.counts,
            vec![LookupCount {
                client: phone,
                name: "ads.example.com".to_owned(),
                count: 3,
                blocked: 2,
            }],
            "a name that cannot be listed is still in the totals"
        );
        assert_eq!(tally.drain().blocked, 0, "drained once");
    }

    #[test]
    fn counts_each_pair_of_device_and_name() {
        let mut tally = LookupTally::new();
        let phone = ip("192.168.1.23");
        let tv = ip("192.168.1.24");
        tally.record(phone, "example.com", at(1));
        tally.record(phone, "EXAMPLE.com.", at(2));
        tally.record(tv, "example.com", at(3));
        tally.record(phone, "printer", at(4));
        let batch = tally.drain();
        assert_eq!(batch.total, 4);
        assert_eq!(
            batch.counts,
            vec![
                LookupCount {
                    client: phone,
                    name: "example.com".to_owned(),
                    count: 2,
                    blocked: 0,
                },
                LookupCount {
                    client: tv,
                    name: "example.com".to_owned(),
                    count: 1,
                    blocked: 0,
                },
            ]
        );
        assert!(tally.drain().is_empty(), "drained once");
    }

    #[test]
    fn does_not_count_the_self_test() {
        let mut tally = LookupTally::new();
        tally.record(ip("192.168.1.57"), "Spiderred-Check.invalid.", at(1));
        assert!(tally.drain().is_empty());
        assert!(tally.recent_clients().is_empty());
    }

    #[test]
    fn counts_the_total_for_reverse_lookups_without_naming_them() {
        let mut tally = LookupTally::new();
        tally.record(ip("192.168.1.23"), "30.1.168.192.in-addr.arpa", at(1));
        let batch = tally.drain();
        assert_eq!(batch.total, 1);
        assert!(batch.counts.is_empty());
    }

    #[test]
    fn stops_naming_new_pairs_at_the_limit_but_keeps_counting_them() {
        let mut tally = LookupTally::new();
        let phone = ip("192.168.1.23");
        for n in 0..MAX_PAIRS_PER_MINUTE + 10 {
            tally.record(phone, &format!("site{n}.example.com"), at(1));
        }
        tally.record(phone, "site0.example.com", at(2));
        let batch = tally.drain();
        assert_eq!(batch.total, (MAX_PAIRS_PER_MINUTE + 11) as u64);
        assert_eq!(batch.counts.len(), MAX_PAIRS_PER_MINUTE);
        let first = batch
            .counts
            .iter()
            .find(|pair| pair.name == "site0.example.com")
            .unwrap();
        assert_eq!(
            first.count, 2,
            "a pair that is already listed keeps counting"
        );
    }

    #[test]
    fn remembers_who_asked_lately_after_a_drain() {
        let mut tally = LookupTally::new();
        tally.record(ip("192.168.1.23"), "example.com", at(10));
        tally.record(ip("192.168.1.24"), "example.com", at(20));
        tally.drain();
        assert_eq!(
            tally.recent_clients(),
            vec![(ip("192.168.1.24"), at(20)), (ip("192.168.1.23"), at(10))]
        );
    }

    #[test]
    fn forgets_the_oldest_device_when_too_many_asked() {
        let mut tally = LookupTally::new();
        for n in 0..=MAX_RECENT_CLIENTS {
            let client = IpAddr::V4(Ipv4Addr::new(
                10,
                0,
                u8::try_from(n / 200).unwrap(),
                u8::try_from(n % 200).unwrap(),
            ));
            tally.record(client, "example.com", at(i64::try_from(n).unwrap()));
        }
        let recent = tally.recent_clients();
        assert_eq!(recent.len(), MAX_RECENT_CLIENTS);
        assert!(
            !recent.iter().any(|(_, when)| *when == at(0)),
            "the oldest went"
        );
    }

    #[test]
    fn keeps_the_time_it_listened_apart_from_the_lookups() {
        let mut tally = LookupTally::new();
        tally.add_measured(Duration::from_secs(20));
        tally.add_measured(Duration::from_secs(40));
        let batch = tally.drain();
        assert_eq!(batch.total, 0);
        assert_eq!(batch.measured_ms, 60_000);
        assert!(!batch.is_empty(), "listening is worth a row");
        assert!(tally.drain().is_empty(), "the time went with the batch");
    }

    #[test]
    fn limits_waiting_lookups_in_total_and_per_device() {
        let mut waiting = InFlight::new();
        let noisy = ip("192.168.1.23");
        for _ in 0..MAX_PER_CLIENT {
            assert!(waiting.try_start(noisy));
        }
        assert!(!waiting.try_start(noisy), "one device is full");
        assert!(waiting.try_start(ip("192.168.1.24")), "others still fit");
        waiting.finish(noisy);
        assert!(waiting.try_start(noisy), "a place came free");

        let mut waiting = InFlight::new();
        for n in 0..MAX_IN_FLIGHT {
            let client = IpAddr::V4(Ipv4Addr::new(10, 0, u8::try_from(n / 8).unwrap(), 1));
            assert!(waiting.try_start(client), "lookup {n}");
        }
        assert!(!waiting.try_start(ip("192.168.1.99")), "the sensor is full");
        assert_eq!(waiting.len(), MAX_IN_FLIGHT);
    }

    #[test]
    fn limits_connections_to_four_a_device_so_the_others_still_get_in() {
        let mut open = InFlight::with_limits(MAX_TCP_CONNECTIONS, MAX_TCP_PER_CLIENT);
        let noisy = ip("192.168.1.23");
        for _ in 0..MAX_TCP_PER_CLIENT {
            assert!(open.try_start(noisy));
        }
        assert!(!open.try_start(noisy), "one device holds its four");
        assert!(open.try_start(ip("192.168.1.24")), "another device fits");
        open.finish(noisy);
        assert!(open.try_start(noisy), "a connection closed");

        let mut open = InFlight::with_limits(MAX_TCP_CONNECTIONS, MAX_TCP_PER_CLIENT);
        for n in 0..MAX_TCP_CONNECTIONS {
            let client = IpAddr::V4(Ipv4Addr::new(10, 0, 0, u8::try_from(n).unwrap()));
            assert!(open.try_start(client), "connection {n}");
        }
        assert!(!open.try_start(ip("192.168.1.99")), "the sensor is full");
    }

    #[test]
    fn forgets_a_device_when_its_last_lookup_finishes() {
        let mut waiting = InFlight::new();
        let phone = ip("192.168.1.23");
        assert!(waiting.try_start(phone));
        waiting.finish(phone);
        waiting.finish(phone);
        assert!(waiting.is_empty());
    }

    #[test]
    fn splits_online_devices_by_whether_they_asked_and_skips_the_router_and_this_pc() {
        let mut router = device(1, "Your router", &["192.168.1.1"], true);
        router.is_router = true;
        let mut pc = device(2, "This PC", &["192.168.1.10"], true);
        pc.is_this_pc = true;
        let phone = device(3, "Phone", &["192.168.1.23"], true);
        let tv = device(4, "tv", &["192.168.1.24"], true);
        let gone = device(5, "Old laptop", &["192.168.1.25"], false);
        let asked: BTreeSet<DeviceId> = [DeviceId(3), DeviceId(5)].into();
        let encrypted: BTreeSet<DeviceId> = [DeviceId(3)].into();
        let found = coverage(&[router, pc, phone, tv, gone], &asked, &encrypted, 3_600);
        assert_eq!(found.devices_online, 2);
        assert_eq!(
            found.using.iter().map(|d| d.id).collect::<Vec<_>>(),
            vec![3]
        );
        assert_eq!(
            found.not_using.iter().map(|d| d.id).collect::<Vec<_>>(),
            vec![4]
        );
        assert_eq!(
            found.encrypted_dns.iter().map(|d| d.id).collect::<Vec<_>>(),
            vec![3]
        );
        assert_eq!(found.measured_seconds, 3_600);
    }

    #[test]
    fn sorts_coverage_lists_by_name_without_regard_to_case() {
        let devices = [
            device(1, "tv", &[], true),
            device(2, "Phone", &[], true),
            device(3, "Camera", &[], true),
        ];
        let found = coverage(&devices, &BTreeSet::new(), &BTreeSet::new(), 0);
        let names: Vec<_> = found.not_using.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["Camera", "Phone", "tv"]);
    }
}
