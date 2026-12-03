//! Small domain types shared by all crates.

mod device_name;
mod ip_scope;
mod mac;

pub use device_name::{DeviceName, DeviceNameError, MAX_DEVICE_NAME_CHARS};
pub use ip_scope::{IpScope, ip_scope};
pub use mac::{MacAddress, ParseMacError};

/// Database identifier of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(pub i64);

/// Database identifier of a blocking rule (ADR-030).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RuleId(pub i64);
