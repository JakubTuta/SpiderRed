//! Reading events of Event Tracing for Windows (ADR-021).
//!
//! The Windows layer hands over the raw event: the provider's event number, its version and the
//! payload bytes. These parsers turn that into plain values. They never trust the bytes: every
//! read is bounds-checked, an event they do not know gives `None`, and nothing here can panic.

pub mod collected;
pub mod dns_client;
pub mod kernel_network;

/// Reads fixed-size values from a payload, in the order the event describes them.
struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    /// The next `N` bytes, or `None` when the payload is shorter.
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.bytes.split_first_chunk::<N>()?;
        self.bytes = rest;
        Some(*head)
    }

    fn u32_le(&mut self) -> Option<u32> {
        self.take::<4>().map(u32::from_le_bytes)
    }

    /// UTF-16 text that ends with a zero. `None` when it has no end within `max_units`
    /// characters, runs past the payload, or is not valid UTF-16.
    fn utf16_text(&mut self, max_units: usize) -> Option<String> {
        let mut units = Vec::new();
        loop {
            let unit = u16::from_le_bytes(self.take::<2>()?);
            if unit == 0 {
                break;
            }
            if units.len() == max_units {
                return None;
            }
            units.push(unit);
        }
        String::from_utf16(&units).ok()
    }
}
