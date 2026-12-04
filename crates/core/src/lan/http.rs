//! HTTP/1.1 for UPnP on the home network (ADR-017): addresses, requests and answers.
//!
//! Only plain `http` to an IPv4 address is ever built or accepted, so no name lookup and no
//! TLS is involved, and nothing here follows a redirect.

use std::net::{Ipv4Addr, SocketAddrV4};

/// The most body bytes read from an answer.
pub const MAX_BODY: usize = 64 * 1024;
/// The most body bytes read from the answer of a router (ADR-035): a list of every device.
pub const MAX_ROUTER_BODY: usize = 256 * 1024;
const MAX_URL_BYTES: usize = 512;

/// A web address that SpiderRed may open: `http://<IPv4 address>[:port]/path`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HttpUrl {
    /// The host, always an IPv4 address.
    pub host: Ipv4Addr,
    /// The TCP port.
    pub port: u16,
    /// Path and query, starting with `/`.
    pub path: String,
}

impl HttpUrl {
    /// Where to connect.
    pub fn address(&self) -> SocketAddrV4 {
        SocketAddrV4::new(self.host, self.port)
    }
}

/// Reads an `http://` address whose host is an IPv4 literal.
///
/// `None` for `https`, host names, IPv6, user names, spaces or control characters, ports that
/// are not numbers, and anything over 512 bytes.
pub fn parse_http_url(url: &str) -> Option<HttpUrl> {
    let url = url.trim();
    if url.len() > MAX_URL_BYTES {
        return None;
    }
    let rest = url
        .get(..7)
        .filter(|scheme| scheme.eq_ignore_ascii_case("http://"))
        .and_then(|_| url.get(7..))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, parse_port(port)?),
        None => (authority, 80),
    };
    let host: Ipv4Addr = host.parse().ok()?;

    let tail = tail.split('#').next().unwrap_or("");
    let path = if tail.is_empty() {
        "/".to_owned()
    } else if tail.starts_with('?') {
        format!("/{tail}")
    } else {
        tail.to_owned()
    };
    valid_path(&path).then_some(HttpUrl { host, port, path })
}

/// An address given as it appears in a UPnP description: absolute (`http://…`), starting with
/// `/`, or relative to `base`.
pub fn resolve(base: &HttpUrl, reference: &str) -> Option<HttpUrl> {
    let reference = reference.trim();
    if reference
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"))
    {
        return parse_http_url(reference);
    }
    if reference.contains("://") {
        return None;
    }
    let path = if reference.starts_with('/') {
        reference.to_owned()
    } else {
        let directory = base
            .path
            .rsplit_once('/')
            .map_or("", |(directory, _)| directory);
        format!("{directory}/{reference}")
    };
    (valid_path(&path) && path.len() <= MAX_URL_BYTES).then_some(HttpUrl {
        host: base.host,
        port: base.port,
        path,
    })
}

fn parse_port(text: &str) -> Option<u16> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|port| *port != 0)
}

fn valid_path(path: &str) -> bool {
    path.starts_with('/') && !path.chars().any(|c| c.is_control() || c == ' ')
}

/// A `GET` request that asks the server to close the connection after its answer.
pub fn get_request(url: &HttpUrl) -> Vec<u8> {
    format!(
        "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUser-Agent: SpiderRed\r\n\
         Accept: */*\r\nConnection: close\r\n\r\n",
        path = url.path,
        host = url.host,
        port = url.port,
    )
    .into_bytes()
}

/// A `GET` request with `Authorization: Basic …`, for the read-only API of a router (ADR-035).
/// Control characters are dropped from the user name and the password, so neither can add a
/// header, and a `:` in the user name is dropped because it would end the user name early.
pub fn basic_get_request(url: &HttpUrl, user: &str, password: &str) -> Vec<u8> {
    let user: String = user
        .chars()
        .filter(|c| !c.is_control() && *c != ':')
        .collect();
    let password: String = password.chars().filter(|c| !c.is_control()).collect();
    let credentials = base64(format!("{user}:{password}").as_bytes());
    format!(
        "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUser-Agent: SpiderRed\r\n\
         Authorization: Basic {credentials}\r\nAccept: application/json\r\n\
         Connection: close\r\n\r\n",
        path = url.path,
        host = url.host,
        port = url.port,
    )
    .into_bytes()
}

