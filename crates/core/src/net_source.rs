//! The boundary between SpiderRed and the operating system.
//!
//! `spiderred-winnet` implements these traits with Windows APIs. Tests use
//! [`crate::fake::FakeNetSource`]. All methods block, so async code must call them through
//! `spawn_blocking`. [`crate::host::Host`] says which of them a backend has.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, TcpListener, UdpSocket};
use std::time::Duration;

use crate::api::AdapterKind;
use crate::etw::dns_client::DnsAnswer;
use crate::model::{IpScope, MacAddress, ip_scope};

/// Failure while reading from the operating system.
#[derive(Debug, thiserror::Error)]
pub enum NetSourceError {
    /// A Windows API call returned an error code.
    #[error("{operation} failed with Windows error code {code}")]
    Os {
        /// Name of the API that failed.
        operation: &'static str,
        /// Windows error code.
        code: u32,
    },
    /// A socket, a thread or a file failed in the standard library.
    #[error("{operation} failed: {kind}")]
    Io {
        /// What was being done.
        operation: &'static str,
        /// What the standard library says went wrong.
        kind: std::io::ErrorKind,
    },
    /// The other side did not answer in time.
    #[error("{operation} timed out")]
    TimedOut {
        /// What was being done.
        operation: &'static str,
    },
    /// The other side closed the connection without sending anything.
    #[error("{operation} got no answer")]
    NoAnswer {
        /// What was being done.
        operation: &'static str,
    },
    /// An answer or an input is bigger than the limit.
    #[error("{what} is too large")]
    TooLarge {
        /// What was too large.
        what: &'static str,
    },
    /// An input that cannot be used, for example a number that does not fit a handle.
    #[error("{what} is not valid")]
    Invalid {
        /// What was not valid.
        what: &'static str,
    },
    /// This PC has no network connection.
    #[error("this PC is offline")]
    Offline,
    /// The thread that ran a blocking call panicked or was cancelled.
    #[error("a background task failed")]
    TaskFailed,
}

impl NetSourceError {
    /// Whether this is the answer to "that address and port are taken": another program uses
    /// them, or holds them exclusively (Windows error 10048 or 10013).
    pub const fn is_port_in_use(&self) -> bool {
        matches!(
            self,
            Self::Os {
                code: 10048 | 10013,
                ..
            }
        )
    }
}

/// Reads what this PC and its network look like.
pub trait NetReader: Send + Sync {
    /// The primary network connection, or `None` when this PC is offline.
    fn network(&self) -> Result<Option<RawNetwork>, NetSourceError>;

    /// Every entry of the neighbor (ARP / NDP) table, for all interfaces.
    fn neighbors(&self) -> Result<Vec<RawNeighbor>, NetSourceError>;

    /// Every TCP connection with its owning program.
    fn connections(&self) -> Result<Vec<RawConnection>, NetSourceError>;

    /// How many bytes each program sent and received since the previous call (the first call
    /// counts from when the source started listening). Never blocks for long.
    ///
    /// [`TrafficReading::Unavailable`] without the rights to watch network events (ADR-021).
    fn program_traffic(&self) -> Result<TrafficReading, NetSourceError>;

    /// The name lookups that programs on this PC finished since the previous call, with the
    /// addresses that came back. Lookups from before the source started listening are not
    /// seen. Never blocks for long.
    fn dns_answers(&self) -> Result<Vec<DnsAnswer>, NetSourceError>;

    /// The programs whose files were looked at since the previous call, with what each file
    /// says about itself (ADR-025). A file is reported once. Never blocks for long.
    fn program_files(&self) -> Result<Vec<ProgramFile>, NetSourceError>;

    /// What the primary network adapter has counted since it came up, for the live speed
    /// (ADR-040). Needs no rights. `None` when this PC is offline. Never blocks for long.
    fn adapter_counters(&self) -> Result<Option<AdapterCounters>, NetSourceError>;
}

/// Asks the local network questions. Only for targets inside this PC's own subnet (ADR-015).
pub trait LanProbe: Send + Sync {
    /// Asks one address for its hardware address (one ARP packet). `Ok(None)` means nobody
    /// answered. Blocks for up to a few seconds.
    fn arp_probe(&self, target: Ipv4Addr) -> Result<Option<MacAddress>, NetSourceError>;

    /// Sends one UDP packet and collects the answers that arrive within the listening time.
    /// Blocks for up to `query.listen`. Only for targets that
    /// [`crate::discovery::allowed_udp_target`] accepts.
    fn udp_exchange(&self, query: &UdpQuery) -> Result<Vec<UdpReply>, NetSourceError>;

