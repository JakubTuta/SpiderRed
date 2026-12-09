//! A real-time trace session that counts bytes per process and collects name lookups (ADR-021).
//!
//! `Microsoft-Windows-Kernel-Network` reports every TCP and UDP send and receive with the
//! process that owns it. The session adds the byte counts up per process in memory.
//! `Microsoft-Windows-DNS-Client` reports every finished name lookup with the process that
//! asked. Nothing is written to disk, and no packet content is ever seen: the events carry
//! sizes, addresses and names.
//!
//! The two providers are switched on one by one. The network provider needs administrator
//! rights, the lookup provider does not, so a program without rights still gets names.

use std::collections::HashMap;
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use spiderred_core::etw::dns_client::{self, DnsAnswer};
use spiderred_core::etw::kernel_network::{self, Direction, KEYWORD_IPV4, KEYWORD_IPV6};
use spiderred_core::net_source::NetSourceError;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW, EVENT_CONTROL_CODE_ENABLE_PROVIDER,
    EVENT_RECORD, EVENT_TRACE_CONTROL_QUERY, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW,
    EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, EnableTraceEx2, OpenTraceW,
    PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME, ProcessTrace, StartTraceW,
    WNODE_FLAG_TRACED_GUID,
};
use windows::core::{GUID, PCWSTR, PWSTR};

use super::os_error;

/// How often a loss of events is reported at most.
const LOSS_WARNING_EVERY: Duration = Duration::from_secs(60);

/// The name of the session, as `logman query -ets` shows it. A number made from the path of the
/// program is part of it: another copy of SpiderRed, for example a build from source next to the
/// installed one, would otherwise find this session by its name and stop it, and the two would
/// stop each other every minute.
fn session_name() -> String {
    let path = std::env::current_exe()
        .map(|path| path.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name_for(&path)
}

fn name_for(path: &str) -> String {
    // FNV-1a: a short number that is the same for the same path on every start.
    let hash = path.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    format!("SpiderRed-{hash:08x}")
}

/// `Microsoft-Windows-Kernel-Network`.
const KERNEL_NETWORK: GUID = GUID::from_u128(0x7DD4_2A49_5329_4832_8DFD_43D9_7915_3A88);

/// `Microsoft-Windows-DNS-Client`.
const DNS_CLIENT: GUID = GUID::from_u128(0x1C95_126E_7EEA_49A9_A3FE_A378_B03D_DB4D);

/// `TRACE_LEVEL_INFORMATION` as the byte `EnableTraceEx2` takes.
const LEVEL_INFORMATION: u8 = 4;

/// What `OpenTraceW` returns when it fails.
const INVALID_HANDLE: u64 = u64::MAX;

/// Room after the properties for the names Windows writes back, in bytes.
const NAME_ROOM: usize = 2 * 1024;

/// The most finished lookups kept between two readings. A reading comes every few seconds, so
/// this is far more than a PC makes in that time.
const MAX_PENDING_LOOKUPS: usize = 4_000;

/// The most (process, remote address) pairs kept between two readings (ADR-023). A reading comes
/// every few seconds, so a PC that keeps this many pairs apart is doing something unusual. Bytes
/// beyond it are counted for the process under the unspecified address, so totals stay right.
const MAX_FLOWS: usize = 8_192;

/// What one process sent and received, to one address.
#[derive(Debug, Default, Clone, Copy)]
struct Bytes {
    sent: u64,
    received: u64,
}

/// What the callback has collected since the last reading.
#[derive(Default)]
struct Collected {
    bytes: HashMap<(u32, IpAddr), Bytes>,
    lookups: Vec<DnsAnswer>,
}

type Shared = Mutex<Collected>;

/// What a process moved to or from one address, as handed to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Moved {
    pub(crate) pid: u32,
    /// The address on the other side, or `0.0.0.0` for the flows beyond [`MAX_FLOWS`].
    pub(crate) remote: IpAddr,
    pub(crate) sent: u64,
    pub(crate) received: u64,
}

/// Which providers the session could switch on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Enabled {
    /// Bytes per program (needs administrator rights).
    pub(crate) traffic: bool,
    /// Name lookups.
    pub(crate) lookups: bool,
}

/// A running trace session. Dropping it stops the session.
pub(crate) struct Session {
    shared: Arc<Shared>,
    name: Vec<u16>,
    control: CONTROLTRACE_HANDLE,
    enabled: Enabled,
    alive: Arc<AtomicBool>,
    /// Set when this program stops the session, so that its end is not reported as a problem.
    stopping: Arc<AtomicBool>,
    losses: Mutex<Losses>,
    thread: Option<JoinHandle<()>>,
}

