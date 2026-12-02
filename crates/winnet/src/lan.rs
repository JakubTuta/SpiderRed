//! UDP and TCP exchanges with devices on the local network. Active discovery, limited by
//! ADR-015 (UDP) and ADR-017 (TCP).
//!
//! Plain `std` sockets: no unsafe code here. The one socket option `std` lacks (which adapter
//! multicast leaves through) is set in [`crate::ffi::socket`].

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use spiderred_core::net_source::{NetSourceError, TcpLimits, UdpQuery, UdpReply};

use crate::ffi::socket::set_multicast_interface;

/// Room for the largest UDP packet a home network sends.
const RECEIVE_BUFFER_BYTES: usize = 9000;
/// The longest a single exchange may listen, whatever the caller asks.
const MAX_LISTEN: Duration = Duration::from_secs(10);
/// The longest a single TCP exchange may take, whatever the caller asks.
const MAX_TCP_TIME: Duration = Duration::from_secs(10);
/// mDNS packets must be sent with this hop limit (RFC 6762, section 11).
const MDNS_TTL: u32 = 255;
/// Other multicast stays on the local link.
const LOCAL_TTL: u32 = 1;
const MDNS_PORT: u16 = 5353;

/// Sends `query.payload` and collects what comes back during `query.listen`.
///
/// For a unicast target only that device's answers count. For multicast, every device may
/// answer. The socket uses an ephemeral port and is closed when the function returns.
pub(crate) fn udp_exchange(query: &UdpQuery) -> Result<Vec<UdpReply>, NetSourceError> {
    let socket = UdpSocket::bind(SocketAddrV4::new(query.local, 0)).map_err(io_error("bind"))?;
    let multicast = query.target.ip().is_multicast();
    if multicast {
        set_multicast_interface(&socket, query.local)?;
        let ttl = if query.target.port() == MDNS_PORT {
            MDNS_TTL
        } else {
            LOCAL_TTL
        };
        socket
            .set_multicast_ttl_v4(ttl)
            .map_err(io_error("set TTL"))?;
        socket
            .set_multicast_loop_v4(false)
            .map_err(io_error("set loopback"))?;
    }
    socket
        .send_to(&query.payload, query.target)
        .map_err(io_error("send"))?;

    let deadline = Instant::now() + query.listen.min(MAX_LISTEN);
    let max_replies = query.max_replies.max(1);
    let mut buffer = vec![0u8; RECEIVE_BUFFER_BYTES];
    let mut replies = Vec::new();
    while replies.len() < max_replies {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        socket
            .set_read_timeout(Some(remaining))
            .map_err(io_error("set timeout"))?;
        match socket.recv_from(&mut buffer) {
            Ok((length, SocketAddr::V4(from))) => {
                // A unicast question is only answered by the device it was sent to.
                if !multicast && from.ip() != query.target.ip() {
                    continue;
                }
                if let Some(payload) = buffer.get(..length) {
                    replies.push(UdpReply {
                        from,
                        payload: payload.to_vec(),
                    });
                }
            }
            Ok((_, SocketAddr::V6(_))) => {}
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                break;
            }
            // Windows reports an earlier "port unreachable" on the next receive. Not an error.
            Err(error) if error.kind() == ErrorKind::ConnectionReset => {}
            Err(error) => return Err(io_error("receive")(error)),
        }
    }
    Ok(replies)
}

fn io_error(action: &'static str) -> impl FnOnce(std::io::Error) -> NetSourceError {
    move |error| NetSourceError::Other(format!("UDP {action} failed: {}", error.kind()))
}

/// Connects, sends `request` and reads until the other side closes the connection.
///
/// The whole exchange has to finish within `limits.timeout`. If the time runs out after some
/// bytes arrived (a device that keeps the connection open), those bytes are the answer. An
/// answer over `limits.max_bytes` is an error.
pub(crate) fn tcp_exchange(
    target: SocketAddrV4,
    request: &[u8],
    limits: TcpLimits,
) -> Result<Vec<u8>, NetSourceError> {
    let deadline = Instant::now() + limits.timeout.min(MAX_TCP_TIME);
    let mut stream = TcpStream::connect_timeout(&SocketAddr::V4(target), time_left(deadline)?)
        .map_err(io_error("connect"))?;
    stream
        .set_write_timeout(Some(time_left(deadline)?))
        .map_err(io_error("set timeout"))?;
    stream.write_all(request).map_err(io_error("send"))?;

    let mut answer = Vec::new();
    let mut buffer = [0u8; 4096];
    while let Ok(remaining) = time_left(deadline) {
        stream
            .set_read_timeout(Some(remaining))
            .map_err(io_error("set timeout"))?;
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(length) => {
                if answer.len() + length > limits.max_bytes {
                    return Err(NetSourceError::Other("TCP answer is too long".to_owned()));
                }
                answer.extend_from_slice(buffer.get(..length).unwrap_or_default());
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                break;
            }
            Err(error) => return Err(io_error("receive")(error)),
        }
    }
    if answer.is_empty() {
        return Err(NetSourceError::Other(
            "TCP exchange got no answer".to_owned(),
        ));
    }
    Ok(answer)
}

fn time_left(deadline: Instant) -> Result<Duration, NetSourceError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        Err(NetSourceError::Other("TCP exchange timed out".to_owned()))
    } else {
        Ok(remaining)
    }
}