    /// Opens a TCP connection, sends `request`, and reads the answer until the other side closes
    /// the connection. Fails when the answer is longer than `limits.max_bytes` or the exchange
    /// takes longer than `limits.timeout`. Only for targets that
    /// [`crate::discovery::allowed_tcp_target`] accepts (ADR-017).
    fn tcp_exchange(
        &self,
        target: SocketAddrV4,
        request: &[u8],
        limits: TcpLimits,
    ) -> Result<Vec<u8>, NetSourceError>;
}

/// Sends one ICMP echo request (a ping). Unlike [`LanProbe`] it may go to an address on the
/// internet, so only the connection quality check uses it, and only for the router and the name
/// server this PC uses (ADR-041).
pub trait EchoProbe: Send + Sync {
    /// Sends one echo request and waits up to `timeout`. `Ok(Some(time))` is the time until the
    /// answer came, `Ok(None)` means nothing came back.
    fn echo(&self, target: Ipv4Addr, timeout: Duration)
    -> Result<Option<Duration>, NetSourceError>;
}

/// What the home name server needs from Windows (ADR-027). Only the Windows Service has it.
pub trait DnsHost: Send + Sync {
    /// Opens port 53 on `address`, over UDP and TCP. The ports are held exclusively, so no other
    /// program can listen on them at the same time. Both sockets are blocking; the caller
    /// switches them to non-blocking.
    ///
    /// `address` must be this PC's own private address. Fails when the port is taken (see
    /// [`NetSourceError::is_port_in_use`]).
    fn open_dns_listener(&self, address: Ipv4Addr) -> Result<DnsListener, NetSourceError>;

    /// Opens (`true`) or closes (`false`) port 53 in the firewall for this program, on the local
    /// subnet only. Closing when nothing is open is not an error.
    fn set_dns_firewall(&self, open: bool) -> Result<(), NetSourceError>;

    /// Facts about this PC that the DNS sensor warns about. A fact that cannot be read is
    /// `None`, never a guess.
    fn host_facts(&self) -> Result<HostFacts, NetSourceError>;
}

/// Finds out who is on the other end of a connection to the local API (ADR-030). Only the
/// Windows Service has it.
pub trait CallerCheck: Send + Sync {
    /// What rights the program at the `client` end of a connection to `server` has. Both
    /// addresses are on this PC. Anything that cannot be told is [`CallerRights::Unknown`].
    fn caller_rights(
        &self,
        client: SocketAddr,
        server: SocketAddr,
    ) -> Result<CallerRights, NetSourceError>;
}

/// Seals a small secret, such as a router's password, so only the account the service runs as
/// can open it again (ADR-035). Only the Windows Service has it.
pub trait SecretBox: Send + Sync {
    /// Seals `plain`. The answer is stored; the secret itself never is.
    fn protect_secret(&self, plain: &[u8]) -> Result<Vec<u8>, NetSourceError>;

    /// Opens what [`SecretBox::protect_secret`] sealed. Fails for anything else, and for a
    /// secret sealed by another account or another PC.
    fn unprotect_secret(&self, sealed: &[u8]) -> Result<Vec<u8>, NetSourceError>;
}

/// Blocks programs by their files (ADR-031). Only the Windows Service has it.
pub trait ProgramBlocker: Send + Sync {
    /// The program files that were seen since the previous call, with the name each is known
    /// by. A file is reported once. A rule on a program name covers every file seen with that
    /// name. Never blocks for long.
    fn program_paths(&self) -> Result<Vec<ProgramPath>, NetSourceError>;

    /// Makes `paths` the program files whose network traffic is blocked, and nothing else. An
    /// empty list removes every block. The call replaces what an earlier call asked for, so the
    /// blocks end with the program that made them.
    ///
    /// Fails as a whole when the blocks cannot be changed. The report says what happened to
    /// each path.
    fn set_program_blocks(&self, paths: &[String]) -> Result<ProgramBlockReport, NetSourceError>;
}

/// What rights the program on the other end of a local connection has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallerRights {
    /// A member of the Windows Administrators group, with or without the elevated token.
    Administrator,
    /// Any other account.
    Standard,
    /// It could not be found out. Treated like [`CallerRights::Standard`].
    Unknown,
}

/// A program file that was seen, with the name it is shown by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramPath {
    /// Program name as [`ProcessLabel::Named`] gives it: the file name without `.exe`.
    pub name: String,
    /// The full path of the file. Kept on this PC and used to block; never logged or sent.
    pub path: String,
}

