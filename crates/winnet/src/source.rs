//! [`WinNetSource`]: the Windows implementation of the traits in `spiderred_core::net_source`.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use spiderred_core::etw::dns_client::DnsAnswer;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{
    AdapterCounters, CallerCheck, CallerRights, DnsHost, DnsListener, EchoProbe, HostFacts,
    LanProbe, NetReader, NetSourceError, ProcessLabel, ProgramBlockReport, ProgramBlocker,
    ProgramBytes, ProgramFile, ProgramPath, RawConnection, RawNeighbor, RawNetwork, SecretBox,
    TcpLimits, TrafficReading, UdpQuery, UdpReply,
};

use crate::blocks::{Blocks, Folders};
use crate::ffi::etw::Session;
use crate::ffi::{
    adapters, arp, dpapi, firewall, icmp, if_counters, neighbors, power, process, socket, tcp,
    token, wfp,
};
use crate::program_info::{FileCache, PathCache};
use crate::{lan, primary};

/// How long to wait before trying again after the trace session could not be started or ended.
const TRACE_RETRY: Duration = Duration::from_secs(60);

/// How long the primary adapter is remembered before it is looked for again, so that a switch
/// from Wi-Fi to cable shows within a few readings.
const ADAPTER_REFRESH: Duration = Duration::from_secs(10);

/// Reads network state from the Windows IP Helper API, and traffic per program from ETW.
///
/// Cheap to create. The trace session starts the first time traffic is asked for, and stops when
/// the source is dropped.
#[derive(Debug, Default)]
pub struct WinNetSource {
    trace: Mutex<Trace>,
    /// The program files that were read. Taken after [`Self::trace`] when both are needed.
    files: Mutex<FileCache>,
    /// The program files that were seen, by name (ADR-030).
    paths: Mutex<PathCache>,
    /// The programs that are blocked right now (ADR-031).
    blocks: Mutex<Blocks<wfp::WfpEngine>>,
    /// The interface index of the primary adapter and when it was found, for
    /// [`NetReader::adapter_counters`].
    primary: Mutex<Option<(u32, Instant)>>,
}

/// The state of the trace session behind [`NetReader::program_traffic`].
#[derive(Default)]
enum Trace {
    /// Nobody asked for traffic yet.
    #[default]
    NotStarted,
    /// Events are being counted.
    Running(Session),
    /// The session could not start, or ended. Tried again after [`TRACE_RETRY`].
    Failed(Instant),
}

impl std::fmt::Debug for Trace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotStarted => "NotStarted",
            Self::Running(_) => "Running",
            Self::Failed(_) => "Failed",
        })
    }
}

impl WinNetSource {
    /// Creates a source.
    pub fn new() -> Self {
        Self::default()
    }

    /// The interface index of the primary adapter. Found again every [`ADAPTER_REFRESH`], and on
    /// every call while this PC is offline.
    fn primary_index(&self) -> Result<Option<u32>, NetSourceError> {
        let mut cache = self.primary.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((index, found)) = *cache
            && found.elapsed() < ADAPTER_REFRESH
        {
            return Ok(Some(index));
        }
        let all = adapters::list()?;
        let index = primary::select(&all).map(|adapter| adapter.if_index);
        *cache = index.map(|index| (index, Instant::now()));
        Ok(index)
    }

    /// The label of a process. A program file seen for the first time is read for its
    /// description (ADR-025).
    fn label(&self, pid: u32) -> ProcessLabel {
        let (label, path) = process::lookup(pid);
        if let (ProcessLabel::Named(name), Some(path)) = (&label, path) {
            self.paths
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .note(name, &path);
            self.files
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .note(name, &path);
        }
        label
    }
}

/// Whether the trace session is to be started now: never asked yet, or the pause after a
/// failure has passed.
fn may_start(trace: &Trace) -> bool {
    match trace {
        Trace::NotStarted => true,
        Trace::Failed(at) => at.elapsed() >= TRACE_RETRY,
        Trace::Running(_) => false,
    }
}

/// The trace session, started if it is not running and it is time to try. `None` when it
/// cannot run: no rights for either provider, or it ended and the pause before the next try
/// has not passed.
fn running(trace: &mut Trace) -> Option<&Session> {
    if let Trace::Running(session) = trace
        && !session.is_alive()
    {
        tracing::warn!("the trace session ended; will try to start it again");
        *trace = Trace::Failed(Instant::now());
    }
    if may_start(trace) {
        *trace = match Session::start() {
            Ok(session) => Trace::Running(session),
            Err(error) => {
                // Not having the rights is normal outside the service, so it is said once.
                if matches!(trace, Trace::NotStarted) {
                    tracing::info!(%error, "network events are not available");
                } else {
                    tracing::debug!(%error, "network events are still not available");
                }
                Trace::Failed(Instant::now())
            }
        };
    }
    match trace {
        Trace::Running(session) => Some(session),
        _ => None,
    }
}

impl NetReader for WinNetSource {
    fn network(&self) -> Result<Option<RawNetwork>, NetSourceError> {
        let all = adapters::list()?;
        Ok(primary::select(&all).and_then(primary::to_raw_network))
    }

    fn neighbors(&self) -> Result<Vec<RawNeighbor>, NetSourceError> {
        neighbors::list()
    }

    fn connections(&self) -> Result<Vec<RawConnection>, NetSourceError> {
        let mut connections = tcp::list()?;
        // One process lookup per process id per poll.
        let mut labels: HashMap<u32, ProcessLabel> = HashMap::new();
        for connection in &mut connections {
            connection.process = labels
                .entry(connection.pid)
                .or_insert_with(|| self.label(connection.pid))
                .clone();
        }
        Ok(connections)
    }

