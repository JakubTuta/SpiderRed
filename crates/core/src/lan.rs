//! Pure codecs for the protocols used by "Search my network" (ADR-015, ADR-017): DNS and mDNS,
//! NetBIOS, SSDP and UPnP over HTTP, and name cleanup.
//!
//! These functions read packets that any device on the network can send, so they treat every
//! byte as untrusted: offsets are checked, sizes are capped, and nothing here panics.

pub mod dns;
pub mod http;
pub mod mdns;
pub mod names;
pub mod netbios;
pub mod ssdp;
pub mod upnp;
pub mod xml;
