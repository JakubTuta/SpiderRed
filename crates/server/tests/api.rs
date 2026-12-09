//! End-to-end tests of the HTTP API, driven through the router with a fake operating system.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spiderred_core::api::AdapterKind;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{
    NeighborState, ProcessLabel, RawConnection, RawNeighbor, RawNetwork, TcpState,
};
use spiderred_server::{ApiToken, App, ServerConfig, ServerError};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
/// The token the test servers accept (ADR-019).
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The usual settings with the test token.
fn config() -> ServerConfig {
    ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap())
}

/// The `Authorization` header value the test token needs.
fn bearer() -> String {
    format!("Bearer {TOKEN}")
}
const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);
const ROUTER: MacAddress = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);
const LAPTOP: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn network() -> RawNetwork {
    RawNetwork {
        interface_index: 16,
        adapter_name: "Ethernet".into(),
        adapter_description: "Test adapter".into(),
        kind: AdapterKind::Ethernet,
        mac: PC,
        local_ips: vec![ip("192.168.1.57")],
        ipv4_prefix_len: Some(24),
        gateways: vec![ip("192.168.1.1")],
        dns_servers: vec![ip("192.168.1.1")],
        ipv6_prefixes: Vec::new(),
    }
}

fn neighbor(address: &str, mac: MacAddress, state: NeighborState) -> RawNeighbor {
    RawNeighbor {
        interface_index: 16,
        ip: ip(address),
        mac,
        state,
    }
}

fn connection(program: &str, remote: &str, state: TcpState) -> RawConnection {
    RawConnection {
        local_ip: ip("192.168.1.57"),
        local_port: 50_000,
        remote_ip: ip(remote),
        remote_port: 443,
        state,
        pid: 1234,
        process: ProcessLabel::Named(program.to_owned()),
    }
}

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
}

async fn harness() -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER, NeighborState::Reachable),
        neighbor("192.168.1.20", PHONE, NeighborState::Reachable),
    ]);
    source.set_connections(vec![
        connection("chrome", "93.184.216.34", TcpState::Established),
        connection("chrome", "192.168.1.20", TcpState::Established),
        connection("svchost", "0.0.0.0", TcpState::Listen),
    ]);
    let app = App::new(
        ADDR.parse().unwrap(),
        config(),
        Host::in_process(Arc::clone(&source)),
        Arc::new(Store::open_in_memory().unwrap()),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app.router();
    Harness {
        app,
        router,
        source,
    }
}

fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, bearer())
}

async fn send(router: &Router, request: Request<Body>) -> Response<Body> {
    router.clone().oneshot(request).await.unwrap()
}

async fn json_of(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn get_json(router: &Router, path: &str) -> (StatusCode, Value) {
    let response = send(router, request("GET", path).body(Body::empty()).unwrap()).await;
    let status = response.status();
    (status, json_of(response).await)
}

fn patch_json(path: &str, body: &Value) -> Request<Body> {
    request("PATCH", path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn health_reports_ok_and_forbids_caching() {
    let h = harness().await;
    let response = send(
        &h.router,
        request("GET", "/api/v1/health")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        response.headers()[header::X_CONTENT_TYPE_OPTIONS],
        "nosniff"
    );
    let body = json_of(response).await;
    assert_eq!(body["status"], "ok");
    assert!(body["uptimeSecs"].is_u64());
    assert_eq!(body["mode"], "inProcess");
}

#[tokio::test]
async fn network_describes_the_primary_adapter() {
    let h = harness().await;
    let (status, body) = get_json(&h.router, "/api/v1/network").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["connected"], true);
    assert_eq!(body["adapterKind"], "ethernet");
    assert_eq!(body["localIp"], "192.168.1.57");
    assert_eq!(body["gatewayIp"], "192.168.1.1");
    assert_eq!(body["subnet"], "192.168.1.0/24");
    assert_eq!(body["deviceCount"], 3);
    assert_eq!(body["onlineDeviceCount"], 3);
}

#[tokio::test]
async fn network_reports_disconnected_when_offline() {
    let mut h = harness().await;
    h.source.set_network(None);
    h.app.poll_now().await;
    let (_, body) = get_json(&h.router, "/api/v1/network").await;
    assert_eq!(body["connected"], false);
    assert_eq!(body["localIp"], Value::Null);
}

#[tokio::test]
async fn devices_lists_router_this_pc_and_others_in_order() {
    let h = harness().await;
    let (status, body) = get_json(&h.router, "/api/v1/devices").await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    let names: Vec<&str> = items.iter().map(|d| d["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Your router", "This PC", "Unnamed device"]);
    assert_eq!(items[0]["isRouter"], true);
    assert_eq!(items[1]["isThisPc"], true);
    assert_eq!(items[2]["usesPrivateAddress"], true);
    assert_eq!(items[2]["ips"], json!(["192.168.1.20"]));
}

#[tokio::test]
async fn keeps_the_last_answers_while_windows_cannot_be_read_and_moves_on_after() {
    let mut h = harness().await;
    h.source.set_failing(true);
    h.app.poll_now().await;

    let (_, devices) = get_json(&h.router, "/api/v1/devices").await;
    assert_eq!(devices["items"].as_array().unwrap().len(), 3);
    let (_, connections) = get_json(&h.router, "/api/v1/connections").await;
    assert_eq!(connections["items"].as_array().unwrap().len(), 2);

    h.source.set_failing(false);
    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER, NeighborState::Reachable),
        neighbor("192.168.1.20", PHONE, NeighborState::Reachable),
        neighbor("192.168.1.21", LAPTOP, NeighborState::Reachable),
    ]);
    h.app.poll_now().await;

    let (status, devices) = get_json(&h.router, "/api/v1/devices").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        devices["items"].as_array().unwrap().len(),
        4,
        "the laptop that came while nothing could be read is found now"
    );
}