/// What happened to one program file when blocks were set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramBlockStatus {
    /// Its traffic is blocked now.
    Applied,
    /// The file does not exist any more, so there is nothing to block.
    Missing,
    /// The file is part of Windows or of SpiderRed and is never blocked.
    Protected,
    /// Windows refused or something else went wrong.
    Failed,
}

/// What happened to one path of [`ProgramBlocker::set_program_blocks`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramBlockOutcome {
    /// The path as it was given.
    pub path: String,
    /// What happened to it.
    pub status: ProgramBlockStatus,
}

/// The answer of [`ProgramBlocker::set_program_blocks`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgramBlockReport {
    /// One entry per path that was asked for.
    pub outcomes: Vec<ProgramBlockOutcome>,
}

impl ProgramBlockReport {
    /// How many paths were blocked.
    pub fn applied(&self) -> usize {
        self.count(ProgramBlockStatus::Applied)
    }

    /// How many paths could not be blocked because Windows refused or something went wrong.
    pub fn failed(&self) -> usize {
        self.count(ProgramBlockStatus::Failed)
    }

    /// How many paths could not be blocked because the file does not exist.
    pub fn missing(&self) -> usize {
        self.count(ProgramBlockStatus::Missing)
    }

    fn count(&self, status: ProgramBlockStatus) -> usize {
        self.outcomes
            .iter()
            .filter(|outcome| outcome.status == status)
            .count()
    }
}

/// The two ports of the DNS sensor.
#[derive(Debug)]
pub struct DnsListener {
    /// Port 53 over UDP.
    pub udp: UdpSocket,
    /// Port 53 over TCP, already listening.
    pub tcp: TcpListener,
}

/// What the DNS sensor warns about. Every field is `None` when it is not known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HostFacts {
    /// This PC runs on a battery (a laptop or a tablet).
    pub has_battery: Option<bool>,
    /// How long this PC may sit idle on mains power before it goes to sleep.
    /// `Some(Duration::ZERO)` means it never sleeps by itself.
    pub sleep_after: Option<Duration>,
    /// Windows treats the current network as a public one, where its firewall keeps incoming
    /// connections out.
    pub network_is_public: Option<bool>,
    /// The adapter's address comes from the router (DHCP), so it can change.
    pub address_from_router: Option<bool>,
}

/// What the file of a program says about itself, in its version information. Anyone
/// can write anything there: nothing here is checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramFile {
    /// Program name to show, as [`ProcessLabel::display_name`] gives it.
    pub program: String,
    /// The description the file gives, as it is written in the file.
    pub description: Option<String>,
    /// The company the file names, as it is written in the file.
    pub company: Option<String>,
}

/// What a program moved over the network since the last reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramBytes {
    /// Windows process id.
    pub pid: u32,
    /// Which program that is.
    pub process: ProcessLabel,
    /// Bytes sent since the last reading.
    pub sent: u64,
    /// Bytes received since the last reading.
    pub received: u64,
    /// The address on the other side. `0.0.0.0` when the source did not keep it, for example for
    /// the flows beyond the number it remembers (ADR-023).
    pub remote: IpAddr,
}

/// What a network adapter has counted since it came up. Every number only grows, until the
/// adapter is reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterCounters {
    /// Windows interface index. A different one means the PC switched to another adapter.
    pub interface_index: u32,
    /// Bytes received.
    pub received_bytes: u64,
    /// Bytes sent.
    pub sent_bytes: u64,
    /// Received packets that were damaged.
    pub receive_errors: u64,
    /// Received packets that were dropped although they were fine.
    pub receive_discards: u64,
    /// Packets that could not be sent.
    pub send_errors: u64,
    /// Packets that were dropped before they were sent.
    pub send_discards: u64,
}

/// The answer of [`NetReader::program_traffic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrafficReading {
    /// This source cannot measure traffic per program.
    Unavailable,
    /// What each program moved since the last reading. Programs that moved nothing are left out.
    Counters(Vec<ProgramBytes>),
}

/// How much of an answer to accept from a TCP exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TcpLimits {
    /// The whole exchange (connecting, sending and reading) must finish within this time.
    pub timeout: Duration,
    /// The most bytes to read.
    pub max_bytes: usize,
}

/// One UDP packet to send, and how long to wait for answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UdpQuery {
    /// This PC's address on the network the packet goes out on. For multicast it also selects
    /// the network adapter.
    pub local: Ipv4Addr,
    /// Where the packet goes.
    pub target: SocketAddrV4,
    /// The packet.
    pub payload: Vec<u8>,
    /// How long to wait for answers.
    pub listen: Duration,
    /// Stop early after this many answers.
    pub max_replies: usize,
}

