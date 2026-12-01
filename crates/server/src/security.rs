//! Request guard: only the local machine's own UI may talk to the API.
//!
//! Binding to loopback keeps other computers out. Checking `Host` defeats DNS-rebinding (a
//! malicious web page resolving its own name to 127.0.0.1). Checking `Origin` stops other
//! web pages from calling the API with the user's browser. See ADR-010.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;

/// Allowed `Host` and `Origin` values.
#[derive(Clone)]
pub(crate) struct Guard {
    hosts: Arc<[String]>,
    origins: Arc<[String]>,
}

impl Guard {
    /// Allows `127.0.0.1:<port>` and `localhost:<port>` as host, plus the given origins.
    pub(crate) fn new(local: SocketAddr, origins: &[String]) -> Self {
        let port = local.port();
        Self {
            hosts: Arc::from([format!("127.0.0.1:{port}"), format!("localhost:{port}")]),
            origins: origins
                .iter()
                .map(|o| o.trim_end_matches('/').to_owned())
                .collect(),
        }
    }

    fn host_allowed(&self, host: Option<&HeaderValue>) -> bool {
        host.and_then(|value| value.to_str().ok())
            .is_some_and(|host| {
                self.hosts
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(host))
            })
    }

    fn origin_allowed(&self, origin: Option<&HeaderValue>) -> bool {
        match origin {
            None => true,
            Some(value) => value
                .to_str()
                .is_ok_and(|origin| self.origins.iter().any(|allowed| allowed == origin)),
        }
    }
}

/// Middleware: reject bad `Host` / `Origin`, and mark every response as private and not cacheable.
pub(crate) async fn guard(State(guard): State<Guard>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    if !guard.host_allowed(headers.get(header::HOST))
        || !guard.origin_allowed(headers.get(header::ORIGIN))
    {
        return ApiError::forbidden().into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Guard {
        Guard::new(
            "127.0.0.1:47821".parse().unwrap(),
            &["http://tauri.localhost/".to_owned()],
        )
    }

    fn value(text: &str) -> HeaderValue {
        HeaderValue::from_str(text).unwrap()
    }

    #[test]
    fn accepts_loopback_hosts_on_the_right_port_only() {
        let g = guard();
        assert!(g.host_allowed(Some(&value("127.0.0.1:47821"))));
        assert!(g.host_allowed(Some(&value("LOCALHOST:47821"))));
        assert!(!g.host_allowed(Some(&value("127.0.0.1:1234"))));
        assert!(!g.host_allowed(Some(&value("evil.example"))));
        assert!(!g.host_allowed(Some(&value("evil.example:47821"))));
        assert!(!g.host_allowed(None));
    }

    #[test]
    fn accepts_missing_or_listed_origin_only() {
        let g = guard();
        assert!(g.origin_allowed(None));
        assert!(g.origin_allowed(Some(&value("http://tauri.localhost"))));
        assert!(!g.origin_allowed(Some(&value("https://evil.example"))));
        assert!(!g.origin_allowed(Some(&value("null"))));
    }
}