#[tokio::test]
async fn connections_show_programs_and_name_the_other_side() {
    let h = harness().await;
    let (_, body) = get_json(&h.router, "/api/v1/connections").await;
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "the listening socket is hidden");
    let kinds: Vec<&str> = items
        .iter()
        .map(|c| c["remoteKind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"internet") && kinds.contains(&"device"));
    assert!(items.iter().all(|c| c["program"] == "chrome"));
}

#[tokio::test]
async fn renaming_a_device_is_saved_and_shown() {
    let mut h = harness().await;
    let (_, body) = get_json(&h.router, "/api/v1/devices").await;
    let phone = body["items"][2].clone();
    let id = phone["id"].as_i64().unwrap();

    let response = send(
        &h.router,
        patch_json(
            &format!("/api/v1/devices/{id}"),
            &json!({"name": "  Anna's phone "}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let updated = json_of(response).await;
    assert_eq!(updated["name"], "Anna's phone");
    assert_eq!(updated["userName"], "Anna's phone");
    assert_eq!(updated["online"], true);

    h.app.poll_now().await;
    let (_, body) = get_json(&h.router, "/api/v1/devices").await;
    assert!(
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["name"] == "Anna's phone")
    );

    let response = send(
        &h.router,
        patch_json(&format!("/api/v1/devices/{id}"), &json!({"name": null})),
    )
    .await;
    assert_eq!(json_of(response).await["name"], "Unnamed device");
}

#[tokio::test]
async fn rename_rejects_bad_input_with_problem_json() {
    let h = harness().await;
    let (_, body) = get_json(&h.router, "/api/v1/devices").await;
    let id = body["items"][0]["id"].as_i64().unwrap();
    let path = format!("/api/v1/devices/{id}");

    for bad in [
        json!({"name": ""}),
        json!({"name": "   "}),
        json!({"name": "a".repeat(65)}),
    ] {
        let response = send(&h.router, patch_json(&path, &bad)).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
        let problem = json_of(response).await;
        assert_eq!(problem["status"], 422);
        assert!(problem["detail"].as_str().unwrap().len() > 5);
    }

    let response = send(&h.router, patch_json(&path, &json!({}))).await;
    assert_eq!(
        response.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "name key is required"
    );

    let response = send(
        &h.router,
        patch_json(&path, &json!({"name": "x", "mac": "y"})),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown fields are refused"
    );

    let not_json = request("PATCH", &path)
        .body(Body::from(r#"{"name":"x"}"#))
        .unwrap();
    assert_eq!(
        send(&h.router, not_json).await.status(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );

    let broken = request("PATCH", &path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{"))
        .unwrap();
    assert_eq!(
        send(&h.router, broken).await.status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn rename_unknown_or_malformed_id() {
    let h = harness().await;
    let response = send(
        &h.router,
        patch_json("/api/v1/devices/9999", &json!({"name": "x"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );

    let response = send(
        &h.router,
        patch_json("/api/v1/devices/abc", &json!({"name": "x"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn unknown_paths_and_methods_return_problem_json() {
    let h = harness().await;
    let response = send(
        &h.router,
        request("GET", "/api/v1/nope").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );

    let response = send(
        &h.router,
        request("DELETE", "/api/v1/devices")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );
}

#[tokio::test]
async fn refuses_wrong_host_and_foreign_origin() {
    let h = harness().await;
    for host in [
        "evil.example",
        "evil.example:47821",
        "127.0.0.1:1",
        "[::1]:47821",
    ] {
        let request = Request::builder()
            .uri("/api/v1/health")
            .header(header::HOST, host)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            send(&h.router, request).await.status(),
            StatusCode::FORBIDDEN,
            "{host}"
        );
    }
    let no_host = Request::builder()
        .uri("/api/v1/health")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        send(&h.router, no_host).await.status(),
        StatusCode::FORBIDDEN
    );

    for origin in ["https://evil.example", "http://localhost:5173", "null"] {
        let request = request("GET", "/api/v1/health")
            .header(header::ORIGIN, origin)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            send(&h.router, request).await.status(),
            StatusCode::FORBIDDEN,
            "{origin}"
        );
    }
}

#[tokio::test]
async fn allows_the_desktop_app_origin_and_answers_preflight() {
    let h = harness().await;
    let get = request("GET", "/api/v1/health")
        .header(header::ORIGIN, "http://tauri.localhost")
        .body(Body::empty())
        .unwrap();
    let response = send(&h.router, get).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "http://tauri.localhost"
    );

    let preflight = request("OPTIONS", "/api/v1/devices/1")
        .header(header::ORIGIN, "http://tauri.localhost")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "PATCH")
        .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "content-type")
        .body(Body::empty())
        .unwrap();
    let response = send(&h.router, preflight).await;
    assert!(response.status().is_success(), "{}", response.status());
    let methods = response.headers()[header::ACCESS_CONTROL_ALLOW_METHODS]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(methods.contains("PATCH"));
    // "Delete history" is the one place the web app deletes something.
    assert!(methods.contains("DELETE"));
    assert!(!methods.contains("PUT"));
}

#[tokio::test]
async fn refuses_to_serve_on_a_public_address() {
    let result = App::new(
        "0.0.0.0:47821".parse::<SocketAddr>().unwrap(),
        config(),
        Host::in_process(Arc::new(FakeNetSource::new())),
        Arc::new(Store::open_in_memory().unwrap()),
        CancellationToken::new(),
    )
    .await;
    assert!(matches!(result, Err(ServerError::NotLoopback(_))));
}

#[tokio::test]
async fn events_announce_changes_and_end_on_shutdown() {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    let shutdown = CancellationToken::new();
    let mut app = App::new(
        ADDR.parse().unwrap(),
        config(),
        Host::in_process(Arc::clone(&source)),
        Arc::new(Store::open_in_memory().unwrap()),
        shutdown.clone(),
    )
    .await
    .unwrap();
    let router = app.router();

    let response = send(
        &router,
        request("GET", "/api/v1/events")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    let mut body = response.into_body();

    source.set_connections(vec![connection(
        "chrome",
        "93.184.216.34",
        TcpState::Established,
    )]);
    app.poll_now().await;

    let text = read_until(&mut body, "connections.changed").await;
    assert!(text.contains("event: connections.changed"), "{text}");
    assert!(text.contains("data: {}"), "{text}");

    shutdown.cancel();
    let end = tokio::time::timeout(Duration::from_secs(2), body.frame()).await;
    assert!(
        matches!(end, Ok(None)),
        "stream must end when the server shuts down"
    );
}

#[tokio::test]
async fn unchanged_polls_send_no_events() {
    let mut h = harness().await;
    let response = send(
        &h.router,
        request("GET", "/api/v1/events")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let mut body = response.into_body();
    h.app.poll_now().await;
    let nothing = tokio::time::timeout(Duration::from_millis(200), body.frame()).await;
    assert!(nothing.is_err(), "no change means no event");
}

async fn read_until(body: &mut Body, needle: &str) -> String {
    let mut text = String::new();
    while !text.contains(needle) {
        let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .expect("an event within 2 seconds")
            .expect("stream still open")
            .expect("readable frame");
        if let Ok(data) = frame.into_data() {
            text.push_str(&String::from_utf8_lossy(&data));
        }
    }
    text
}
