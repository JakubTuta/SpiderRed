use std::fmt;

/// Longest allowed device name, in characters.
pub(crate) const MAX_DEVICE_NAME_CHARS: usize = 64;

/// A name the user gave a device: trimmed, 1 to 64 characters, no control characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceName(String);

/// Why a device name was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DeviceNameError {
    /// Nothing but spaces, or nothing at all.
    #[error("the name is empty")]
    Empty,
    /// More than 64 characters.
    #[error("the name is longer than {MAX_DEVICE_NAME_CHARS} characters")]
    TooLong,
    /// Contains line breaks or other control characters.
    #[error("the name contains characters that are not allowed")]
    InvalidCharacters,
}

impl DeviceName {
    /// Validates and trims `input`.
    pub fn parse(input: &str) -> Result<Self, DeviceNameError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(DeviceNameError::Empty);
        }
        if trimmed.chars().any(char::is_control) {
            return Err(DeviceNameError::InvalidCharacters);
        }
        if trimmed.chars().count() > MAX_DEVICE_NAME_CHARS {
            return Err(DeviceNameError::TooLong);
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// The validated name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DeviceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_surrounding_spaces() {
        let name = DeviceName::parse("  Living room TV ").expect("valid name");
        assert_eq!(name.as_str(), "Living room TV");
    }

    #[test]
    fn rejects_empty_and_blank() {
        assert_eq!(DeviceName::parse(""), Err(DeviceNameError::Empty));
        assert_eq!(DeviceName::parse("   "), Err(DeviceNameError::Empty));
    }

    #[test]
    fn rejects_control_characters() {
        assert_eq!(
            DeviceName::parse("a\nb"),
            Err(DeviceNameError::InvalidCharacters)
        );
    }

    #[test]
    fn accepts_exactly_64_chars_and_rejects_65() {
        assert!(DeviceName::parse(&"a".repeat(64)).is_ok());
        assert_eq!(
            DeviceName::parse(&"a".repeat(65)),
            Err(DeviceNameError::TooLong)
        );
    }

    #[test]
    fn counts_characters_not_bytes() {
        assert!(DeviceName::parse(&"é".repeat(64)).is_ok());
    }
}
