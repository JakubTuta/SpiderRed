//! What rights the program on the other end of a loopback connection has (ADR-030).
//!
//! The service finds the program from the connection itself: the address and port a request
//! came from name one row of the TCP table, and that row names the process. Its token says
//! whether it belongs to the Administrators group.

use std::net::SocketAddr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use spiderred_core::net_source::{CallerRights, NetSourceError, RawConnection, TcpState};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HANDLE};
use windows::Win32::Security::{
    CreateWellKnownSid, EqualSid, GetTokenInformation, PSID, SECURITY_MAX_SID_SIZE,
    SID_AND_ATTRIBUTES, TOKEN_GROUPS, TOKEN_QUERY, TokenGroups, WinBuiltinAdministratorsSid,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

use super::{MAX_ATTEMPTS, aligned_buffer, os_error, tcp};

/// What rights the program has that holds the `client` end of a connection to `server`.
///
/// `Unknown` when no program is found for the connection, or when Windows does not let the
/// service look at it. A program that cannot be looked at gets no rights.
pub(crate) fn caller_rights(
    client: SocketAddr,
    server: SocketAddr,
) -> Result<CallerRights, NetSourceError> {
    let connections = tcp::list()?;
    let Some(pid) = owner_of(&connections, client, server) else {
        return Ok(CallerRights::Unknown);
    };
    rights_of_process(pid)
}

/// The process id of the program that holds the `client` end of the connection: the row whose
/// own end is `client` and whose other end is `server`. The row of the server's end has them the
/// other way round and is left alone.
fn owner_of(connections: &[RawConnection], client: SocketAddr, server: SocketAddr) -> Option<u32> {
    let client = (client.ip().to_canonical(), client.port());
    let server = (server.ip().to_canonical(), server.port());
    connections
        .iter()
        .find(|row| {
            row.state == TcpState::Established
                && (row.local_ip.to_canonical(), row.local_port) == client
                && (row.remote_ip.to_canonical(), row.remote_port) == server
        })
        .map(|row| row.pid)
}

/// The rights of the process `pid`, from its access token.
pub(crate) fn rights_of_process(pid: u32) -> Result<CallerRights, NetSourceError> {
    // SAFETY: `OpenProcess` has no memory-safety preconditions; it returns a handle or error.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        // The program ended, or Windows keeps it private.
        return Ok(CallerRights::Unknown);
    };
    // SAFETY: `process` was just returned by `OpenProcess`, nothing else owns it, and the
    // `OwnedHandle` closes it exactly once on drop.
    let process = unsafe { OwnedHandle::from_raw_handle(process.0) };

    let mut token = HANDLE::default();
    // SAFETY: the process handle is valid for the call; `token` is a valid out pointer.
    if unsafe { OpenProcessToken(HANDLE(process.as_raw_handle()), TOKEN_QUERY, &raw mut token) }
        .is_err()
    {
        return Ok(CallerRights::Unknown);
    }
    // SAFETY: `token` was just returned by `OpenProcessToken`; nothing else owns it, and the
    // `OwnedHandle` closes it exactly once on drop.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };

    let administrators = administrators_sid()?;
    let groups = token_groups(HANDLE(token.as_raw_handle()))?;
    // SAFETY: on success the buffer starts with a `TOKEN_GROUPS` (8-byte aligned) followed by
    // `GroupCount` rows. The rows and the security identifiers they point to are stored in the
    // same buffer, and `groups` outlives every use below.
    let rows = unsafe {
        let table = groups.as_ptr().cast::<TOKEN_GROUPS>();
        let count = usize::try_from((*table).GroupCount).unwrap_or(0);
        let first = std::ptr::addr_of!((*table).Groups).cast::<SID_AND_ATTRIBUTES>();
        std::slice::from_raw_parts(first, count)
    };
    let is_administrator = rows.iter().any(|row| {
        // SAFETY: both are valid security identifiers: one from the token buffer, which is
        // alive, and one from `administrators`, which is too.
        let same = unsafe { EqualSid(row.Sid, PSID(administrators.as_ptr().cast_mut().cast())) };
        same.is_ok() && group_counts(row.Attributes)
    });
    Ok(if is_administrator {
        CallerRights::Administrator
    } else {
        CallerRights::Standard
    })
}

/// `SE_GROUP_ENABLED`: the group is switched on in the token.
const GROUP_ENABLED: u32 = 0x0000_0004;

/// `SE_GROUP_USE_FOR_DENY_ONLY`: the group is only used to refuse access.
const GROUP_DENY_ONLY: u32 = 0x0000_0010;

