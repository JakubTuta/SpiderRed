//! The TCP connection table with owning process ids, via `GetExtendedTcpTable`.

use std::mem::{offset_of, size_of};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use spiderred_core::net_source::{NetSourceError, ProcessLabel, RawConnection, TcpState};
use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
};
use windows::Win32::Networking::WinSock::{ADDRESS_FAMILY, AF_INET, AF_INET6};

use super::{MAX_ATTEMPTS, aligned_buffer, os_error};

/// Reads all IPv4 and IPv6 TCP connections. The `process` of each row is
/// [`ProcessLabel::Unknown`]; the caller fills it in from the process id.
pub(crate) fn list() -> Result<Vec<RawConnection>, NetSourceError> {
    let v4 = fetch(AF_INET)?;
    let v6 = fetch(AF_INET6)?;
    let mut connections = Vec::new();

    // SAFETY: `v4` was filled by a successful IPv4 call, so it holds a
    // `MIB_TCPTABLE_OWNER_PID` followed by `dwNumEntries` rows, and it outlives this block. The
    // count is cut down to the rows that fit in the buffer, in case the number is wrong.
    let rows = unsafe {
        let table = v4.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
        let count = rows_that_fit(
            v4.len() * size_of::<u64>(),
            offset_of!(MIB_TCPTABLE_OWNER_PID, table),
            size_of::<MIB_TCPROW_OWNER_PID>(),
            usize::try_from((*table).dwNumEntries).unwrap_or(0),
        );
        let first = std::ptr::addr_of!((*table).table).cast::<MIB_TCPROW_OWNER_PID>();
        std::slice::from_raw_parts(first, count)
    };
    connections.extend(rows.iter().map(|row| RawConnection {
        local_ip: IpAddr::V4(Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes())),
        local_port: port(row.dwLocalPort),
        remote_ip: IpAddr::V4(Ipv4Addr::from(row.dwRemoteAddr.to_ne_bytes())),
        remote_port: port(row.dwRemotePort),
        state: state(row.dwState),
        pid: row.dwOwningPid,
        process: ProcessLabel::Unknown,
    }));

    // SAFETY: as above, for the IPv6 table.
    let rows = unsafe {
        let table = v6.as_ptr().cast::<MIB_TCP6TABLE_OWNER_PID>();
        let count = rows_that_fit(
            v6.len() * size_of::<u64>(),
            offset_of!(MIB_TCP6TABLE_OWNER_PID, table),
            size_of::<MIB_TCP6ROW_OWNER_PID>(),
            usize::try_from((*table).dwNumEntries).unwrap_or(0),
        );
        let first = std::ptr::addr_of!((*table).table).cast::<MIB_TCP6ROW_OWNER_PID>();
        std::slice::from_raw_parts(first, count)
    };
    connections.extend(rows.iter().map(|row| RawConnection {
        local_ip: IpAddr::V6(Ipv6Addr::from(row.ucLocalAddr)),
        local_port: port(row.dwLocalPort),
        remote_ip: IpAddr::V6(Ipv6Addr::from(row.ucRemoteAddr)),
        remote_port: port(row.dwRemotePort),
        state: state(row.dwState),
        pid: row.dwOwningPid,
        process: ProcessLabel::Unknown,
    }));

    Ok(connections)
}

/// How many of the `claimed` rows really fit in a buffer of `buffer_bytes` that starts with a
/// header of `header_bytes`.
fn rows_that_fit(
    buffer_bytes: usize,
    header_bytes: usize,
    row_bytes: usize,
    claimed: usize,
) -> usize {
    buffer_bytes
        .saturating_sub(header_bytes)
        .checked_div(row_bytes)
        .map_or(0, |room| room.min(claimed))
}

/// Fetches the raw table for one address family into an aligned buffer.
fn fetch(family: ADDRESS_FAMILY) -> Result<Vec<u64>, NetSourceError> {
    let mut size: u32 = 0;
    for _ in 0..MAX_ATTEMPTS {
        let mut buffer = aligned_buffer(size);
        let pointer = (size != 0).then(|| buffer.as_mut_ptr().cast::<core::ffi::c_void>());
        // SAFETY: when `pointer` is set it addresses a zeroed, 8-byte aligned buffer of at
        // least `size` bytes; `size` is a valid in/out pointer.
        let code = unsafe {
            GetExtendedTcpTable(
                pointer,
                &raw mut size,
                false,
                u32::from(family.0),
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if code == 0 {
            return Ok(buffer);
        }
        if code != ERROR_INSUFFICIENT_BUFFER.0 {
            return Err(os_error("GetExtendedTcpTable", code));
        }
        // The table can grow between calls: leave some room.
        size = size.saturating_add(4096);
    }
    Err(os_error("GetExtendedTcpTable", ERROR_INSUFFICIENT_BUFFER.0))
}

/// Ports are stored in network byte order in the low 16 bits.
fn port(raw: u32) -> u16 {
    u16::from_be(u16::try_from(raw & 0xFFFF).unwrap_or_default())
}

fn state(raw: u32) -> TcpState {
    match raw {
        2 => TcpState::Listen,
        3 => TcpState::SynSent,
        4 => TcpState::SynReceived,
        5 => TcpState::Established,
        6 => TcpState::FinWait1,
        7 => TcpState::FinWait2,
        8 => TcpState::CloseWait,
        9 => TcpState::Closing,
        10 => TcpState::LastAck,
        11 => TcpState::TimeWait,
        12 => TcpState::DeleteTcb,
        _ => TcpState::Closed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_network_order_ports() {
        // Port 443 = 0x01BB; stored big-endian in the low two bytes.
        assert_eq!(port(u32::from_ne_bytes([0x01, 0xBB, 0, 0])), 443);
        assert_eq!(port(u32::from_ne_bytes([0x00, 0x50, 0, 0])), 80);
    }

    #[test]
    fn keeps_the_row_count_inside_the_buffer() {
        // A buffer of 4 + 3 rows of 24 bytes holds three rows, whatever the header claims.
        assert_eq!(rows_that_fit(4 + 3 * 24, 4, 24, 3), 3);
        assert_eq!(rows_that_fit(4 + 3 * 24, 4, 24, 1_000_000), 3);
        assert_eq!(rows_that_fit(4 + 3 * 24, 4, 24, 2), 2);
        assert_eq!(rows_that_fit(4 + 3 * 24 + 23, 4, 24, 9), 3, "no half rows");
        assert_eq!(rows_that_fit(2, 4, 24, 9), 0, "no room for the header");
        assert_eq!(rows_that_fit(100, 4, 0, 9), 0);
    }

    #[test]
    fn maps_known_states() {
        assert_eq!(state(5), TcpState::Established);
        assert_eq!(state(2), TcpState::Listen);
        assert_eq!(state(11), TcpState::TimeWait);
        assert_eq!(state(99), TcpState::Closed);
    }
}