/// One UDP packet received in answer to a [`UdpQuery`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UdpReply {
    /// Who sent it.
    pub from: SocketAddrV4,
    /// The packet.
    pub payload: Vec<u8>,
}

/// The primary network adapter and its configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawNetwork {
    /// Windows interface index; neighbors are matched to it.
    pub interface_index: u32,
    /// Short name, for example `Ethernet`.
    pub adapter_name: String,
    /// Description, for example the chip name.
    pub adapter_description: String,
    /// Cable, Wi-Fi or other.
    pub kind: AdapterKind,
    /// Hardware address of the adapter.
    pub mac: MacAddress,
    /// Addresses assigned to this PC on the adapter.
    pub local_ips: Vec<IpAddr>,
    /// Prefix length (for example 24) of the first IPv4 address.
    pub ipv4_prefix_len: Option<u8>,
    /// Default gateways (the router).
    pub gateways: Vec<IpAddr>,
    /// DNS servers.
    pub dns_servers: Vec<IpAddr>,
    /// The IPv6 networks on this adapter: an address of this PC in each, with its prefix length.
    /// A public IPv6 address inside one of them belongs to a device at home, not to the internet.
    pub ipv6_prefixes: Vec<(Ipv6Addr, u8)>,
}

impl RawNetwork {
    /// The first IPv4 default gateway: the router.
    pub fn gateway_v4(&self) -> Option<Ipv4Addr> {
        self.gateways.iter().find_map(|ip| match ip {
            IpAddr::V4(v4) => Some(*v4),
            IpAddr::V6(_) => None,
        })
    }

    /// The first IPv4 name server of this adapter that is on the internet, not at home: the
    /// address the connection quality check asks (ADR-041). `None` when the PC asks its router.
    pub fn internet_dns_v4(&self) -> Option<Ipv4Addr> {
        self.dns_servers.iter().find_map(|ip| match ip {
            IpAddr::V4(v4) if ip_scope(*ip) == IpScope::Internet => Some(*v4),
            _ => None,
        })
    }

    /// Where `ip` lives, as seen from this network: like [`ip_scope`], but a public IPv6 address
    /// that is in one of this adapter's own IPv6 networks is [`IpScope::Lan`].
    pub fn scope_of(&self, ip: IpAddr) -> IpScope {
        let scope = ip_scope(ip);
        match ip {
            IpAddr::V6(v6) if scope == IpScope::Internet && self.is_on_link_v6(v6) => IpScope::Lan,
            _ => scope,
        }
    }

    fn is_on_link_v6(&self, ip: Ipv6Addr) -> bool {
        self.ipv6_prefixes.iter().any(|(own, len)| {
            let len = u32::from((*len).min(128));
            let mask = u128::MAX.checked_shl(128 - len).unwrap_or(0);
            u128::from(*own) & mask == u128::from(ip) & mask
        })
    }
}

/// State of a neighbor-table entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeighborState {
    /// Address could not be resolved.
    Unreachable,
    /// Resolution in progress.
    Incomplete,
    /// Confirming reachability.
    Probe,
    /// Waiting before confirming reachability.
    Delay,
    /// Known, but not confirmed recently.
    Stale,
    /// Confirmed recently.
    Reachable,
    /// Entered by hand or by the system.
    Permanent,
}

impl NeighborState {
    /// The entry has a usable hardware address.
    pub(crate) const fn is_usable(self) -> bool {
        !matches!(self, Self::Unreachable | Self::Incomplete)
    }

    /// The device answered recently, so it is online now. An entry made by hand says nothing:
    /// it stays whether or not the device is there.
    pub(crate) const fn is_confirmed(self) -> bool {
        matches!(self, Self::Probe | Self::Delay | Self::Reachable)
    }
}

/// One entry of the neighbor table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawNeighbor {
    /// Interface the neighbor was seen on.
    pub interface_index: u32,
    /// Its network address.
    pub ip: IpAddr,
    /// Its hardware address.
    pub mac: MacAddress,
    /// Entry state.
    pub state: NeighborState,
}

/// TCP connection state (mirrors the Windows `MIB_TCP_STATE` values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    missing_docs,
    reason = "variant names are the standard TCP state names"
)]
pub enum TcpState {
    Closed,
    Listen,
    SynSent,
    SynReceived,
    Established,
    FinWait1,
    FinWait2,
    CloseWait,
    Closing,
    LastAck,
    TimeWait,
    DeleteTcb,
}

