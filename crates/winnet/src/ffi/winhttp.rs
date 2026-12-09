//! `WinHTTP`: one plain HTTPS `GET`, for downloading the block lists (ADR-033).
//!
//! `WinHTTP` is the Windows API for services. It uses the system certificate store and the
//! proxy settings of the PC, needs no extra crate, and is made for a process without a user.

use std::ffi::c_void;
use std::time::Duration;

use spiderred_core::https_fetch::{FetchError, HttpsUrl};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES,
    WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR, w};

/// A `WinHTTP` handle that is closed when it goes out of scope.
struct Handle(*mut c_void);

impl Handle {
    /// `None` for the null handle that `WinHTTP` answers with when a call fails.
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from a WinHTTP call that succeeded, and is closed only here,
        // once. Closing it also stops a call that another thread has under way.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// An answer to a `GET` whose head was received. The body is read with [`Get::read`].
pub(crate) struct Get {
    // Fields drop in this order: the request first, the session last.
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

/// Sends a `GET` for `url` and waits for the head of the answer. Each step of the exchange
/// (finding the host, connecting, sending, receiving) gets `step_timeout`.
///
/// No redirect is followed, no cookie is kept and no credentials are sent.
pub(crate) fn get(url: &HttpsUrl, step_timeout: Duration) -> Result<Get, FetchError> {
    let millis = i32::try_from(step_timeout.as_millis()).unwrap_or(i32::MAX);

    // SAFETY: the agent name is a static, null-terminated string and the two proxy arguments
    // are null, which means "use the system's proxy settings".
    let session = unsafe {
        WinHttpOpen(
            w!("SpiderRed"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    let session = Handle::new(session).ok_or_else(|| failed("WinHttpOpen"))?;
    // SAFETY: `session` is a live session handle.
    unsafe { WinHttpSetTimeouts(session.0, millis, millis, millis, millis) }
        .map_err(|error| failed_with("WinHttpSetTimeouts", &error))?;

    let host = HSTRING::from(url.host.as_str());
    // SAFETY: `session` is live and `host` is a valid null-terminated wide string that outlives
    // the call.
    let connection = unsafe { WinHttpConnect(session.0, &host, url.port, 0) };
    let connection = Handle::new(connection).ok_or_else(|| failed("WinHttpConnect"))?;

    let path = HSTRING::from(url.path.as_str());
    // SAFETY: `connection` is live, the verb and the path are valid null-terminated wide
    // strings that outlive the call, and the null pointers mean "default" for the version, the
    // referrer and the accepted types.
    let request = unsafe {
        WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    let request = Handle::new(request).ok_or_else(|| failed("WinHttpOpenRequest"))?;

    set_u32(
        &request,
        WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    )?;
    set_u32(
        &request,
        WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
    )?;

    // SAFETY: `request` is live. No headers and no body are sent: the null pointers and zero
    // lengths say so.
    unsafe { WinHttpSendRequest(request.0, None, None, 0, 0, 0) }
        .map_err(|error| failed_with("WinHttpSendRequest", &error))?;
    // SAFETY: `request` is live and was sent; the reserved argument must be null.
    unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }
        .map_err(|error| failed_with("WinHttpReceiveResponse", &error))?;

    Ok(Get {
        request,
        _connection: connection,
        _session: session,
    })
}

impl Get {
    /// The status code of the answer, for example 200.
    pub(crate) fn status(&self) -> Option<u16> {
        self.header_number(WINHTTP_QUERY_STATUS_CODE)
            .and_then(|status| u16::try_from(status).ok())
    }

    /// The length the answer says its body has, if it says.
    pub(crate) fn content_length(&self) -> Option<u64> {
        self.header_number(WINHTTP_QUERY_CONTENT_LENGTH)
            .map(u64::from)
    }

    /// Reads up to `buffer.len()` bytes of the body. `0` when the body is over.
    pub(crate) fn read(&self, buffer: &mut [u8]) -> Result<usize, FetchError> {
        let length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let mut read = 0_u32;
        // SAFETY: `request` is live, `buffer` is valid for writes of `length` bytes (never more
        // than its real length), and `read` is a live `u32`.
        unsafe {
            WinHttpReadData(
                self.request.0,
                buffer.as_mut_ptr().cast::<c_void>(),
                length,
                &raw mut read,
            )
        }
        .map_err(|error| failed_with("WinHttpReadData", &error))?;
        Ok(usize::try_from(read).unwrap_or(0))
    }

    fn header_number(&self, header: u32) -> Option<u32> {
        let mut value = 0_u32;
        let mut size = u32::try_from(size_of::<u32>()).ok()?;
        // SAFETY: `request` is live. With `WINHTTP_QUERY_FLAG_NUMBER` the answer is a `u32`,
        // written to `value`, whose size is in `size`. The name is null and the index is null.
        unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                header | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&raw mut value).cast::<c_void>()),
                &raw mut size,
                std::ptr::null_mut(),
            )
        }
        .ok()?;
        Some(value)
    }
}

/// Sets an option whose value is a `u32`.
fn set_u32(request: &Handle, option: u32, value: u32) -> Result<(), FetchError> {
    let bytes = value.to_ne_bytes();
    // SAFETY: `request` is live and `bytes` is a live buffer of the four bytes the option takes.
    unsafe { WinHttpSetOption(Some(request.0.cast_const()), option, Some(&bytes)) }
        .map_err(|error| failed_with("WinHttpSetOption", &error))
}

/// A call returned a null handle. `WinHTTP` fails for many reasons and all of them mean "could not
/// get it" to the person; the code goes to the log.
fn failed(call: &'static str) -> FetchError {
    let error = windows::core::Error::from_thread();
    failed_with(call, &error)
}

fn failed_with(call: &'static str, error: &windows::core::Error) -> FetchError {
    tracing::debug!(call, code = error.code().0, "a download failed");
    FetchError::Unreachable
}
