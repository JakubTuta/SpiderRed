//! Windows data protection (DPAPI): seals a small secret so only the account that sealed it can
//! open it again (ADR-035).
//!
//! The service runs as `LocalSystem`, so a secret it seals opens only as `LocalSystem`. An ordinary
//! user of this PC cannot open it, and a copy of the database on another PC cannot either. An
//! administrator of this PC can: they can run code as `LocalSystem`. This protects the password
//! from copied files and from ordinary users, not from an administrator.

use spiderred_core::net_source::NetSourceError;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::core::PCWSTR;

use super::os_error;

/// Extra bytes mixed into the key, so a sealed secret of another program on this account does not
/// open here. Not a secret.
const ENTROPY: &[u8] = b"SpiderRed router connection v1";

/// The most bytes sealed or opened. A password is a few dozen.
const MAX_BYTES: usize = 4096;

/// Seals `plain`. The answer is opaque and bigger than the input.
pub(crate) fn protect(plain: &[u8]) -> Result<Vec<u8>, NetSourceError> {
    let input = blob(plain)?;
    let entropy = blob(ENTROPY)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `input` and `entropy` point into slices that outlive the call and are only read.
    // `output` is a valid out structure. On success the system fills it with a buffer from
    // `LocalAlloc`, which `take_output` copies and frees exactly once. The prompt structure is
    // `None` and `CRYPTPROTECT_UI_FORBIDDEN` is set, so nothing is ever shown.
    let sealed = unsafe {
        CryptProtectData(
            &raw const input,
            PCWSTR::null(),
            Some(&raw const entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    };
    sealed.map_err(|error| os_error("CryptProtectData", code_of(&error)))?;
    Ok(take_output(&mut output, false))
}

/// Opens what [`protect`] sealed, if the same account is asking.
pub(crate) fn unprotect(sealed: &[u8]) -> Result<Vec<u8>, NetSourceError> {
    let input = blob(sealed)?;
    let entropy = blob(ENTROPY)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `protect`. The description out pointer is `None`, so the system allocates
    // nothing besides `output`, which `take_output` wipes and frees exactly once.
    let opened = unsafe {
        CryptUnprotectData(
            &raw const input,
            None,
            Some(&raw const entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    };
    opened.map_err(|error| os_error("CryptUnprotectData", code_of(&error)))?;
    Ok(take_output(&mut output, true))
}

/// A view of `bytes` for the API. It borrows the slice: the caller keeps it alive.
fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, NetSourceError> {
    if bytes.len() > MAX_BYTES {
        return Err(NetSourceError::Other("the secret is too long".to_owned()));
    }
    let length = u32::try_from(bytes.len())
        .map_err(|_| NetSourceError::Other("the secret is too long".to_owned()))?;
    Ok(CRYPT_INTEGER_BLOB {
        cbData: length,
        // The API takes a mutable pointer but only reads from it.
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Copies the buffer the system made, wipes it when it holds a plain secret, and frees it.
fn take_output(output: &mut CRYPT_INTEGER_BLOB, wipe: bool) -> Vec<u8> {
    if output.pbData.is_null() {
        return Vec::new();
    }
    let length = usize::try_from(output.cbData).unwrap_or(0);
    // SAFETY: after a successful call `pbData` points to `cbData` readable bytes that the system
    // allocated and nothing else touches.
    let bytes = unsafe { std::slice::from_raw_parts(output.pbData, length) }.to_vec();
    if wipe {
        // SAFETY: the same buffer, still allocated, and written within its length.
        unsafe { std::ptr::write_bytes(output.pbData, 0, length) };
    }
    // SAFETY: the buffer came from `LocalAlloc` inside the call and is freed exactly once, here.
    // The pointer is cleared so nothing can use it afterwards.
    unsafe {
        LocalFree(Some(HLOCAL(output.pbData.cast())));
    }
    output.pbData = std::ptr::null_mut();
    output.cbData = 0;
    bytes
}

/// The Windows error code inside an error, or `0` when it has none.
fn code_of(error: &windows::core::Error) -> u32 {
    // Reinterpreting the bits of the HRESULT is what the code wants: it is the number Windows shows.
    u32::from_ne_bytes(error.code().0.to_ne_bytes())
}