/// Whether a group of the token makes its owner a member. An administrator that has not
/// elevated (UAC) has the group as "deny only": still an administrator, who would be asked by
/// Windows before doing anything that needs the rights. An ordinary account has no such group.
const fn group_counts(attributes: u32) -> bool {
    attributes & (GROUP_ENABLED | GROUP_DENY_ONLY) != 0
}

/// The security identifier of the Administrators group.
fn administrators_sid() -> Result<Vec<u32>, NetSourceError> {
    // Four-byte units keep the buffer aligned the way the system expects.
    let mut buffer = vec![0_u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(4)];
    let mut size = SECURITY_MAX_SID_SIZE;
    // SAFETY: the buffer is at least `size` bytes; `size` is a valid in/out pointer; no domain
    // is needed for a well-known group.
    unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            None,
            Some(PSID(buffer.as_mut_ptr().cast())),
            &raw mut size,
        )
    }
    .map_err(|error| os("CreateWellKnownSid", &error))?;
    Ok(buffer)
}

/// The groups of a token, in an aligned buffer that starts with a `TOKEN_GROUPS`.
fn token_groups(token: HANDLE) -> Result<Vec<u64>, NetSourceError> {
    let mut size: u32 = 0;
    for _ in 0..MAX_ATTEMPTS {
        let mut buffer = aligned_buffer(size);
        let pointer = (size != 0).then(|| buffer.as_mut_ptr().cast::<core::ffi::c_void>());
        // SAFETY: the token was opened with `TOKEN_QUERY`; when `pointer` is set it addresses
        // a zeroed, 8-byte aligned buffer of at least `size` bytes; `size` is a valid in/out
        // pointer.
        let result =
            unsafe { GetTokenInformation(token, TokenGroups, pointer, size, &raw mut size) };
        match result {
            Ok(()) => return Ok(buffer),
            Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {}
            Err(error) => return Err(os("GetTokenInformation", &error)),
        }
    }
    Err(os_error("GetTokenInformation", ERROR_INSUFFICIENT_BUFFER.0))
}

fn os(operation: &'static str, error: &windows::core::Error) -> NetSourceError {
    // The HRESULT of a Win32 error keeps the error number in its low 16 bits.
    os_error(
        operation,
        u32::try_from(error.code().0 & 0xFFFF).unwrap_or(0),
    )
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use spiderred_core::net_source::ProcessLabel;

    use super::*;

    fn row(local: u16, remote: u16, pid: u32, state: TcpState) -> RawConnection {
        RawConnection {
            local_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            local_port: local,
            remote_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            remote_port: remote,
            state,
            pid,
            process: ProcessLabel::Unknown,
        }
    }

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, port))
    }

    #[test]
    fn finds_the_program_at_the_client_end_and_not_the_server_end() {
        let table = [
            // The service's own end: local is the server.
            row(47_821, 50_000, 111, TcpState::Established),
            // The client's end.
            row(50_000, 47_821, 222, TcpState::Established),
        ];
        assert_eq!(owner_of(&table, addr(50_000), addr(47_821)), Some(222));
    }

    #[test]
    fn finds_nobody_for_a_connection_that_is_not_in_the_table() {
        let table = [row(50_000, 47_821, 222, TcpState::Established)];
        assert_eq!(owner_of(&table, addr(50_001), addr(47_821)), None);
        assert_eq!(owner_of(&table, addr(50_000), addr(47_822)), None);
        assert_eq!(owner_of(&[], addr(50_000), addr(47_821)), None);
    }

    #[test]
    fn ignores_a_connection_that_is_not_open_any_more() {
        let table = [row(50_000, 47_821, 222, TcpState::TimeWait)];
        assert_eq!(owner_of(&table, addr(50_000), addr(47_821)), None);
    }

    #[test]
    fn counts_an_enabled_group_and_a_deny_only_group_but_not_a_group_that_is_off() {
        assert!(group_counts(GROUP_ENABLED));
        assert!(group_counts(GROUP_DENY_ONLY));
        assert!(group_counts(GROUP_ENABLED | 0x2));
        assert!(!group_counts(0));
        assert!(!group_counts(0x2));
    }

    #[test]
    fn reads_the_rights_of_this_program_without_failing() {
        let rights = rights_of_process(std::process::id()).unwrap();
        assert!(matches!(
            rights,
            CallerRights::Administrator | CallerRights::Standard
        ));
    }

    #[test]
    fn gives_no_rights_to_a_program_that_does_not_exist() {
        // Process ids are multiples of four, so this one is never in use.
        assert_eq!(
            rights_of_process(u32::MAX - 1).unwrap(),
            CallerRights::Unknown
        );
    }
}