/// Base64 (RFC 4648, with padding).
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let [a, b, c] = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let group = (u32::from(a) << 16) | (u32::from(b) << 8) | u32::from(c);
        let sextet = |shift: u32| {
            let index = usize::try_from((group >> shift) & 0x3f).unwrap_or(0);
            char::from(ALPHABET.get(index).copied().unwrap_or(b'A'))
        };
        text.push(sextet(18));
        text.push(sextet(12));
        text.push(if chunk.len() > 1 { sextet(6) } else { '=' });
        text.push(if chunk.len() > 2 { sextet(0) } else { '=' });
    }
    text
}

/// A `GET` request with `Authorization: Bearer <token>`, for the backend's own API on this PC
/// (ADR-019). Anything in `token` that is not a visible ASCII character is dropped, so it
/// cannot add headers.
pub fn authorized_get_request(url: &HttpUrl, token: &str) -> Vec<u8> {
    let token: String = token.chars().filter(char::is_ascii_graphic).collect();
    format!(
        "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUser-Agent: SpiderRed\r\n\
         Authorization: Bearer {token}\r\nAccept: application/json\r\n\
         Connection: close\r\n\r\n",
        path = url.path,
        host = url.host,
        port = url.port,
    )
    .into_bytes()
}

/// A request with a JSON body and `Authorization: Bearer <token>`, for the backend's own API on
/// this PC (ADR-019). `method` is one of the words the API uses; the token is cleaned as in
/// [`authorized_get_request`].
pub fn authorized_json_request(
    method: JsonMethod,
    url: &HttpUrl,
    token: &str,
    json: &str,
) -> Vec<u8> {
    let token: String = token.chars().filter(char::is_ascii_graphic).collect();
    format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUser-Agent: SpiderRed\r\n\
         Authorization: Bearer {token}\r\nAccept: application/json\r\n\
         Content-Type: application/json\r\nContent-Length: {length}\r\n\
         Connection: close\r\n\r\n{json}",
        method = method.as_str(),
        path = url.path,
        host = url.host,
        port = url.port,
        length = json.len(),
    )
    .into_bytes()
}

/// A `POST` request with a plain text body and `Authorization: Bearer <token>`, for the copy of a
/// block list (ADR-033). The token is cleaned as in [`authorized_get_request`]. The body is bytes,
/// not text, because the request is built once and written once.
pub fn authorized_text_request(url: &HttpUrl, token: &str, body: &[u8]) -> Vec<u8> {
    let token: String = token.chars().filter(char::is_ascii_graphic).collect();
    let mut request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUser-Agent: SpiderRed\r\n\
         Authorization: Bearer {token}\r\nAccept: application/json\r\n\
         Content-Type: text/plain; charset=utf-8\r\nContent-Length: {length}\r\n\
         Connection: close\r\n\r\n",
        path = url.path,
        host = url.host,
        port = url.port,
        length = body.len(),
    )
    .into_bytes();
    request.extend_from_slice(body);
    request
}

/// The request words [`authorized_json_request`] can send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonMethod {
    /// Make something.
    Post,
    /// Change some fields of something.
    Patch,
}

impl JsonMethod {
    fn as_str(self) -> &'static str {
        match self {
            Self::Post => "POST",
            Self::Patch => "PATCH",
        }
    }
}

/// A `POST` request with a SOAP body, as UPnP control calls use.
pub fn soap_request(url: &HttpUrl, soap_action: &str, body: &str) -> Vec<u8> {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUser-Agent: SpiderRed\r\n\
         Content-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{soap_action}\"\r\n\
         Content-Length: {length}\r\nConnection: close\r\n\r\n{body}",
        path = url.path,
        host = url.host,
        port = url.port,
        length = body.len(),
    )
    .into_bytes()
}

/// An HTTP answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// The status code, for example 200.
    pub status: u16,
    /// The body, at most [`MAX_BODY`] bytes.
    pub body: Vec<u8>,
}

