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
    move |error| NetSourceError::Io {
        operation: action,
        kind: error.kind(),
    }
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
                    return Err(NetSourceError::TooLarge {
                        what: "the TCP answer",
                    });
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
        return Err(NetSourceError::NoAnswer {
            operation: "TCP exchange",
        });
    }
    Ok(answer)
}

fn time_left(deadline: Instant) -> Result<Duration, NetSourceError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        Err(NetSourceError::TimedOut {
            operation: "TCP exchange",
        })
    } else {
        Ok(remaining)
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, TcpListener};

    use super::*;

    /// A server on a free loopback port that runs `serve` for the first connection.
    fn serve_once(
        serve: impl FnOnce(TcpStream) + Send + 'static,
    ) -> (SocketAddrV4, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let SocketAddr::V4(address) = listener.local_addr().unwrap() else {
            unreachable!("bound to an IPv4 address")
        };
        let thread = std::thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                serve(stream);
            }
        });
        (address, thread)
    }

    /// Reads the four bytes of the request. A server that closes with them unread makes Windows
    /// reset the connection, which is a different failure from the ones tested here.
    fn read_request(stream: &mut TcpStream) {
        stream.read_exact(&mut [0u8; 4]).unwrap();
    }

    fn limits(max_bytes: usize) -> TcpLimits {
        TcpLimits {
            timeout: Duration::from_secs(2),
            max_bytes,
        }
    }

    #[test]
    fn reads_the_answer_until_the_other_side_closes() {
        let (address, server) = serve_once(|mut stream| {
            read_request(&mut stream);
            stream.write_all(b"pong").unwrap();
        });
        let answer = tcp_exchange(address, b"ping", limits(1024)).unwrap();
        assert_eq!(answer, b"pong");
        server.join().unwrap();
    }

    #[test]
    fn refuses_an_answer_over_the_limit() {
        let (address, server) = serve_once(|mut stream| {
            read_request(&mut stream);
            stream.write_all(&[b'x'; 100]).unwrap();
        });
        let error = tcp_exchange(address, b"ping", limits(10)).unwrap_err();
        assert!(
            matches!(error, NetSourceError::TooLarge { .. }),
            "{error:?}"
        );
        server.join().unwrap();
    }

    #[test]
    fn says_there_was_no_answer_when_the_other_side_sends_nothing() {
        let (address, server) = serve_once(|mut stream| read_request(&mut stream));
        let error = tcp_exchange(address, b"ping", limits(1024)).unwrap_err();
        assert!(
            matches!(error, NetSourceError::NoAnswer { .. }),
            "{error:?}"
        );
        server.join().unwrap();
    }

    #[test]
    fn keeps_what_arrived_when_the_other_side_stays_silent_afterwards() {
        let (address, server) = serve_once(|mut stream| {
            read_request(&mut stream);
            stream.write_all(b"part").unwrap();
            // Holds the connection open past the time the caller waits.
            std::thread::sleep(Duration::from_millis(600));
        });
        let short = TcpLimits {
            timeout: Duration::from_millis(300),
            max_bytes: 1024,
        };
        assert_eq!(tcp_exchange(address, b"ping", short).unwrap(), b"part");
        server.join().unwrap();
    }

    #[test]
    fn times_out_when_no_time_is_left() {
        let (address, _server) = serve_once(drop);
        let none = TcpLimits {
            timeout: Duration::ZERO,
            max_bytes: 1024,
        };
        let error = tcp_exchange(address, b"ping", none).unwrap_err();
        assert!(
            matches!(error, NetSourceError::TimedOut { .. }),
            "{error:?}"
        );
    }

    #[test]
    fn says_the_connection_failed_when_nothing_listens() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let SocketAddr::V4(address) = listener.local_addr().unwrap() else {
            unreachable!("bound to an IPv4 address")
        };
        drop(listener);
        let error = tcp_exchange(address, b"ping", limits(1024)).unwrap_err();
        assert!(
            matches!(
                error,
                NetSourceError::Io {
                    operation: "connect",
                    ..
                }
            ),
            "{error:?}"
        );
    }
}
