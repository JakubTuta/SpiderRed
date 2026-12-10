use std::fmt;
use std::str::FromStr;

/// A 48-bit hardware (MAC) address.
///
/// Displays as lowercase colon-separated hex (`aa:bb:cc:dd:ee:ff`), the canonical
/// form used in the database and on the wire.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MacAddress([u8; 6]);

/// Returned when text is not a valid MAC address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a valid MAC address")]
pub struct ParseMacError;

impl MacAddress {
    /// Builds a MAC address from its six bytes.
    pub const fn new(bytes: [u8; 6]) -> Self {
        Self(bytes)
    }

    /// The six bytes.
    pub const fn octets(self) -> [u8; 6] {
        self.0
    }

    /// `00:00:00:00:00:00`.
    pub const fn is_zero(self) -> bool {
        matches!(self.0, [0, 0, 0, 0, 0, 0])
    }

    /// Group (multicast or broadcast) address: lowest bit of the first byte is set.
    pub const fn is_multicast(self) -> bool {
        self.0[0] & 0x01 != 0
    }

    /// Locally administered ("private" or randomized) address: second-lowest bit of the first
    /// byte is set. Phones use these on purpose so they cannot be tracked.
    pub(crate) const fn is_locally_administered(self) -> bool {
        self.0[0] & 0x02 != 0
    }
}

impl fmt::Display for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [b0, b1, b2, b3, b4, b5] = self.0;
        write!(f, "{b0:02x}:{b1:02x}:{b2:02x}:{b3:02x}:{b4:02x}:{b5:02x}")
    }
}

impl fmt::Debug for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MacAddress({self})")
    }
}

impl FromStr for MacAddress {
    type Err = ParseMacError;

    /// Accepts `aa:bb:cc:dd:ee:ff` and `AA-BB-CC-DD-EE-FF` (any letter case).
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut bytes = [0u8; 6];
        let mut parts = text.split([':', '-']);
        for slot in &mut bytes {
            let part = parts.next().ok_or(ParseMacError)?;
            if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(ParseMacError);
            }
            *slot = u8::from_str_radix(part, 16).map_err(|_| ParseMacError)?;
        }
        if parts.next().is_some() {
            return Err(ParseMacError);
        }
        Ok(Self(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_lowercase_with_colons() {
        let mac = MacAddress::new([0xAA, 0xBB, 0x0C, 0x0D, 0xEE, 0x01]);
        assert_eq!(mac.to_string(), "aa:bb:0c:0d:ee:01");
    }

    #[test]
    fn parses_colon_and_dash_forms_in_any_case() {
        let expected = MacAddress::new([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
        assert_eq!("aa:bb:cc:dd:ee:ff".parse(), Ok(expected));
        assert_eq!("AA-BB-CC-DD-EE-FF".parse(), Ok(expected));
    }

    #[test]
    fn rejects_malformed_text() {
        for bad in [
            "",
            "aa:bb:cc:dd:ee",
            "aa:bb:cc:dd:ee:ff:00",
            "aa:bb:cc:dd:ee:gg",
            "a:b:c:d:e:f",
        ] {
            assert_eq!(bad.parse::<MacAddress>(), Err(ParseMacError), "{bad}");
        }
    }

    #[test]
    fn detects_locally_administered_bit() {
        assert!(MacAddress::new([0x02, 0, 0, 0, 0, 1]).is_locally_administered());
        assert!(MacAddress::new([0xda, 0xa1, 0x19, 0, 0, 1]).is_locally_administered());
        assert!(!MacAddress::new([0x00, 0x1a, 0x2b, 0, 0, 1]).is_locally_administered());
    }

    #[test]
    fn detects_multicast_zero_and_broadcast() {
        assert!(MacAddress::new([0x01, 0x00, 0x5e, 0, 0, 1]).is_multicast());
        assert!(MacAddress::new([0xff; 6]).is_multicast());
        assert!(MacAddress::new([0; 6]).is_zero());
        assert!(!MacAddress::new([0x00, 0x1a, 0x2b, 0, 0, 1]).is_multicast());
    }
}