/// How many events Windows dropped so far, and when that was last reported.
struct Losses {
    seen: u64,
    reported: Option<Instant>,
}

impl Session {
    /// Starts the session. One that an earlier run left behind is stopped first. Fails when
    /// neither provider can be switched on.
    pub(crate) fn start() -> Result<Self, NetSourceError> {
        let name = wide(&session_name());
        let mut control = CONTROLTRACE_HANDLE::default();
        let mut status = start_trace(&mut control, &name);
        if status == ERROR_ALREADY_EXISTS {
            tracing::info!("stopping a trace session left behind by an earlier run");
            stop_trace(CONTROLTRACE_HANDLE::default(), &name);
            status = start_trace(&mut control, &name);
        }
        if status != ERROR_SUCCESS {
            return Err(os_error("StartTraceW", status.0));
        }

        let traffic = enable(control, &KERNEL_NETWORK, KEYWORD_IPV4 | KEYWORD_IPV6);
        let lookups = enable(control, &DNS_CLIENT, u64::MAX);
        if traffic != ERROR_SUCCESS && lookups != ERROR_SUCCESS {
            stop_trace(control, &name);
            return Err(os_error("EnableTraceEx2", traffic.0));
        }
        let enabled = Enabled {
            traffic: traffic == ERROR_SUCCESS,
            lookups: lookups == ERROR_SUCCESS,
        };

        let shared: Arc<Shared> = Arc::new(Mutex::new(Collected::default()));
        let alive = Arc::new(AtomicBool::new(true));
        let stopping = Arc::new(AtomicBool::new(false));
        let thread = {
            let shared = Arc::clone(&shared);
            let alive = Arc::clone(&alive);
            let stopping = Arc::clone(&stopping);
            let name = name.clone();
            std::thread::Builder::new()
                .name("spiderred-etw".to_owned())
                .spawn(move || {
                    consume(name, &shared, &stopping);
                    alive.store(false, Ordering::Release);
                })
        };
        let thread = match thread {
            Ok(thread) => thread,
            Err(error) => {
                stop_trace(control, &name);
                return Err(NetSourceError::Other(format!(
                    "could not start the trace thread: {error}"
                )));
            }
        };
        tracing::info!(
            traffic = enabled.traffic,
            lookups = enabled.lookups,
            "watching network events"
        );
        Ok(Self {
            shared,
            name,
            control,
            enabled,
            alive,
            stopping,
            losses: Mutex::new(Losses {
                seen: 0,
                reported: None,
            }),
            thread: Some(thread),
        })
    }

    /// Which providers are on.
    pub(crate) fn enabled(&self) -> Enabled {
        self.enabled
    }

    /// Whether events are still being collected. `false` after something else stopped the
    /// session.
    pub(crate) fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// What every process moved to or from every address since the last call.
    pub(crate) fn take_bytes(&self) -> Vec<Moved> {
        self.report_losses();
        let taken = std::mem::take(&mut self.lock().bytes);
        taken
            .into_iter()
            .map(|((pid, remote), bytes)| Moved {
                pid,
                remote,
                sent: bytes.sent,
                received: bytes.received,
            })
            .collect()
    }

    /// The lookups that finished since the last call.
    pub(crate) fn take_lookups(&self) -> Vec<DnsAnswer> {
        std::mem::take(&mut self.lock().lookups)
    }

    /// Says so in the log when Windows dropped events because they came faster than they were
    /// read. The bytes per program are then too low.
    fn report_losses(&self) {
        let Some(total) = lost_events(self.control, &self.name) else {
            return;
        };
        let mut losses = self.losses.lock().unwrap_or_else(PoisonError::into_inner);
        if total <= losses.seen {
            return;
        }
        let newly = total - losses.seen;
        losses.seen = total;
        if losses
            .reported
            .is_none_or(|at| at.elapsed() >= LOSS_WARNING_EVERY)
        {
            losses.reported = Some(Instant::now());
            tracing::warn!(
                newly,
                total,
                "network events were lost, so the bytes per program may be too low"
            );
        }
    }

    fn lock(&self) -> MutexGuard<'_, Collected> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        stop_trace(self.control, &self.name);
        if let Some(thread) = self.thread.take() {
            // Stopping the session makes `ProcessTrace` return, which ends the thread.
            let _ = thread.join();
        }
        tracing::info!("stopped watching network events");
    }
}

