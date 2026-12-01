//! Conversion of Windows socket address structures to [`IpAddr`].

use std::mem::size_of;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, SOCKADDR_IN, SOCKADDR_IN6, SOCKADDR_INET, SOCKET_ADDRESS,
};

/// Reads the address out of a `SOCKADDR_INET` union. `None` for other address families.
pub(crate) fn ip_from_inet(address: &SOCKADDR_INET) -> Option<IpAddr> {
    // SAFETY: `si_family` is the first field of every variant of the union and Windows always
    // initializes it, so reading it is valid whichever variant was written.
    let family = unsafe { address.si_family };
    if family == AF_INET {
        // SAFETY: the family says IPv4, so the `Ipv4` variant is the initialized one.
        let raw = unsafe { address.Ipv4.sin_addr.S_un.S_addr };
        Some(IpAddr::V4(Ipv4Addr::from(raw.to_ne_bytes())))
    } else if family == AF_INET6 {
        // SAFETY: the family says IPv6, so the `Ipv6` variant is the initialized one.
        let bytes = unsafe { address.Ipv6.sin6_addr.u.Byte };
        Some(IpAddr::V6(Ipv6Addr::from(bytes)))
    } else {
        None
    }
}

/// Reads the address out of a `SOCKET_ADDRESS` (pointer plus length).
///
/// # Safety
///
/// `address.lpSockaddr` must be null or point to at least `address.iSockaddrLength` readable
/// bytes. Addresses filled in by `GetAdaptersAddresses` satisfy this while their buffer lives.
pub(crate) unsafe fn ip_from_socket_address(address: &SOCKET_ADDRESS) -> Option<IpAddr> {
    let pointer = address.lpSockaddr;
    let length = usize::try_from(address.iSockaddrLength).ok()?;
    if pointer.is_null() || length < size_of::<u16>() {
        return None;
    }
    // SAFETY: non-null and at least two bytes are readable (checked above); unaligned read
    // avoids assuming anything about the buffer layout.
    let family = unsafe { std::ptr::addr_of!((*pointer).sa_family).read_unaligned() };
    if family == AF_INET && length >= size_of::<SOCKADDR_IN>() {
        // SAFETY: the length was checked to cover a whole `SOCKADDR_IN`.
        let socket = unsafe { pointer.cast::<SOCKADDR_IN>().read_unaligned() };
        // SAFETY: `S_addr` is the plain 32-bit view of the address union.
        let raw = unsafe { socket.sin_addr.S_un.S_addr };
        Some(IpAddr::V4(Ipv4Addr::from(raw.to_ne_bytes())))
    } else if family == AF_INET6 && length >= size_of::<SOCKADDR_IN6>() {
        // SAFETY: the length was checked to cover a whole `SOCKADDR_IN6`.
        let socket = unsafe { pointer.cast::<SOCKADDR_IN6>().read_unaligned() };
        // SAFETY: `Byte` is the plain byte view of the address union.
        let bytes = unsafe { socket.sin6_addr.u.Byte };
        Some(IpAddr::V6(Ipv6Addr::from(bytes)))
    } else {
        None
    }
}
