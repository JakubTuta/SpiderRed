//! Socket options that the standard library does not offer.

use std::mem::size_of;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};
use std::os::windows::io::{AsRawSocket, FromRawSocket, OwnedSocket};
use std::sync::OnceLock;

use spiderred_core::net_source::NetSourceError;
use windows::Win32::Networking::WinSock::{
    AF_INET, IN_ADDR, IN_ADDR_0, IP_MULTICAST_IF, IPPROTO, IPPROTO_IP, IPPROTO_TCP, IPPROTO_UDP,
    SO_EXCLUSIVEADDRUSE, SOCK_DGRAM, SOCK_STREAM, SOCKADDR, SOCKADDR_IN, SOCKET, SOL_SOCKET,
    WINSOCK_SOCKET_TYPE, WSADATA, WSAGetLastError, WSAStartup, bind, listen, setsockopt, socket,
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

/// The connections a listening TCP socket may queue before they are accepted.
const LISTEN_BACKLOG: i32 = 64;

/// Opens a UDP socket on `address` that no other program can share (`SO_EXCLUSIVEADDRUSE`).
/// Port 0 picks a free port.
pub(crate) fn bind_udp_exclusive(address: SocketAddrV4) -> Result<UdpSocket, NetSourceError> {
    let owned = exclusive_socket(SOCK_DGRAM, IPPROTO_UDP, address)?;
    Ok(UdpSocket::from(owned))
}

/// Opens a listening TCP socket on `address` that no other program can share
/// (`SO_EXCLUSIVEADDRUSE`). Port 0 picks a free port.
pub(crate) fn bind_tcp_exclusive(address: SocketAddrV4) -> Result<TcpListener, NetSourceError> {
    let owned = exclusive_socket(SOCK_STREAM, IPPROTO_TCP, address)?;
    let raw = raw_of(&owned)?;
    // SAFETY: `raw` is the handle of a bound socket that `owned` keeps open for the whole call.
    if unsafe { listen(raw, LISTEN_BACKLOG) } != 0 {
        return Err(last_error("listen"));
    }
    Ok(TcpListener::from(owned))
}

/// Creates a socket, forbids sharing its address and binds it.
fn exclusive_socket(
    kind: WINSOCK_SOCKET_TYPE,
    protocol: IPPROTO,
    address: SocketAddrV4,
) -> Result<OwnedSocket, NetSourceError> {
    start_winsock()?;
    // SAFETY: plain call with no pointers.
    let created = unsafe { socket(i32::from(AF_INET.0), kind, protocol.0) }
        .map_err(|_| last_error("socket"))?;
    let handle = u64::try_from(created.0)
        .map_err(|_| NetSourceError::Other("socket handle is out of range".to_owned()))?;
    // SAFETY: `created` is a socket this function just made and nothing else owns. `OwnedSocket`
    // takes it over, so it is closed on every error path below.
    let owned = unsafe { OwnedSocket::from_raw_socket(handle) };
    let raw = raw_of(&owned)?;

    let on = 1u32.to_ne_bytes();
    // SAFETY: `raw` stays open while `owned` lives, and `on` is the four-byte `BOOL` value that
    // `SO_EXCLUSIVEADDRUSE` expects. Nothing is kept after the call.
    if unsafe { setsockopt(raw, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, Some(&on)) } != 0 {
        return Err(last_error("setsockopt(SO_EXCLUSIVEADDRUSE)"));
    }

    let name = SOCKADDR_IN {
        sin_family: AF_INET,
        sin_port: address.port().to_be(),
        sin_addr: IN_ADDR {
            S_un: IN_ADDR_0 {
                S_addr: u32::from_ne_bytes(address.ip().octets()),
            },
        },
        sin_zero: [0; 8],
    };
    let length = i32::try_from(size_of::<SOCKADDR_IN>())
        .map_err(|_| NetSourceError::Other("address is too long".to_owned()))?;
    // SAFETY: `name` is a live, fully initialized `SOCKADDR_IN` and `length` is its size. `bind`
    // copies it and keeps no pointer.
    if unsafe { bind(raw, (&raw const name).cast::<SOCKADDR>(), length) } != 0 {
        return Err(last_error("bind"));
    }
    Ok(owned)
}

fn raw_of(socket: &OwnedSocket) -> Result<SOCKET, NetSourceError> {
    usize::try_from(socket.as_raw_socket())
        .map(SOCKET)
        .map_err(|_| NetSourceError::Other("socket handle is out of range".to_owned()))
}

/// Starts Winsock for this process, once. The standard library does the same on its first
/// socket, but a socket made here may come first.
fn start_winsock() -> Result<(), NetSourceError> {
    static STARTED: OnceLock<i32> = OnceLock::new();
    let code = *STARTED.get_or_init(|| {
        let mut data = WSADATA::default();
        // SAFETY: `data` is a valid, writable `WSADATA`. 0x0202 asks for Winsock 2.2.
        unsafe { WSAStartup(0x0202, &raw mut data) }
    });
    if code == 0 {
        Ok(())
    } else {
        Err(os_error("WSAStartup", u32::try_from(code).unwrap_or(0)))
    }
}

fn last_error(operation: &'static str) -> NetSourceError {
    // SAFETY: `WSAGetLastError` only reads the error code of the calling thread.
    let code = unsafe { WSAGetLastError() };
    os_error(operation, u32::try_from(code.0).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOPBACK: Ipv4Addr = Ipv4Addr::LOCALHOST;

    #[test]
    fn opens_a_udp_port_that_no_other_socket_can_share() {
        let first = bind_udp_exclusive(SocketAddrV4::new(LOOPBACK, 0)).unwrap();
        let port = first.local_addr().unwrap().port();
        let second = bind_udp_exclusive(SocketAddrV4::new(LOOPBACK, port));
        assert!(second.is_err(), "the port is taken");
        assert!(second.unwrap_err().is_port_in_use());
        let plain = UdpSocket::bind(SocketAddrV4::new(LOOPBACK, port));
        assert!(plain.is_err(), "an ordinary bind is refused too");
    }

    #[test]
    fn opens_a_tcp_port_that_accepts_connections() {
        let listener = bind_tcp_exclusive(SocketAddrV4::new(LOOPBACK, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = std::net::TcpStream::connect((LOOPBACK, port)).unwrap();
        let (_, from) = listener.accept().unwrap();
        assert_eq!(from.ip(), client.local_addr().unwrap().ip());
        let second = bind_tcp_exclusive(SocketAddrV4::new(LOOPBACK, port));
        assert!(second.unwrap_err().is_port_in_use());
    }

    #[test]
    fn frees_the_port_when_the_socket_is_dropped() {
        let first = bind_udp_exclusive(SocketAddrV4::new(LOOPBACK, 0)).unwrap();
        let port = first.local_addr().unwrap().port();
        drop(first);
        assert!(bind_udp_exclusive(SocketAddrV4::new(LOOPBACK, port)).is_ok());
    }

    #[test]
    fn answers_between_two_exclusive_udp_sockets() {
        let server = bind_udp_exclusive(SocketAddrV4::new(LOOPBACK, 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        let client = UdpSocket::bind((LOOPBACK, 0)).unwrap();
        client.send_to(b"ping", (LOOPBACK, port)).unwrap();
        let mut buffer = [0u8; 16];
        let (length, from) = server.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..length], b"ping");
        assert_eq!(from, client.local_addr().unwrap());
    }
}