/// Switches a provider on for the session.
fn enable(control: CONTROLTRACE_HANDLE, provider: &GUID, keywords: u64) -> WIN32_ERROR {
    // SAFETY: `control` is the handle `StartTraceW` returned; the provider id outlives the
    // call; no enable parameters are passed.
    unsafe {
        EnableTraceEx2(
            control,
            provider,
            EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
            LEVEL_INFORMATION,
            keywords,
            0,
            0,
            None,
        )
    }
}

/// Opens the session and hands every event to [`on_event`] until the session stops.
fn consume(mut name: Vec<u16>, shared: &Arc<Shared>, stopping: &AtomicBool) {
    let mut logfile = EVENT_TRACE_LOGFILEW {
        LoggerName: PWSTR(name.as_mut_ptr()),
        Context: Arc::as_ptr(shared).cast_mut().cast::<c_void>(),
        ..Default::default()
    };
    logfile.Anonymous1.ProcessTraceMode =
        PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    logfile.Anonymous2.EventRecordCallback = Some(on_event);

    // SAFETY: `logfile` is fully set up and outlives the call. The name buffer is NUL-terminated
    // and outlives it too. The context points to the shared state, which stays alive because
    // the caller holds `shared` until this function returns.
    let handle = unsafe { OpenTraceW(&raw mut logfile) };
    if handle.Value == INVALID_HANDLE {
        tracing::warn!("could not open the trace session for reading");
        return;
    }
    // SAFETY: `handle` was just returned by `OpenTraceW`. `ProcessTrace` blocks until the
    // session stops and calls `on_event` on this thread.
    let status = unsafe { ProcessTrace(&[handle], None, None) };
    // SAFETY: `handle` is still the one `OpenTraceW` returned, and is closed only here.
    let _ = unsafe { CloseTrace(handle) };
    if status != ERROR_SUCCESS && !stopping.load(Ordering::Acquire) {
        tracing::warn!(
            code = status.0,
            "reading network events ended with an error"
        );
    }
}

/// Called by Windows for every event, on the thread that runs `ProcessTrace`. It must not panic
/// and must be quick.
unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    // A panic must not unwind into Windows.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Windows passes a record that is valid for the duration of the call.
        let Some(record) = (unsafe { record.as_ref() }) else {
            return;
        };
        // SAFETY: the context is the shared state given to `OpenTraceW`, alive until
        // `ProcessTrace` returns.
        let Some(shared) = (unsafe { record.UserContext.cast::<Shared>().as_ref() }) else {
            return;
        };
        let payload: &[u8] = if record.UserData.is_null() || record.UserDataLength == 0 {
            &[]
        } else {
            // SAFETY: `UserData` points to `UserDataLength` readable bytes for the call.
            unsafe {
                std::slice::from_raw_parts(
                    record.UserData.cast::<u8>(),
                    usize::from(record.UserDataLength),
                )
            }
        };
        let header = &record.EventHeader;
        let descriptor = header.EventDescriptor;

        if header.ProviderId == KERNEL_NETWORK {
            let Some(flow) = kernel_network::parse(descriptor.Id, descriptor.Version, payload)
            else {
                return;
            };
            // Programs talking to each other on this PC are not network use.
            if flow.is_loopback() {
                return;
            }
            let mut collected = shared.lock().unwrap_or_else(PoisonError::into_inner);
            let remote = flow.remote();
            let key = if collected.bytes.len() < MAX_FLOWS
                || collected.bytes.contains_key(&(flow.pid, remote))
            {
                (flow.pid, remote)
            } else {
                (flow.pid, IpAddr::V4(Ipv4Addr::UNSPECIFIED))
            };
            let entry = collected.bytes.entry(key).or_default();
            let bytes = u64::from(flow.bytes);
            match flow.direction {
                Direction::Sent => entry.sent = entry.sent.saturating_add(bytes),
                Direction::Received => entry.received = entry.received.saturating_add(bytes),
            }
        } else if header.ProviderId == DNS_CLIENT {
            let Some(answer) =
                dns_client::parse(descriptor.Id, descriptor.Version, header.ProcessId, payload)
            else {
                return;
            };
            let mut collected = shared.lock().unwrap_or_else(PoisonError::into_inner);
            if collected.lookups.len() < MAX_PENDING_LOOKUPS {
                collected.lookups.push(answer);
            }
        }
    }));
}

