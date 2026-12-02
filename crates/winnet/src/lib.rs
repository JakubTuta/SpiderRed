//! Windows implementation of [`spiderred_core::net_source::NetSource`].
//!
//! This is the only crate in the project that contains `unsafe` code. All of it lives in the
//! [`ffi`] module and every `unsafe` block carries a `// SAFETY:` comment. Operating-system
//! data is converted to plain Rust types at that boundary; the rest of the crate is safe.
//!
//! Data comes from the Windows IP Helper API and needs no administrator rights.
#![cfg(windows)]

#[allow(
    unsafe_code,
    reason = "the single FFI boundary of the project (ADR-012)"
)]
mod ffi;
mod lan;
mod primary;
mod source;

pub use source::WinNetSource;
