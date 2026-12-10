//! What a network adapter has counted, via `GetIfEntry2`. Needs no rights.

use spiderred_core::net_source::{AdapterCounters, NetSourceError};
use windows::Win32::NetworkManagement::IpHelper::{GetIfEntry2, MIB_IF_ROW2};

use super::os_error;

/// The counters of the adapter with Windows interface index `interface_index`.
pub(crate) fn read(interface_index: u32) -> Result<AdapterCounters, NetSourceError> {
    let mut row = MIB_IF_ROW2 {
        InterfaceIndex: interface_index,
        ..Default::default()
    };
    // SAFETY: `row` is a valid, writable MIB_IF_ROW2 that lives for the whole call. Windows reads
    // `InterfaceIndex` from it and writes the rest.
    let code = unsafe { GetIfEntry2(&raw mut row) };
    if code.0 != 0 {
        return Err(os_error("GetIfEntry2", code.0));
    }
    Ok(AdapterCounters {
        interface_index,
        received_bytes: row.InOctets,
        sent_bytes: row.OutOctets,
        receive_errors: row.InErrors,
        receive_discards: row.InDiscards,
        send_errors: row.OutErrors,
        send_discards: row.OutDiscards,
    })
}
