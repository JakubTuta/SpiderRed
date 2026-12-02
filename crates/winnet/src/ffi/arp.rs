//! One ARP request via `SendARP`. Active discovery, limited by ADR-015.

use std::net::Ipv4Addr;

use spiderred_core::model::MacAddress;
use spiderred_core::net_source::NetSourceError;
use windows::Win32::Foundation::{ERROR_BAD_NET_NAME, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::SendARP;

use super::os_error;

/// Size in bytes of the answer buffer: two `ULONG`s, as `SendARP` requires.
const BUFFER_BYTES: u32 = 8;

/// Sends one ARP request for `target` and waits for the answer (Windows gives up after a few
/// seconds). `Ok(None)` means nobody answered.
///
/// Windows Vista and later report "no reply" as `ERROR_BAD_NET_NAME`. Any other error code
/// (for example `ERROR_NOT_FOUND`, `ERROR_NOT_SUPPORTED`) is returned as an error.
pub(crate) fn probe(target: Ipv4Addr) -> Result<Option<MacAddress>, NetSourceError> {
    let mut buffer = [0u32; 2];
    let mut length = BUFFER_BYTES;
    // `IPAddr` holds the four octets in network byte order, so they are copied as-is.
    let destination = u32::from_ne_bytes(target.octets());

    // SAFETY: `buffer` is a live array of two `u32` (8 bytes), the minimum `SendARP` needs, and
    // `length` is a live `u32` that holds its size in bytes. Both pointers are valid and
    // exclusively borrowed for the call. A source address of zero means "any interface".
    let code = unsafe { SendARP(destination, 0, buffer.as_mut_ptr().cast(), &raw mut length) };

    if code == NO_ERROR.0 {
        Ok(read_mac(buffer, length))
    } else if code == ERROR_BAD_NET_NAME.0 {
        Ok(None)
    } else {
        Err(os_error("SendARP", code))
    }
}

/// The hardware address in the first six bytes of the answer, if it is a usable device address.
fn read_mac(buffer: [u32; 2], length: u32) -> Option<MacAddress> {
    if length < 6 {
        return None;
    }
    let [b0, b1, b2, b3] = buffer[0].to_ne_bytes();
    let [b4, b5, ..] = buffer[1].to_ne_bytes();
    let mac = MacAddress::new([b0, b1, b2, b3, b4, b5]);
    (!mac.is_zero() && !mac.is_multicast()).then_some(mac)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two `u32` Windows would fill from these eight bytes (memory order).
    fn buffer_of(bytes: [u8; 8]) -> [u32; 2] {
        let (low, high) = bytes.split_at(4);
        [
            u32::from_ne_bytes(low.try_into().unwrap()),
            u32::from_ne_bytes(high.try_into().unwrap()),
        ]
    }

    #[test]
    fn reads_the_first_six_bytes_as_the_hardware_address() {
        let buffer = buffer_of([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e, 0xaa, 0xbb]);
        assert_eq!(
            read_mac(buffer, 6),
            Some(MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e]))
        );
    }

    #[test]
    fn ignores_short_zero_and_group_addresses() {
        let device = buffer_of([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e, 0, 0]);
        assert_eq!(read_mac(device, 4), None, "too short");
        assert_eq!(read_mac([0, 0], 6), None, "all zero");
        let group = buffer_of([0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0]);
        assert_eq!(read_mac(group, 6), None, "broadcast");
    }
}
