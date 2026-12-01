//! The neighbor (ARP / NDP) table via `GetIpNetTable2`.

use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{NeighborState, NetSourceError, RawNeighbor};
use windows::Win32::Foundation::NO_ERROR;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIpNetTable2, MIB_IPNET_ROW2, MIB_IPNET_TABLE2,
};
use windows::Win32::Networking::WinSock::AF_UNSPEC;

use super::os_error;
use super::sockaddr::ip_from_inet;

/// Frees a table allocated by Windows when dropped.
struct TableGuard(*mut MIB_IPNET_TABLE2);

impl Drop for TableGuard {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a successful `GetIpNetTable2` call and is freed
        // exactly once, here.
        unsafe { FreeMibTable(self.0.cast_const().cast()) };
    }
}

/// Reads every neighbor entry for IPv4 and IPv6.
pub(crate) fn list() -> Result<Vec<RawNeighbor>, NetSourceError> {
    let mut table: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
    // SAFETY: `table` is a valid out pointer; Windows allocates the table.
    let code = unsafe { GetIpNetTable2(AF_UNSPEC, &raw mut table) };
    if code != NO_ERROR || table.is_null() {
        return Err(os_error("GetIpNetTable2", code.0));
    }
    let guard = TableGuard(table);

    // SAFETY: on success `table` points to a `MIB_IPNET_TABLE2` followed in memory by
    // `NumEntries` rows. The row pointer is derived with `addr_of!` from the table pointer, so
    // it keeps provenance over the whole allocation. The guard keeps the table alive.
    let rows = unsafe {
        let count = usize::try_from((*guard.0).NumEntries).unwrap_or(0);
        let first = std::ptr::addr_of!((*guard.0).Table).cast::<MIB_IPNET_ROW2>();
        std::slice::from_raw_parts(first, count)
    };
    Ok(rows.iter().filter_map(read_row).collect())
}

fn read_row(row: &MIB_IPNET_ROW2) -> Option<RawNeighbor> {
    if row.PhysicalAddressLength != 6 {
        return None;
    }
    let [m0, m1, m2, m3, m4, m5, ..] = row.PhysicalAddress;
    let state = match row.State.0 {
        0 => NeighborState::Unreachable,
        1 => NeighborState::Incomplete,
        2 => NeighborState::Probe,
        3 => NeighborState::Delay,
        4 => NeighborState::Stale,
        5 => NeighborState::Reachable,
        6 => NeighborState::Permanent,
        _ => return None,
    };
    Some(RawNeighbor {
        interface_index: row.InterfaceIndex,
        ip: ip_from_inet(&row.Address)?,
        mac: MacAddress::new([m0, m1, m2, m3, m4, m5]),
        state,
    })
}
