#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]
//! The local API token (ADR-019): every request needs it, except the CORS preflight.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::Value;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_server::{ApiToken, App, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const OTHER: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

async fn router() -> Router {
    let app = App::new(
        ADDR.parse().unwrap(),
        ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap()),
        Host::in_process(Arc::new(FakeNetSource::new())),
        Arc::new(Store::open_in_memory().unwrap()),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    app.router()
}

fn request(path: &str, authorization: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder().uri(path).header(header::HOST, ADDR);
    if let Some(value) = authorization {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    builder.body(Body::empty()).unwrap()
}

async fn send(router: &Router, request: Request<Body>) -> Response<Body> {
    router.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn refuses_a_request_without_a_token() {
    let router = router().await;
    let response = send(&router, request("/api/v1/health", None)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let problem: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(problem["status"], 401);
    assert!(!problem.to_string().contains(TOKEN));
}

#[tokio::test]
async fn refuses_a_wrong_token_in_any_form() {
    let router = router().await;
    let wrong = [
        format!("Bearer {OTHER}"),
        format!("Bearer {}", &TOKEN[..63]),
        format!("Bearer {TOKEN}0"),
        "Bearer ".to_owned(),
        TOKEN.to_owned(),
        format!("Basic {TOKEN}"),
    ];
    for value in wrong {
        let response = send(&router, request("/api/v1/health", Some(&value))).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{value}");
    }
}

#[tokio::test]
async fn accepts_the_right_token() {
    let router = router().await;
    for value in [format!("Bearer {TOKEN}"), format!("bearer {TOKEN}")] {
        let response = send(&router, request("/api/v1/health", Some(&value))).await;
        assert_eq!(response.status(), StatusCode::OK, "{value}");
    }
}

#[tokio::test]
async fn protects_every_route_including_unknown_ones_and_events() {
    let router = router().await;
    for path in [
        "/api/v1/network",
        "/api/v1/devices",
        "/api/v1/connections",
        "/api/v1/settings",
        "/api/v1/events",
        "/api/v1/nothing-here",
    ] {
        let response = send(&router, request(path, None)).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn answers_a_preflight_without_a_token_and_allows_the_header() {
    let router = router().await;
    let preflight = Request::builder()
        .method("OPTIONS")
        .uri("/api/v1/devices")
        .header(header::HOST, ADDR)
        .header(header::ORIGIN, "http://tauri.localhost")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
        .body(Body::empty())
        .unwrap();
    let response = send(&router, preflight).await;
    assert!(response.status().is_success(), "{}", response.status());
    let allowed = response.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS]
        .to_str()
        .unwrap()
        .to_ascii_lowercase();
    assert!(allowed.contains("authorization"), "{allowed}");
}

#[tokio::test]
async fn checks_the_host_before_the_token() {
    let router = router().await;
    let request = Request::builder()
        .uri("/api/v1/health")
        .header(header::HOST, "evil.example")
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&router, request).await.status(), StatusCode::FORBIDDEN);
}
