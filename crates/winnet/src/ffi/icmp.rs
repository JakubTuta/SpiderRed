//! One ICMP echo request ("ping") through `IcmpSendEcho`. Needs no rights.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use spiderred_core::net_source::NetSourceError;
use windows::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, IP_SUCCESS, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
};

use super::{aligned_buffer, os_error};

/// The request carries this many zero bytes, as `ping` does.
const PAYLOAD: [u8; 32] = [0; 32];

/// Room for one reply, its data, an ICMP error message and the status block Windows adds.
const REPLY_BYTES: u32 = 256;

/// Sends one echo request to `target` and waits up to `timeout` for the answer. `Ok(None)` for
/// no answer, or an answer that says the packet did not arrive.
pub(crate) fn echo(
    target: Ipv4Addr,
    timeout: Duration,
) -> Result<Option<Duration>, NetSourceError> {
    // SAFETY: no pointers are passed. The handle is closed below on every path.
    let handle = unsafe { IcmpCreateFile() }
        .map_err(|error| os_error("IcmpCreateFile", error.code().0.unsigned_abs()))?;
    let mut reply = aligned_buffer(REPLY_BYTES);
    let started = Instant::now();
    // SAFETY: `PAYLOAD` is valid for its length. `reply` is a writable, 8-aligned buffer of
    // `REPLY_BYTES` bytes, enough for one reply with the data it echoes. Both outlive the call,
    // which is synchronous. The options pointer is null (defaults).
    let replies = unsafe {
        IcmpSendEcho(
            handle,
            u32::from_ne_bytes(target.octets()),
            PAYLOAD.as_ptr().cast(),
            u16::try_from(PAYLOAD.len()).unwrap_or(0),
            None,
            reply.as_mut_ptr().cast(),
            REPLY_BYTES,
            u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX),
        )
    };
    let took = started.elapsed();
    // SAFETY: `handle` came from `IcmpCreateFile` above and is closed once.
    let _ = unsafe { IcmpCloseHandle(handle) };
    if replies == 0 {
        return Ok(None);
    }
    // SAFETY: Windows wrote `replies` (at least one) `ICMP_ECHO_REPLY` at the start of the
    // 8-aligned buffer, which is at least as big as the struct.
    let status = unsafe { reply.as_ptr().cast::<ICMP_ECHO_REPLY>().read() }.Status;
    Ok((status == IP_SUCCESS).then_some(took))
}
