//! The Windows layer of `SpiderRed`: the implementation of
//! the traits of [`spiderred_core::net_source`], the Windows Service (ADR-020) and file permissions.
//!
//! This is the only crate in the project that contains `unsafe` code. All of it lives in the
//! [`ffi`] module and every `unsafe` block carries a `// SAFETY:` comment. Operating-system
//! data is converted to plain Rust types at that boundary; the rest of the crate is safe.
//!
//! Network data comes from the Windows IP Helper API and needs no administrator rights.
#![cfg(windows)]

mod blocks;
#[allow(
    unsafe_code,
    reason = "the single FFI boundary of the project (ADR-012)"
)]
mod ffi;
pub mod files;
mod https;
mod lan;
mod primary;
mod program_info;
pub mod service;
mod source;

pub use https::WinHttpFetch;
pub use source::{WinNetSource, remove_dns_firewall_rules};