impl Response {
    /// The body as text, with unreadable bytes replaced.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Reads an answer that arrived whole: status line, headers and a body that is sent with a
/// length, in chunks, or until the connection closed.
///
/// `None` when it is not HTTP, when the chunks are broken, or when the body is over the limit.
pub fn parse_response(bytes: &[u8]) -> Option<Response> {
    parse_response_limited(bytes, MAX_BODY)
}

/// Like [`parse_response`], with a body of at most `max_body` bytes.
pub fn parse_response_limited(bytes: &[u8], max_body: usize) -> Option<Response> {
    let head_end = find(bytes, b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(bytes.get(..head_end)?);
    let body = bytes.get(head_end + 4..)?;

    let mut lines = head.split("\r\n");
    let status_line = lines.next()?;
    let mut parts = status_line.split_whitespace();
    if !parts.next()?.starts_with("HTTP/1.") {
        return None;
    }
    let status: u16 = parts.next()?.parse().ok()?;

    let mut chunked = false;
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.to_ascii_lowercase().contains("chunked");
        } else if name.eq_ignore_ascii_case("content-length") {
            length = value.parse::<usize>().ok();
        }
    }

    let body = if chunked {
        decode_chunks(body, max_body)?
    } else {
        let taken = length.map_or(body.len(), |length| length.min(body.len()));
        body.get(..taken)?.to_vec()
    };
    (body.len() <= max_body).then_some(Response { status, body })
}

