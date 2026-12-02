//! Socket options that the standard library does not offer.

use std::net::{Ipv4Addr, UdpSocket};
use std::os::windows::io::AsRawSocket;

use spiderred_core::net_source::NetSourceError;
use windows::Win32::Networking::WinSock::{
    IP_MULTICAST_IF, IPPROTO_IP, SOCKET, WSAGetLastError, setsockopt,
};

use super::os_error;

/// Makes multicast packets from `socket` leave through the adapter that owns `local`.
///
/// Without this Windows picks the adapter by route metric, which may be a VPN or a virtual
/// switch instead of the home network.
pub(crate) fn set_multicast_interface(
    socket: &UdpSocket,
    local: Ipv4Addr,
) -> Result<(), NetSourceError> {
    // `IP_MULTICAST_IF` takes an `IN_ADDR`: the four octets in network byte order.
    let value = local.octets();
    let raw = usize::try_from(socket.as_raw_socket())
        .map_err(|_| NetSourceError::Other("socket handle is out of range".to_owned()))?;

    // SAFETY: `raw` is the handle of a socket that `socket` keeps open for the whole call, and
    // `value` is a live four-byte array, which is the size `IP_MULTICAST_IF` expects. Nothing is
    // retained after the call returns.
    let result = unsafe { setsockopt(SOCKET(raw), IPPROTO_IP.0, IP_MULTICAST_IF, Some(&value)) };
    if result == 0 {
        return Ok(());
    }
    // SAFETY: `WSAGetLastError` only reads the error code of the calling thread.
    let code = unsafe { WSAGetLastError() };
    Err(os_error(
        "setsockopt(IP_MULTICAST_IF)",
        u32::try_from(code.0).unwrap_or(0),
    ))
}