    fn adapter_counters(&self) -> Result<Option<AdapterCounters>, NetSourceError> {
        let Some(index) = self.primary_index()? else {
            return Ok(None);
        };
        if_counters::read(index).map(Some)
    }

    fn program_traffic(&self) -> Result<TrafficReading, NetSourceError> {
        let mut trace = self.trace.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(session) = running(&mut trace) else {
            return Ok(TrafficReading::Unavailable);
        };
        if !session.enabled().traffic {
            // The session runs for the lookups only: no rights to watch bytes.
            return Ok(TrafficReading::Unavailable);
        }
        // Many addresses belong to one process: look the process up once per reading.
        let mut labels: HashMap<u32, ProcessLabel> = HashMap::new();
        let moved = session
            .take_bytes()
            .into_iter()
            .map(|moved| ProgramBytes {
                pid: moved.pid,
                process: labels
                    .entry(moved.pid)
                    .or_insert_with(|| self.label(moved.pid))
                    .clone(),
                sent: moved.sent,
                received: moved.received,
                remote: moved.remote,
            })
            .collect();
        Ok(TrafficReading::Counters(moved))
    }

    fn dns_answers(&self) -> Result<Vec<DnsAnswer>, NetSourceError> {
        let mut trace = self.trace.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(running(&mut trace).map_or_else(Vec::new, |session| {
            if session.enabled().lookups {
                session.take_lookups()
            } else {
                Vec::new()
            }
        }))
    }

    fn program_files(&self) -> Result<Vec<ProgramFile>, NetSourceError> {
        Ok(self
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take())
    }
}

impl LanProbe for WinNetSource {
    fn arp_probe(&self, target: Ipv4Addr) -> Result<Option<MacAddress>, NetSourceError> {
        arp::probe(target)
    }

    fn udp_exchange(&self, query: &UdpQuery) -> Result<Vec<UdpReply>, NetSourceError> {
        lan::udp_exchange(query)
    }

    fn tcp_exchange(
        &self,
        target: SocketAddrV4,
        request: &[u8],
        limits: TcpLimits,
    ) -> Result<Vec<u8>, NetSourceError> {
        lan::tcp_exchange(target, request, limits)
    }
}

impl EchoProbe for WinNetSource {
    fn echo(
        &self,
        target: Ipv4Addr,
        timeout: Duration,
    ) -> Result<Option<Duration>, NetSourceError> {
        icmp::echo(target, timeout)
    }
}

impl DnsHost for WinNetSource {
    fn open_dns_listener(&self, address: Ipv4Addr) -> Result<DnsListener, NetSourceError> {
        let target = SocketAddrV4::new(address, DNS_PORT);
        let udp = socket::bind_udp_exclusive(target)?;
        let tcp = socket::bind_tcp_exclusive(target)?;
        Ok(DnsListener { udp, tcp })
    }

    fn set_dns_firewall(&self, open: bool) -> Result<(), NetSourceError> {
        firewall::set_dns_rules(open)
    }

    fn host_facts(&self) -> Result<HostFacts, NetSourceError> {
        let address_from_router = adapters::list()
            .ok()
            .and_then(|all| primary::select(&all).map(|adapter| adapter.dhcp_enabled));
        Ok(HostFacts {
            has_battery: power::has_battery(),
            sleep_after: power::sleep_after_on_mains(),
            network_is_public: firewall::network_is_public(),
            address_from_router,
        })
    }
}

impl CallerCheck for WinNetSource {
    fn caller_rights(
        &self,
        client: SocketAddr,
        server: SocketAddr,
    ) -> Result<CallerRights, NetSourceError> {
        token::caller_rights(client, server)
    }
}

impl SecretBox for WinNetSource {
    fn protect_secret(&self, plain: &[u8]) -> Result<Vec<u8>, NetSourceError> {
        dpapi::protect(plain)
    }

    fn unprotect_secret(&self, sealed: &[u8]) -> Result<Vec<u8>, NetSourceError> {
        dpapi::unprotect(sealed)
    }
}

impl ProgramBlocker for WinNetSource {
    fn program_paths(&self) -> Result<Vec<ProgramPath>, NetSourceError> {
        Ok(self
            .paths
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take())
    }

    fn set_program_blocks(&self, paths: &[String]) -> Result<ProgramBlockReport, NetSourceError> {
        let folders = Folders {
            system_root: std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned()),
            own: std::env::current_exe()
                .ok()
                .and_then(|exe| {
                    exe.parent()
                        .map(|folder| folder.to_string_lossy().into_owned())
                })
                .unwrap_or_default(),
        };
        self.blocks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .apply(paths, &folders)
    }
}

/// The port of name lookups.
const DNS_PORT: u16 = 53;

/// Removes the firewall rules of the DNS sensor. The uninstaller calls it so no rule is left
/// behind (ADR-027). Removing rules that are not there is not an error.
pub fn remove_dns_firewall_rules() -> Result<(), NetSourceError> {
    firewall::set_dns_rules(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_the_trace_the_first_time_it_is_asked_for_traffic() {
        assert!(may_start(&Trace::NotStarted));
    }

    #[test]
    fn waits_a_minute_after_the_trace_failed_and_then_tries_again() {
        assert!(!may_start(&Trace::Failed(Instant::now())));
        let long_ago = Instant::now()
            .checked_sub(TRACE_RETRY + Duration::from_secs(1))
            .unwrap();
        assert!(may_start(&Trace::Failed(long_ago)));
    }
}
