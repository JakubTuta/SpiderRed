//! Downloads over HTTPS with `WinHTTP` (ADR-033).

use std::time::{Duration, Instant};

use spiderred_core::https_fetch::{FetchError, HttpsFetch, HttpsUrl};

use crate::ffi::winhttp;

/// How long each step of a download (finding the host, connecting, sending, receiving) may take.
const STEP_TIMEOUT: Duration = Duration::from_secs(15);

/// How long a whole download may take. It is checked between two reads, so a download ends at
/// most one step later.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(60);

/// How much is read at a time.
const CHUNK: usize = 64 * 1024;

/// Downloads with the Windows HTTP API.
#[derive(Debug, Default, Clone, Copy)]
pub struct WinHttpFetch;

impl HttpsFetch for WinHttpFetch {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, FetchError> {
        let url = HttpsUrl::parse(url).ok_or(FetchError::NotHttps)?;
        let deadline = Instant::now() + TOTAL_TIMEOUT;
        let answer = winhttp::get(&url, STEP_TIMEOUT)?;

        let status = answer.status().ok_or(FetchError::Unreachable)?;
        if !(200..300).contains(&status) {
            return Err(FetchError::Status(status));
        }
        let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX);
        if answer.content_length().is_some_and(|length| length > limit) {
            return Err(FetchError::TooBig);
        }

        let mut body = Vec::new();
        let mut buffer = vec![0_u8; CHUNK];
        loop {
            if Instant::now() >= deadline {
                return Err(FetchError::Unreachable);
            }
            let read = answer.read(&mut buffer)?;
            if read == 0 {
                return Ok(body);
            }
            if body.len().saturating_add(read) > max_bytes {
                return Err(FetchError::TooBig);
            }
            body.extend_from_slice(buffer.get(..read).unwrap_or_default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_an_address_that_is_not_https_without_touching_the_network() {
        for url in [
            "http://example.org/",
            "https://user@example.org/",
            "nonsense",
        ] {
            assert_eq!(
                WinHttpFetch.get(url, 1024),
                Err(FetchError::NotHttps),
                "{url}"
            );
        }
    }

    #[test]
    fn fails_at_once_when_nothing_answers() {
        // Nothing listens on port 1 of this PC.
        assert_eq!(
            WinHttpFetch.get("https://127.0.0.1:1/", 1024),
            Err(FetchError::Unreachable)
        );
    }

    #[test]
    #[ignore = "needs the internet"]
    fn downloads_a_page_over_https() {
        let body = WinHttpFetch
            .get("https://example.com/", 1024 * 1024)
            .unwrap();
        assert!(String::from_utf8_lossy(&body).contains("Example Domain"));
    }

    #[test]
    #[ignore = "needs the internet"]
    fn reports_the_status_of_an_error_page() {
        assert_eq!(
            WinHttpFetch.get("https://example.com/spiderred-no-such-page", 1024 * 1024),
            Err(FetchError::Status(404))
        );
    }

    #[test]
    #[ignore = "needs the internet"]
    fn refuses_a_body_over_the_limit() {
        assert_eq!(
            WinHttpFetch.get("https://example.com/", 100),
            Err(FetchError::TooBig)
        );
    }

    #[test]
    #[ignore = "needs the internet"]
    fn does_not_follow_a_redirect() {
        // Plain HTTP redirects to HTTPS; the address is refused before that, so use a host that
        // redirects its own HTTPS root.
        let answer = WinHttpFetch.get("https://www.iana.org/domains/example", 1024 * 1024);
        assert!(
            matches!(answer, Err(FetchError::Status(301..=308))),
            "{answer:?}"
        );
    }

    #[test]
    #[ignore = "needs the internet"]
    fn does_not_trust_a_certificate_that_has_expired() {
        assert_eq!(
            WinHttpFetch.get("https://expired.badssl.com/", 1024 * 1024),
            Err(FetchError::Unreachable)
        );
    }
}