/// How the Windows kernel's process is named in the UI.
pub(crate) const SYSTEM_PROGRAM: &str = "Windows system";

/// How a program whose name Windows keeps private is named in the UI.
pub(crate) const PROTECTED_PROGRAM: &str = "Protected program (needs admin)";

/// How a program that ended before it could be looked up is named in the UI.
pub(crate) const UNKNOWN_PROGRAM: &str = "Unknown program";

/// What we know about the program that owns a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessLabel {
    /// Program name without the `.exe` extension.
    Named(String),
    /// The Windows kernel itself (process id 4).
    System,
    /// Windows refused to tell us (needs administrator rights).
    Protected,
    /// The program ended before we could look it up.
    Unknown,
}

impl ProcessLabel {
    /// Plain-language name for the UI.
    pub fn display_name(&self) -> String {
        match self {
            Self::Named(name) => name.clone(),
            Self::System => SYSTEM_PROGRAM.to_owned(),
            Self::Protected => PROTECTED_PROGRAM.to_owned(),
            Self::Unknown => UNKNOWN_PROGRAM.to_owned(),
        }
    }
}

/// One TCP connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawConnection {
    /// This PC's address.
    pub local_ip: IpAddr,
    /// This PC's port.
    pub local_port: u16,
    /// The other side's address.
    pub remote_ip: IpAddr,
    /// The other side's port.
    pub remote_port: u16,
    /// Connection state.
    pub state: TcpState,
    /// Owning process id.
    pub pid: u32,
    /// Owning program.
    pub process: ProcessLabel,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(prefixes: &[(&str, u8)]) -> RawNetwork {
        RawNetwork {
            interface_index: 7,
            adapter_name: "Ethernet".into(),
            adapter_description: String::new(),
            kind: AdapterKind::Ethernet,
            mac: MacAddress::new([0, 1, 2, 3, 4, 5]),
            local_ips: vec![],
            ipv4_prefix_len: None,
            gateways: vec![],
            dns_servers: vec![],
            ipv6_prefixes: prefixes
                .iter()
                .map(|(address, len)| (address.parse().unwrap(), *len))
                .collect(),
        }
    }

    fn scope(net: &RawNetwork, text: &str) -> IpScope {
        net.scope_of(text.parse().unwrap())
    }

    #[test]
    fn picks_the_first_name_server_on_the_internet_and_never_one_at_home() {
        let mut net = network(&[]);
        net.dns_servers = [
            "192.168.1.1",
            "fe80::1",
            "2606:4700::1111",
            "1.1.1.1",
            "8.8.8.8",
        ]
        .iter()
        .map(|text| text.parse().unwrap())
        .collect();
        assert_eq!(net.internet_dns_v4(), Some(Ipv4Addr::new(1, 1, 1, 1)));

        net.dns_servers = vec!["192.168.1.1".parse().unwrap()];
        assert_eq!(net.internet_dns_v4(), None);
    }

    #[test]
    fn counts_a_public_ipv6_address_of_the_own_network_as_home() {
        let net = network(&[("2001:db8:1:2::57", 64)]);
        assert_eq!(scope(&net, "2001:db8:1:2::99"), IpScope::Lan);
        assert_eq!(scope(&net, "2001:db8:1:3::99"), IpScope::Internet);
        assert_eq!(scope(&net, "2606:4700::1111"), IpScope::Internet);
    }

    #[test]
    fn keeps_the_scope_of_everything_else() {
        let net = network(&[("2001:db8:1:2::57", 64)]);
        assert_eq!(scope(&net, "192.168.1.5"), IpScope::Lan);
        assert_eq!(scope(&net, "8.8.8.8"), IpScope::Internet);
        assert_eq!(scope(&net, "ff02::fb"), IpScope::Multicast);
        assert_eq!(scope(&net, "::1"), IpScope::Loopback);
        assert_eq!(scope(&network(&[]), "2001:db8:1:2::99"), IpScope::Internet);
    }

    #[test]
    fn copes_with_prefix_lengths_at_the_ends() {
        let all = network(&[("2001:db8::1", 0)]);
        assert_eq!(scope(&all, "2606:4700::1111"), IpScope::Lan);
        let one = network(&[("2001:db8::1", 128)]);
        assert_eq!(scope(&one, "2001:db8::1"), IpScope::Lan);
        assert_eq!(scope(&one, "2001:db8::2"), IpScope::Internet);
        let too_long = network(&[("2001:db8::1", 200)]);
        assert_eq!(scope(&too_long, "2001:db8::2"), IpScope::Internet);
    }
}
