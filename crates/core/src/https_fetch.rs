//! Downloading one small file over HTTPS, for the block lists (ADR-033).
//!
//! The implementation lives in `spiderred-winnet` (`WinHTTP`). A fake for tests is in
//! [`crate::fake::FakeHttpsFetch`].

use std::fmt::Debug;

/// Downloads a file. All methods block, so async code must call them through `spawn_blocking`.
pub trait HttpsFetch: Send + Sync + Debug {
    /// Reads the body of `url`, which must be an `https` address. No redirect is followed, no
    /// cookie is kept and nothing about this PC is sent. Fails when the body is bigger than
    /// `max_bytes`, before all of it is read.
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, FetchError>;
}

/// Why a download did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// No answer: no internet, a name that does not resolve, a connection that broke, too slow.
    #[error("the server could not be reached")]
    Unreachable,
    /// An answer that is not the file: an error page, or a redirect.
    #[error("the server answered with status {0}")]
    Status(u16),
    /// The file is bigger than the limit.
    #[error("the file is bigger than the limit")]
    TooBig,
    /// The address is not a plain `https` address that this source may call.
    #[error("the address is not an https address")]
    NotHttps,
}

/// The parts of an `https` address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsUrl {
    /// A host name, or an IPv4 address in text form.
    pub host: String,
    /// The TCP port, 443 when the address has none.
    pub port: u16,
    /// The path and query, starting with `/`.
    pub path: String,
}

impl HttpsUrl {
    /// Reads `text`. `None` for anything but `https://host[:port][/path][?query]` with a plain
    /// host name: no user name, no fragment, no space, no IPv6 literal.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text
            .get(..8)
            .filter(|scheme| scheme.eq_ignore_ascii_case("https://"))
            .and_then(|_| text.get(8..))?;
        if rest
            .bytes()
            .any(|b| b.is_ascii_control() || b == b' ' || b == b'#')
        {
            return None;
        }
        let (authority, path) = match rest.find(['/', '?']) {
            Some(index) => {
                let (authority, tail) = rest.split_at(index);
                let path = if tail.starts_with('/') {
                    tail.to_owned()
                } else {
                    format!("/{tail}")
                };
                (authority, path)
            }
            None => (rest, "/".to_owned()),
        };
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, port.parse::<u16>().ok().filter(|port| *port != 0)?),
            None => (authority, 443),
        };
        let plain_host = !host.is_empty()
            && host.len() <= 253
            && !host.starts_with(['.', '-'])
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
        plain_host.then(|| Self {
            host: host.to_ascii_lowercase(),
            port,
            path,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Option<HttpsUrl> {
        HttpsUrl::parse(text)
    }

    #[test]
    fn reads_host_port_and_path() {
        let url =
            parse("https://Raw.GitHubUserContent.com/StevenBlack/hosts/master/hosts").unwrap();
        assert_eq!(url.host, "raw.githubusercontent.com");
        assert_eq!(url.port, 443);
        assert_eq!(url.path, "/StevenBlack/hosts/master/hosts");
        let url = parse("HTTPS://example.org:8443/a?b=c").unwrap();
        assert_eq!((url.port, url.path.as_str()), (8443, "/a?b=c"));
    }

    #[test]
    fn fills_in_the_path_when_there_is_none() {
        assert_eq!(parse("https://example.org").unwrap().path, "/");
        assert_eq!(parse("https://example.org?x=1").unwrap().path, "/?x=1");
    }

    #[test]
    fn refuses_what_is_not_a_plain_https_address() {
        for bad in [
            "http://example.org/",
            "ftp://example.org/",
            "example.org/list",
            "https://",
            "https:///list",
            "https://user@example.org/",
            "https://user:pass@example.org/",
            "https://example.org:0/",
            "https://example.org:99999/",
            "https://example.org:abc/",
            "https://[::1]/",
            "https://exa mple.org/",
            "https://example.org/a b",
            "https://example.org/a#frag",
            "https://example.org/a\r\nHost: evil",
            "https://-example.org/",
            "https://.example.org/",
            "https://exa_mple.org/",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn refuses_a_host_that_is_too_long() {
        let host = "a".repeat(254);
        assert_eq!(parse(&format!("https://{host}/")), None);
    }
}