/// Properties of a session, in the memory layout Windows wants: the struct, then the names.
struct Properties {
    /// Eight-byte units, so the struct inside is aligned.
    buffer: Vec<u64>,
}

impl Properties {
    fn new(name: &[u16]) -> Self {
        // The names start at the next multiple of eight bytes after the struct.
        let units = size_of::<EVENT_TRACE_PROPERTIES>().div_ceil(8);
        let names_at = units * 8;
        let total = names_at + NAME_ROOM;
        let mut buffer = vec![0_u64; total.div_ceil(8)];

        // SAFETY: the buffer is zeroed, aligned to eight bytes and at least `total` bytes long,
        // so a properties struct fits at the start and the name fits right after it.
        unsafe {
            let properties = buffer.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>();
            (*properties).Wnode.BufferSize = u32::try_from(total).unwrap_or(0);
            (*properties).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            // Timestamps from the performance counter.
            (*properties).Wnode.ClientContext = 1;
            (*properties).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
            // Hand events over about once a second.
            (*properties).FlushTimer = 1;
            (*properties).BufferSize = 64;
            (*properties).MinimumBuffers = 4;
            (*properties).LoggerNameOffset = u32::try_from(names_at).unwrap_or(0);
            let destination = buffer.as_mut_ptr().add(units).cast::<u16>();
            std::ptr::copy_nonoverlapping(
                name.as_ptr(),
                destination,
                name.len().min(NAME_ROOM / 2),
            );
        }
        Self { buffer }
    }

    fn as_mut_ptr(&mut self) -> *mut EVENT_TRACE_PROPERTIES {
        self.buffer.as_mut_ptr().cast()
    }
}

fn start_trace(control: &mut CONTROLTRACE_HANDLE, name: &[u16]) -> WIN32_ERROR {
    let mut properties = Properties::new(name);
    // SAFETY: `control` is a valid out pointer; the name is NUL-terminated; the properties
    // buffer is valid, aligned and large enough, and lives until the call returns.
    unsafe {
        StartTraceW(
            &raw mut *control,
            PCWSTR(name.as_ptr()),
            properties.as_mut_ptr(),
        )
    }
}

/// Stops the session called `name`. With a null `control` the name picks the session.
fn stop_trace(control: CONTROLTRACE_HANDLE, name: &[u16]) {
    let mut properties = Properties::new(name);
    // SAFETY: the name is NUL-terminated; the properties buffer is valid, aligned and large
    // enough, and lives until the call returns. A failure (the session is already gone) is fine.
    let _ = unsafe {
        ControlTraceW(
            control,
            PCWSTR(name.as_ptr()),
            properties.as_mut_ptr(),
            EVENT_TRACE_CONTROL_STOP,
        )
    };
}

/// How many events the session lost so far: events Windows had no room for, and buffers it could
/// not hand over in time. `None` when the session cannot be asked.
fn lost_events(control: CONTROLTRACE_HANDLE, name: &[u16]) -> Option<u64> {
    let mut properties = Properties::new(name);
    // SAFETY: the name is NUL-terminated; the properties buffer is valid, aligned and large
    // enough, and lives until the call returns.
    let status = unsafe {
        ControlTraceW(
            control,
            PCWSTR(name.as_ptr()),
            properties.as_mut_ptr(),
            EVENT_TRACE_CONTROL_QUERY,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    // SAFETY: the call succeeded, so Windows filled in the struct at the start of the buffer.
    let (events, buffers) = unsafe {
        let filled = properties.as_mut_ptr();
        ((*filled).EventsLost, (*filled).RealTimeBuffersLost)
    };
    Some(u64::from(events) + u64::from(buffers))
}

/// `text` as UTF-16 with a closing NUL.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_session_after_the_program_so_two_copies_do_not_meet() {
        let installed = name_for(r"c:\program files\spiderred\spiderred-service.exe");
        let built = name_for(r"d:\projekty\spiderred\target\debug\spiderred-service.exe");
        assert_ne!(installed, built);
        assert!(installed.starts_with("SpiderRed-"));
        assert_eq!(installed.len(), "SpiderRed-".len() + 8);
    }

    #[test]
    fn gives_the_same_name_to_the_same_program_every_time() {
        let path = r"c:\program files\spiderred\spiderred-service.exe";
        assert_eq!(name_for(path), name_for(path));
        assert_eq!(session_name(), session_name());
    }
}