fn decode_chunks(mut rest: &[u8], max_body: usize) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let line_end = find(rest, b"\r\n")?;
        let size_text = std::str::from_utf8(rest.get(..line_end)?).ok()?;
        let size_text = size_text.split(';').next()?.trim();
        let size = usize::from_str_radix(size_text, 16).ok()?;
        rest = rest.get(line_end + 2..)?;
        if size == 0 {
            return Some(body);
        }
        if body.len().checked_add(size)? > max_body {
            return None;
        }
        body.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size.checked_add(2)?..)?;
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> HttpUrl {
        parse_http_url(text).unwrap()
    }

    #[test]
    fn writes_base64_the_way_rfc_4648_does() {
        for (text, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(text.as_bytes()), encoded, "{text:?}");
        }
        assert_eq!(
            base64(b"Aladdin:open sesame"),
            "QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
        );
    }

    #[test]
    fn asks_a_router_with_basic_credentials_and_cannot_be_made_to_add_headers() {
        let target = url("http://192.168.33.1:48626/api/v2/lan_hosts_info");
        let text = String::from_utf8(basic_get_request(&target, "apiuser", "1A2BAPIpass")).unwrap();
        assert!(
            text.starts_with("GET /api/v2/lan_hosts_info HTTP/1.1\r\n"),
            "{text}"
        );
        assert!(text.contains("\r\nHost: 192.168.33.1:48626\r\n"), "{text}");
        assert!(
            text.contains(&format!(
                "\r\nAuthorization: Basic {}\r\n",
                base64(b"apiuser:1A2BAPIpass")
            )),
            "{text}"
        );
        assert!(text.ends_with("\r\n\r\n"), "{text}");

        let sneaky = basic_get_request(&target, "api:user\r\nX-Evil: 1", "pass\r\nX-Evil: 2");
        let text = String::from_utf8(sneaky).unwrap();
        assert_eq!(text.matches("\r\n").count(), 7, "{text}");
        assert!(
            !text.contains("X-Evil"),
            "the header is base64 only: {text}"
        );
        let header = text
            .lines()
            .find(|line| line.starts_with("Authorization: Basic "))
            .unwrap();
        assert_eq!(
            header,
            format!(
                "Authorization: Basic {}",
                base64(b"apiuserX-Evil 1:passX-Evil: 2")
            )
        );
    }

    #[test]
    fn reads_a_bigger_answer_only_when_the_limit_allows_it() {
        let body = "x".repeat(MAX_BODY + 10);
        let answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        assert!(parse_response(answer.as_bytes()).is_none());
        let read = parse_response_limited(answer.as_bytes(), MAX_ROUTER_BODY).unwrap();
        assert_eq!(read.body.len(), body.len());
        assert!(parse_response_limited(answer.as_bytes(), 10).is_none());
    }

    #[test]
    fn asks_with_a_token_and_cannot_be_made_to_add_headers() {
        let target = url("http://127.0.0.1:47821/api/v1/health");
        let text = String::from_utf8(authorized_get_request(&target, "abc123")).unwrap();
        assert!(
            text.starts_with("GET /api/v1/health HTTP/1.1\r\n"),
            "{text}"
        );
        assert!(text.contains("\r\nHost: 127.0.0.1:47821\r\n"), "{text}");
        assert!(
            text.contains("\r\nAuthorization: Bearer abc123\r\n"),
            "{text}"
        );
        assert!(text.ends_with("\r\n\r\n"), "{text}");

        let sneaky = authorized_get_request(&target, "abc\r\nX-Evil: 1");
        let text = String::from_utf8(sneaky).unwrap();
        assert!(text.contains("Bearer abcX-Evil:1\r\n"), "{text}");
        assert!(!text.contains("\r\nX-Evil"), "{text}");
    }

    #[test]
    fn sends_a_json_body_with_its_length_and_the_token() {
        let target = url("http://127.0.0.1:47821/api/v1/blocking");
        let body = r#"{"pause":"oneHour"}"#;
        let bytes = authorized_json_request(JsonMethod::Patch, &target, "abc\r\nX-Evil: 1", body);
        let text = String::from_utf8(bytes).unwrap();
        assert!(
            text.starts_with("PATCH /api/v1/blocking HTTP/1.1\r\n"),
            "{text}"
        );
        assert!(
            text.contains("\r\nAuthorization: Bearer abcX-Evil:1\r\n"),
            "{text}"
        );
        assert!(!text.contains("\r\nX-Evil"), "{text}");
        assert!(
            text.contains("\r\nContent-Type: application/json\r\n"),
            "{text}"
        );
        assert!(
            text.contains(&format!("\r\nContent-Length: {}\r\n", body.len())),
            "{text}"
        );
        assert!(text.ends_with(&format!("\r\n\r\n{body}")), "{text}");
    }

    #[test]
    fn sends_a_text_body_with_its_length_and_the_token() {
        let target = url("http://127.0.0.1:47821/api/v1/block-lists/stevenblack/upload");
        let body = b"0.0.0.0 ads.example.com\n";
        let bytes = authorized_text_request(&target, "abc\r\nX-Evil: 1", body);
        let text = String::from_utf8(bytes).unwrap();
        assert!(
            text.starts_with("POST /api/v1/block-lists/stevenblack/upload HTTP/1.1\r\n"),
            "{text}"
        );
        assert!(
            text.contains("\r\nAuthorization: Bearer abcX-Evil:1\r\n"),
            "{text}"
        );
        assert!(!text.contains("\r\nX-Evil"), "{text}");
        assert!(
            text.contains("\r\nContent-Type: text/plain; charset=utf-8\r\n"),
            "{text}"
        );
        assert!(
            text.contains(&format!("\r\nContent-Length: {}\r\n", body.len())),
            "{text}"
        );
        assert!(
            text.ends_with("\r\n\r\n0.0.0.0 ads.example.com\n"),
            "{text}"
        );
    }

    #[test]
    fn reads_an_address_with_an_ipv4_host() {
        let parsed = url("http://192.168.1.30:8008/ssdp/device-desc.xml");
        assert_eq!(parsed.host, Ipv4Addr::new(192, 168, 1, 30));
        assert_eq!(parsed.port, 8008);
        assert_eq!(parsed.path, "/ssdp/device-desc.xml");
        assert_eq!(parsed.address(), "192.168.1.30:8008".parse().unwrap());
    }

    #[test]
    fn fills_in_the_default_port_and_path() {
        assert_eq!(url("HTTP://10.0.0.1").port, 80);
        assert_eq!(url("http://10.0.0.1").path, "/");
        assert_eq!(url("http://10.0.0.1?x=1").path, "/?x=1");
        assert_eq!(url("http://10.0.0.1/a?b=1#frag").path, "/a?b=1");
    }

    #[test]
    fn refuses_addresses_that_are_not_plain_http_to_an_ipv4_host() {
        for bad in [
            "https://192.168.1.1/",
            "http://router.lan/desc.xml",
            "http://[fe80::1]/",
            "http://user@192.168.1.1/",
            "http://192.168.1.1:0/",
            "http://192.168.1.1:80a/",
            "http://192.168.1.1:/",
            "http://192.168.1.1/a b",
            "http://192.168.1.1/a\r\nHost: x",
            "ftp://192.168.1.1/",
            "//192.168.1.1/",
            "",
        ] {
            assert!(parse_http_url(bad).is_none(), "{bad:?}");
        }
        let long = format!("http://192.168.1.1/{}", "a".repeat(600));
        assert!(parse_http_url(&long).is_none());
    }

    #[test]
    fn resolves_references_against_a_base() {
        let base = url("http://192.168.1.1:5000/rootDesc.xml");
        assert_eq!(resolve(&base, "/ctl/IPConn").unwrap().path, "/ctl/IPConn");
        assert_eq!(resolve(&base, "ctl/x").unwrap().path, "/ctl/x");
        assert_eq!(resolve(&base, "ctl/x").unwrap().port, 5000);
        let nested = url("http://192.168.1.1/upnp/desc.xml");
        assert_eq!(resolve(&nested, "ctl").unwrap().path, "/upnp/ctl");
        assert_eq!(
            resolve(&base, "http://192.168.1.9:80/x").unwrap().host,
            Ipv4Addr::new(192, 168, 1, 9)
        );
        assert!(resolve(&base, "https://192.168.1.1/x").is_none());
        assert!(resolve(&base, "http://evil.example/x").is_none());
        assert!(resolve(&base, "/a b").is_none());
    }

    #[test]
    fn builds_requests_that_close_the_connection() {
        let get = String::from_utf8(get_request(&url("http://192.168.1.30:8008/d.xml"))).unwrap();
        assert!(get.starts_with("GET /d.xml HTTP/1.1\r\nHost: 192.168.1.30:8008\r\n"));
        assert!(get.contains("Connection: close\r\n"));
        assert!(get.ends_with("\r\n\r\n"));

        let post = String::from_utf8(soap_request(
            &url("http://192.168.1.1/ctl"),
            "urn:x#Get",
            "<a/>",
        ))
        .unwrap();
        assert!(post.starts_with("POST /ctl HTTP/1.1\r\n"));
        assert!(post.contains("SOAPAction: \"urn:x#Get\"\r\n"));
        assert!(post.contains("Content-Length: 4\r\n"));
        assert!(post.ends_with("\r\n\r\n<a/>"));
    }

    #[test]
    fn reads_an_answer_with_a_length() {
        let raw =
            b"HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\ncontent-length: 5\r\n\r\nhelloEXTRA";
        let response = parse_response(raw).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.text(), "hello");
    }

    #[test]
    fn reads_an_answer_until_the_connection_closed() {
        let raw = b"HTTP/1.0 200 OK\r\n\r\nwhole rest";
        assert_eq!(parse_response(raw).unwrap().text(), "whole rest");
    }

    #[test]
    fn reads_a_chunked_answer() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6;ext=1\r\n world\r\n0\r\n\r\n";
        assert_eq!(parse_response(raw).unwrap().text(), "hello world");
    }

    #[test]
    fn reports_other_statuses_without_following_them() {
        let raw = b"HTTP/1.1 302 Found\r\nLocation: http://elsewhere/\r\nContent-Length: 0\r\n\r\n";
        let response = parse_response(raw).unwrap();
        assert_eq!(response.status, 302);
        assert!(response.body.is_empty());
    }

    #[test]
    fn refuses_what_is_not_a_complete_http_answer() {
        assert!(parse_response(b"").is_none());
        assert!(
            parse_response(b"HTTP/1.1 200 OK\r\n").is_none(),
            "no end of headers"
        );
        assert!(parse_response(b"SSH-2.0-OpenSSH\r\n\r\n").is_none());
        assert!(parse_response(b"HTTP/1.1 abc OK\r\n\r\n").is_none());
        let broken = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nhello\r\n";
        assert!(parse_response(broken).is_none());
        let cut = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n10\r\nshort";
        assert!(parse_response(cut).is_none());
    }

    #[test]
    fn refuses_a_body_over_the_limit() {
        let mut raw = b"HTTP/1.1 200 OK\r\n\r\n".to_vec();
        raw.extend(std::iter::repeat_n(b'x', MAX_BODY + 1));
        assert!(parse_response(&raw).is_none());

        let mut chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        for _ in 0..3 {
            chunked.extend_from_slice(b"7000\r\n");
            chunked.extend(std::iter::repeat_n(b'x', 0x7000));
            chunked.extend_from_slice(b"\r\n");
        }
        chunked.extend_from_slice(b"0\r\n\r\n");
        assert!(parse_response(&chunked).is_none());
    }
}
