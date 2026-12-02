//! The boundary between SpiderRed and the operating system.
//!
//! `spiderred-winnet` implements [`NetSource`] with Windows APIs. Tests use
//! [`crate::fake::FakeNetSource`]. All methods block, so async code must call them through
//! `spawn_blocking`.

use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};
use std::time::Duration;

use crate::api::AdapterKind;
use crate::etw::dns_client::DnsAnswer;
use crate::model::MacAddress;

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
    /// Any other failure.
    #[error("{0}")]
    Other(String),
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

/// Reads the network state of this PC.
pub trait NetSource: Send + Sync {
    /// The primary network connection, or `None` when this PC is offline.
    fn network(&self) -> Result<Option<RawNetwork>, NetSourceError>;

    /// Every entry of the neighbor (ARP / NDP) table, for all interfaces.
    fn neighbors(&self) -> Result<Vec<RawNeighbor>, NetSourceError>;

    /// Every TCP connection with its owning program.
    fn connections(&self) -> Result<Vec<RawConnection>, NetSourceError>;

    /// How many bytes each program sent and received since the previous call (the first call
    /// counts from when the source started listening). Never blocks for long.
    ///
    /// The answer is [`TrafficReading::Unavailable`] when this source cannot measure it, for
    /// example without the rights to watch network events (ADR-021).
    fn program_traffic(&self) -> Result<TrafficReading, NetSourceError> {
        Ok(TrafficReading::Unavailable)
    }

    /// The name lookups that programs on this PC finished since the previous call, with the
    /// addresses that came back. Lookups from before the source started listening are not
    /// seen. Never blocks for long.
    ///
    /// Empty when this source cannot see lookups (ADR-021).
    fn dns_answers(&self) -> Result<Vec<DnsAnswer>, NetSourceError> {
        Ok(Vec::new())
    }

    /// The programs whose files were looked at since the previous call, with what each file
    /// says about itself (ADR-025). A file is reported once. Never blocks for long.
    ///
    /// Empty when this source cannot read program files.
    fn program_files(&self) -> Result<Vec<ProgramFile>, NetSourceError> {
        Ok(Vec::new())
    }

    /// Asks one address on the local network for its hardware address (one ARP packet).
    ///
    /// `Ok(None)` means nobody answered. Blocks for up to a few seconds. Active discovery:
    /// only call it for addresses inside this PC's own subnet (ADR-015).
    fn arp_probe(&self, target: Ipv4Addr) -> Result<Option<MacAddress>, NetSourceError>;

    /// Sends one UDP packet and collects the answers that arrive within the listening time.
    ///
    /// Blocks for up to `query.listen`. Active discovery: only call it for targets that
    /// [`crate::discovery::allowed_udp_target`] accepts (ADR-015).
    fn udp_exchange(&self, query: &UdpQuery) -> Result<Vec<UdpReply>, NetSourceError>;

    /// Opens a TCP connection, sends `request`, and reads the answer until the other side closes
    /// the connection.
    ///
    /// Fails when the answer is longer than `limits.max_bytes` or when the exchange takes longer
    /// than `limits.timeout`. Active discovery: only call it for targets that
    /// [`crate::discovery::allowed_tcp_target`] accepts (ADR-017).
    fn tcp_exchange(
        &self,
        target: SocketAddrV4,
        request: &[u8],
        limits: TcpLimits,
    ) -> Result<Vec<u8>, NetSourceError>;

    /// Opens port 53 on `address`, over UDP and TCP, for the DNS sensor (ADR-027). The ports
    /// are held exclusively, so no other program can listen on them at the same time. Both
    /// sockets are blocking; the caller switches them to non-blocking.
    ///
    /// `address` must be this PC's own private address. Fails when the port is taken (see
    /// [`NetSourceError::is_port_in_use`]).
    fn open_dns_listener(&self, _address: Ipv4Addr) -> Result<DnsListener, NetSourceError> {
        Err(NetSourceError::Other(
            "this source cannot open the DNS sensor's ports".to_owned(),
        ))
    }

    /// Opens (`true`) or closes (`false`) port 53 in the firewall for the DNS sensor, for this
    /// program, on the local subnet only (ADR-027). Closing when nothing is open is not an error.
    fn set_dns_firewall(&self, _open: bool) -> Result<(), NetSourceError> {
        Err(NetSourceError::Other(
            "this source cannot change the firewall".to_owned(),
        ))
    }

    /// Facts about this PC that the DNS sensor warns about. A fact that cannot be read is
    /// `None`, never a guess.
    fn host_facts(&self) -> Result<HostFacts, NetSourceError> {
        Ok(HostFacts::default())
    }
}

/// The two ports of the DNS sensor (ADR-027).
#[derive(Debug)]
pub struct DnsListener {
    /// Port 53 over UDP.
    pub udp: UdpSocket,
    /// Port 53 over TCP, already listening.
    pub tcp: TcpListener,
}

/// What the DNS sensor warns about (ADR-027). Every field is `None` when it is not known.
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

/// What the file of a program says about itself, in its version information (ADR-025). Anyone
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

/// The answer of [`NetSource::program_traffic`].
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
    pub const fn is_usable(self) -> bool {
        !matches!(self, Self::Unreachable | Self::Incomplete)
    }

    /// The device answered recently, so it is online now.
    pub const fn is_confirmed(self) -> bool {
        matches!(
            self,
            Self::Probe | Self::Delay | Self::Reachable | Self::Permanent
        )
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
pub const SYSTEM_PROGRAM: &str = "Windows system";

/// How a program whose name Windows keeps private is named in the UI.
pub const PROTECTED_PROGRAM: &str = "Protected program (needs admin)";

/// How a program that ended before it could be looked up is named in the UI.
pub const UNKNOWN_PROGRAM: &str = "Unknown program";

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
