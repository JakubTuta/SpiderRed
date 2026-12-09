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
    Some(RawNeighbor {
        interface_index: row.InterfaceIndex,
        ip: ip_from_inet(&row.Address)?,
        mac: MacAddress::new([m0, m1, m2, m3, m4, m5]),
        state: state_from_code(row.State.0)?,
    })
}

/// The state Windows names with `code` (`NL_NEIGHBOR_STATE`). `None` for a number it does not
/// define, so a new state is skipped instead of guessed.
fn state_from_code(code: i32) -> Option<NeighborState> {
    Some(match code {
        0 => NeighborState::Unreachable,
        1 => NeighborState::Incomplete,
        2 => NeighborState::Probe,
        3 => NeighborState::Delay,
        4 => NeighborState::Stale,
        5 => NeighborState::Reachable,
        6 => NeighborState::Permanent,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use windows::Win32::Networking::WinSock::{
        NlnsDelay, NlnsIncomplete, NlnsPermanent, NlnsProbe, NlnsReachable, NlnsStale,
        NlnsUnreachable,
    };

    use super::*;

    #[test]
    fn maps_every_state_windows_defines_and_nothing_else() {
        // The numbers are Windows': the constants say which state each one is.
        assert_eq!(
            state_from_code(NlnsUnreachable.0),
            Some(NeighborState::Unreachable)
        );
        assert_eq!(
            state_from_code(NlnsIncomplete.0),
            Some(NeighborState::Incomplete)
        );
        assert_eq!(state_from_code(NlnsProbe.0), Some(NeighborState::Probe));
        assert_eq!(state_from_code(NlnsDelay.0), Some(NeighborState::Delay));
        assert_eq!(state_from_code(NlnsStale.0), Some(NeighborState::Stale));
        assert_eq!(
            state_from_code(NlnsReachable.0),
            Some(NeighborState::Reachable)
        );
        assert_eq!(
            state_from_code(NlnsPermanent.0),
            Some(NeighborState::Permanent)
        );
        assert_eq!(state_from_code(7), None);
        assert_eq!(state_from_code(-1), None);
    }
}
