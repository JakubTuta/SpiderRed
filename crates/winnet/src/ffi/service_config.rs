//! Service settings that the `windows-service` crate does not offer.

use std::ffi::c_void;

use windows::Win32::System::Services::{
    ChangeServiceConfig2W, SC_HANDLE, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
    SERVICE_REQUIRED_PRIVILEGES_INFOW,
};
use windows::core::PWSTR;

/// Limits the service's token to the privileges in `privileges` (names such as
/// `SeChangeNotifyPrivilege`). The others are removed when the service starts.
///
/// `service` is a service handle opened with the right to change its configuration.
pub(crate) fn set_required_privileges(
    service: *mut c_void,
    privileges: &[&str],
) -> Result<(), u32> {
    // A list of names, each ended by a NUL, and one more NUL at the end.
    let mut multi_string: Vec<u16> = privileges
        .iter()
        .flat_map(|name| name.encode_utf16().chain(std::iter::once(0)))
        .collect();
    multi_string.push(0);
    let mut info = SERVICE_REQUIRED_PRIVILEGES_INFOW {
        pmszRequiredPrivileges: PWSTR(multi_string.as_mut_ptr()),
    };
    // SAFETY: `service` is a live service handle that the caller opened with permission to
    // change its configuration. `info` points to `multi_string`, which stays alive and
    // unchanged until the call returns, and the system copies what it needs.
    unsafe {
        ChangeServiceConfig2W(
            SC_HANDLE(service),
            SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
            Some((&raw mut info).cast::<c_void>()),
        )
    }
    .map_err(|error| u32::try_from(error.code().0 & 0xFFFF).unwrap_or(0))
}
