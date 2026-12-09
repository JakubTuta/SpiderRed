//! What the tests of blocking share: a server with a fake operating system, a clock that a test
//! moves by hand, and the requests the tests send.
#![allow(
    dead_code,
    reason = "every test file uses some of these helpers, not all"
)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, Response, StatusCode, header};
use http_body_util::BodyExt;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;
use spiderred_core::api::{BackendMode, UpdateSettingsRequest};
use spiderred_core::fake::FakeNetSource;
use spiderred_server::{ApiToken, App, Clock, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

pub const ADDR: &str = "127.0.0.1:47821";
pub const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
pub const START_MS: i64 = 1_796_292_000_000; // 2026-12-03T10:00:00Z

pub struct Harness {
    pub app: App,
    pub router: Router,
    pub source: Arc<FakeNetSource>,
    pub store: Arc<Store>,
    pub now_ms: Arc<AtomicI64>,
}

impl Harness {
    pub fn move_clock_minutes(&self, minutes: i64) {
        self.now_ms.fetch_add(minutes * 60_000, Ordering::SeqCst);
    }
}

pub async fn app_with(
    mode: BackendMode,
    store: Arc<Store>,
    now_ms: Arc<AtomicI64>,
    shutdown: CancellationToken,
) -> (App, Arc<FakeNetSource>) {
    let source = Arc::new(FakeNetSource::new());
    let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
    // A schedule means a wall clock, so the tests fix the zone.
    config.time_zone = TimeZone::UTC.into();
    let clock_ms = Arc::clone(&now_ms);
    config.clock = Clock::from_fn(move || {
        Timestamp::from_millisecond(clock_ms.load(Ordering::SeqCst)).unwrap()
    });
    let app = App::new(
        ADDR.parse().unwrap(),
        config,
        FakeNetSource::host(&source, mode),
        store,
        shutdown,
    )
    .await
    .unwrap();
    (app, source)
}

pub async fn harness_with(mode: BackendMode, store: Arc<Store>, now_ms: Arc<AtomicI64>) -> Harness {
    let (app, source) = app_with(
        mode,
        Arc::clone(&store),
        Arc::clone(&now_ms),
        CancellationToken::new(),
    )
    .await;
    // The address a request came from is how the service finds out who sent it.
    let router = app
        .router()
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    Harness {
        app,
        router,
        source,
        store,
        now_ms,
    }
}

pub async fn harness(mode: BackendMode) -> Harness {
    harness_with(mode, search_off_store(), Arc::new(AtomicI64::new(START_MS))).await
}

/// A new install searches the network. These tests start with the search off, so what they
/// check does not depend on a sweep.
pub fn search_off_store() -> Arc<Store> {
    let store = Store::open_in_memory().unwrap();
    store
        .update_settings(&UpdateSettingsRequest {
            discovery_enabled: Some(false),
            ..UpdateSettingsRequest::default()
        })
        .unwrap();
    Arc::new(store)
}

pub fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
}

pub async fn send(router: &Router, request: Request<Body>) -> Response<Body> {
    router.clone().oneshot(request).await.unwrap()
}

pub async fn json_of(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

pub async fn get_json(router: &Router, path: &str) -> (StatusCode, Value) {
    let response = send(router, request("GET", path).body(Body::empty()).unwrap()).await;
    let status = response.status();
    (status, json_of(response).await)
}

pub async fn patch_blocking(router: &Router, body: &Value) -> (StatusCode, Value) {
    let response = send(
        router,
        request("PATCH", "/api/v1/blocking")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    let status = response.status();
    (status, json_of(response).await)
}

/// A request with a JSON body.
pub fn json_request(method: &str, path: &str, body: &Value) -> Request<Body> {
    request(method, path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Sends a request with a JSON body and reads the answer as JSON (`Null` when it has no body).
pub async fn send_json(
    router: &Router,
    method: &str,
    path: &str,
    body: &Value,
) -> (StatusCode, Value) {
    let response = send(router, json_request(method, path, body)).await;
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

/// Sends a request that has no body and reads the answer as JSON (`Null` when it has no body).
pub async fn send_empty(router: &Router, method: &str, path: &str) -> (StatusCode, Value) {
    let response = send(router, request(method, path).body(Body::empty()).unwrap()).await;
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
