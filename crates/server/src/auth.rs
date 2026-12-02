//! The local API token (ADR-019).
//!
//! Every `/api/v1` request must carry `Authorization: Bearer <token>`. The token is 256 random
//! bits, made fresh each time a backend starts. It is never logged and never put in a URL.

use std::fmt;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;

/// Random bytes in a token.
const TOKEN_BYTES: usize = 32;

/// Why a token could not be made.
#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    /// The operating system could not provide random bytes.
    #[error("the operating system could not provide random bytes: {0}")]
    Random(String),
    /// The text is not 64 hexadecimal characters.
    #[error("a token is 64 hexadecimal characters")]
    Malformed,
}

/// The secret that proves a request comes from SpiderRed's own window.
///
/// Cloning is cheap. `Debug` hides the value so it cannot end up in a log by accident.
#[derive(Clone)]
pub struct ApiToken(Arc<str>);

impl ApiToken {
    /// Makes a new random token.
    pub fn generate() -> Result<Self, TokenError> {
        let mut bytes = [0_u8; TOKEN_BYTES];
        getrandom::fill(&mut bytes).map_err(|error| TokenError::Random(error.to_string()))?;
        let mut text = String::with_capacity(TOKEN_BYTES * 2);
        for byte in bytes {
            text.push(hex_digit(byte >> 4));
            text.push(hex_digit(byte & 0x0f));
        }
        Ok(Self(Arc::from(text)))
    }

    /// Uses an existing token, for example one read from `endpoint.json`.
    pub fn from_hex(text: &str) -> Result<Self, TokenError> {
        let valid = text.len() == TOKEN_BYTES * 2 && text.bytes().all(|b| b.is_ascii_hexdigit());
        if valid {
            Ok(Self(Arc::from(text.to_ascii_lowercase())))
        } else {
            Err(TokenError::Malformed)
        }
    }

    /// The token as 64 lowercase hexadecimal characters. Handle with care: never log it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `presented` is this token. The time taken does not depend on how many leading
    /// characters match.
    fn matches(&self, presented: &str) -> bool {
        constant_time_eq(self.0.as_bytes(), presented.as_bytes())
    }
}

impl fmt::Debug for ApiToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiToken(<hidden>)")
    }
}

fn hex_digit(nibble: u8) -> char {
    char::from(match nibble {
        0..=9 => b'0' + nibble,
        _ => b'a' + (nibble - 10),
    })
}

/// Compares two byte strings without stopping at the first difference. Only the lengths are
/// allowed to leak, and a token's length is public.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let difference = left
        .iter()
        .zip(right)
        .fold(0_u8, |acc, (a, b)| acc | (a ^ b));
    std::hint::black_box(difference) == 0
}

/// Reads the token from `Authorization: Bearer <token>`.
fn bearer(request: &Request) -> Option<&str> {
    let value = request
        .headers()
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("Bearer")
        .then_some(token.trim())
}

/// Middleware: answer 401 unless the request carries the right token.
pub(crate) async fn require_token(
    State(token): State<ApiToken>,
    request: Request,
    next: Next,
) -> Response {
    if bearer(&request).is_some_and(|presented| token.matches(presented)) {
        return next.run(request).await;
    }
    let mut response = ApiError::unauthorized().into_response();
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_64_hex_characters_that_differ_each_time() {
        let first = ApiToken::generate().unwrap();
        let second = ApiToken::generate().unwrap();
        assert_eq!(first.as_str().len(), 64);
        assert!(first.as_str().bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(first.as_str(), second.as_str());
    }

    #[test]
    fn accepts_a_token_read_back_from_text() {
        let original = ApiToken::generate().unwrap();
        let again = ApiToken::from_hex(original.as_str()).unwrap();
        assert!(again.matches(original.as_str()));
    }

    #[test]
    fn rejects_malformed_text() {
        assert!(ApiToken::from_hex("").is_err());
        assert!(ApiToken::from_hex(&"a".repeat(63)).is_err());
        assert!(ApiToken::from_hex(&"g".repeat(64)).is_err());
    }

    #[test]
    fn matches_only_the_exact_token() {
        let token = ApiToken::from_hex(&"ab".repeat(32)).unwrap();
        assert!(token.matches(&"ab".repeat(32)));
        assert!(!token.matches(&"ab".repeat(31)));
        assert!(!token.matches(&"ac".repeat(32)));
        assert!(!token.matches(""));
    }

    #[test]
    fn debug_output_hides_the_value() {
        let token = ApiToken::from_hex(&"ab".repeat(32)).unwrap();
        assert!(!format!("{token:?}").contains("abab"));
    }
}
