//! Raw Windows API calls. Each submodule exposes a safe function that returns plain Rust data.

pub(crate) mod acl;
pub(crate) mod adapters;
pub(crate) mod arp;
pub(crate) mod dpapi;
pub(crate) mod etw;
pub(crate) mod firewall;
pub(crate) mod icmp;
pub(crate) mod if_counters;
pub(crate) mod neighbors;
pub(crate) mod power;
pub(crate) mod process;
pub(crate) mod service_config;
pub(crate) mod service_main;
pub(crate) mod sockaddr;
pub(crate) mod socket;
pub(crate) mod tcp;
pub(crate) mod token;
pub(crate) mod version_info;
pub(crate) mod wfp;
pub(crate) mod winhttp;

use spiderred_core::net_source::NetSourceError;

/// Builds the error for a failed Windows API call.
pub(crate) fn os_error(operation: &'static str, code: u32) -> NetSourceError {
    NetSourceError::Os { operation, code }
}

/// How often to retry a call whose result size changes between calls.
pub(crate) const MAX_ATTEMPTS: usize = 5;

/// A zeroed buffer of at least `bytes` bytes, aligned to 8 bytes.
pub(crate) fn aligned_buffer(bytes: u32) -> Vec<u64> {
    let bytes = usize::try_from(bytes).unwrap_or(usize::MAX / 2);
    vec![0u64; bytes.div_ceil(8)]
}
