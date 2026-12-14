//! Tests of the new-device alert: when a device that just joined is announced, and when the
//! app stays quiet.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spiderred_core::api::AdapterKind;
use spiderred_core::api::UpdateSettingsRequest;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{NeighborState, RawNeighbor, RawNetwork, UdpReply};
use spiderred_server::{ApiToken, App, NewDeviceAlert, ServerConfig};
use spiderred_store::Store;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::TryRecvError;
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
const TV: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e]);
const LAPTOP: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5f]);
const CONSOLE: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x60]);

fn network() -> RawNetwork {
    RawNetwork {
        interface_index: 16,
        adapter_name: "Ethernet".into(),
        adapter_description: "Test adapter".into(),
        kind: AdapterKind::Ethernet,
        mac: PC,
        local_ips: vec!["192.168.1.57".parse().unwrap()],
        ipv4_prefix_len: Some(24),
        gateways: vec!["192.168.1.1".parse().unwrap()],
        dns_servers: vec!["192.168.1.1".parse().unwrap()],
        ipv6_prefixes: Vec::new(),
    }
}

fn neighbor(ip: &str, mac: MacAddress) -> RawNeighbor {
    RawNeighbor {
        interface_index: 16,
        ip: ip.parse().unwrap(),
        mac,
        state: NeighborState::Reachable,
    }
}

/// A new install searches the network. These tests start with the search off, as the first
/// installs did, so what they check does not depend on a sweep.
fn search_off_store() -> Arc<Store> {
    let store = Store::open_in_memory().unwrap();
    store
        .update_settings(&UpdateSettingsRequest {
            discovery_enabled: Some(false),
            ..UpdateSettingsRequest::default()
        })
        .unwrap();
    Arc::new(store)
}

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
    alerts: Receiver<NewDeviceAlert>,
}

/// An app whose first poll sees the router and this PC.
async fn harness() -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_neighbors(vec![neighbor("192.168.1.1", ROUTER)]);
    let config = ServerConfig {
        probe_spacing: Duration::ZERO,
        ..config()
    };
    let app = App::new(
        ADDR.parse().unwrap(),
        config,
        Host::in_process(Arc::clone(&source)),
        search_off_store(),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app.router();
    let alerts = app.new_device_alerts();
    Harness {
        app,
        router,
        source,
        alerts,
    }
}

async fn patch_settings(h: &Harness, body: &Value) {
    let request = Request::builder()
        .method("PATCH")
        .uri("/api/v1/settings")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    h.router.clone().oneshot(request).await.unwrap();
}

fn nothing(alerts: &mut Receiver<NewDeviceAlert>) -> bool {
    matches!(alerts.try_recv(), Err(TryRecvError::Empty))
}

#[tokio::test]
async fn announces_a_device_that_joins_after_the_start() {
    let mut h = harness().await;
    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.30", TV),
    ]);
    h.app.poll_now().await;

    let alert = h.alerts.try_recv().expect("an alert");
    assert_eq!(alert.devices.len(), 1);
    assert_eq!(alert.devices[0].name, None);
    assert_eq!(
        alert.toast_text().unwrap().title,
        "New device on your network"
    );

    h.app.poll_now().await;
    assert!(
        nothing(&mut h.alerts),
        "the same device is not announced twice"
    );
}

#[tokio::test]
async fn stays_quiet_about_devices_in_the_first_poll() {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.30", TV),
        neighbor("192.168.1.31", LAPTOP),
    ]);
    let app = App::new(
        ADDR.parse().unwrap(),
        config(),
        Host::in_process(source),
        search_off_store(),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let mut alerts = app.new_device_alerts();
    assert!(nothing(&mut alerts));
}

#[tokio::test]
async fn groups_several_new_devices_into_one_alert() {
    let mut h = harness().await;
    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.30", TV),
        neighbor("192.168.1.31", LAPTOP),
    ]);
    h.app.poll_now().await;

    let alert = h.alerts.try_recv().expect("an alert");
    assert_eq!(alert.devices.len(), 2);
    assert_eq!(
        alert.toast_text().unwrap().body,
        "2 new devices just joined. Open SpiderRed to see them."
    );
    assert!(nothing(&mut h.alerts));
}

#[tokio::test]
async fn stays_quiet_when_the_person_turned_alerts_off() {
    let mut h = harness().await;
    patch_settings(&h, &json!({ "notifyNewDevices": false })).await;
    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.30", TV),
    ]);
    h.app.poll_now().await;
    assert!(nothing(&mut h.alerts));

    // Turning alerts back on does not bring back what was skipped.
    patch_settings(&h, &json!({ "notifyNewDevices": true })).await;
    h.app.poll_now().await;
    assert!(nothing(&mut h.alerts));
}

#[tokio::test]
async fn stays_quiet_about_what_the_first_search_finds_but_not_about_later_devices() {
    let mut h = harness().await;
    h.source.set_arp_replies(HashMap::from([
        (Ipv4Addr::new(192, 168, 1, 30), TV),
        (Ipv4Addr::new(192, 168, 1, 31), LAPTOP),
    ]));
    patch_settings(&h, &json!({ "discoveryEnabled": true })).await;

    h.app.sweep_now().await;
    assert!(nothing(&mut h.alerts), "those devices were always there");

    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.32", CONSOLE),
    ]);
    h.app.poll_now().await;
    let alert = h.alerts.try_recv().expect("an alert for the console");
    assert_eq!(alert.devices.len(), 1);
}

#[tokio::test]
async fn names_a_device_that_a_search_found_after_the_first_one() {
    let mut h = harness().await;
    patch_settings(&h, &json!({ "discoveryEnabled": true })).await;
    h.app.sweep_now().await;
    assert!(nothing(&mut h.alerts));

    h.source
        .set_arp_replies(HashMap::from([(Ipv4Addr::new(192, 168, 1, 30), TV)]));
    h.source.set_udp_responder(|query| {
        if *query.target.ip() != Ipv4Addr::new(192, 168, 1, 30) || query.target.port() != 137 {
            return Vec::new();
        }
        let mut packet = vec![0x00, 0x01, 0x84, 0x00, 0, 0, 0, 1, 0, 0, 0, 0, 0xC0, 0x0C];
        packet.extend_from_slice(&[0x00, 0x21, 0x00, 0x01, 0, 0, 0, 0]);
        let mut data = vec![1];
        data.extend_from_slice(format!("{:<15}", "ANNA-LAPTOP").as_bytes());
        data.extend_from_slice(&[0x00, 0x04, 0x00]);
        data.extend_from_slice(&[0; 46]);
        packet.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
        packet.extend_from_slice(&data);
        vec![UdpReply {
            from: SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 30), 137),
            payload: packet,
        }]
    });
    h.app.sweep_now().await;

    let alert = h.alerts.try_recv().expect("an alert");
    assert_eq!(alert.devices.len(), 1);
    assert_eq!(alert.devices[0].name.as_deref(), Some("ANNA-LAPTOP"));
    // The maker comes from the bundled list, so only the start and the end are fixed.
    let body = alert.toast_text().unwrap().body;
    assert!(body.starts_with("\u{201C}ANNA-LAPTOP\u{201D}"), "{body}");
    assert!(body.ends_with(" just joined."), "{body}");
}

/// Asks `GET /api/v1/alerts` with the test token.
async fn get_alerts(h: &Harness, query: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .uri(format!("/api/v1/alerts{query}"))
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, bearer())
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn lists_alerts_for_the_desktop_app_and_returns_only_newer_ones() {
    let mut h = harness().await;
    let (status, body) = get_alerts(&h, "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"], json!([]));

    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.30", TV),
    ]);
    h.app.poll_now().await;
    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.30", TV),
        neighbor("192.168.1.32", CONSOLE),
    ]);
    h.app.poll_now().await;

    let (_, body) = get_alerts(&h, "").await;
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], 1);
    assert_eq!(items[1]["id"], 2);
    assert_eq!(items[0]["title"], "New device on your network");
    // The maker comes from the bundled list, so only the start and the end are fixed.
    let text = items[0]["body"].as_str().unwrap();
    assert!(text.starts_with("An unnamed "), "{text}");
    assert!(text.ends_with(" just joined."), "{text}");
    assert!(items[0]["createdAt"].is_string());

    let (_, body) = get_alerts(&h, "?after=1").await;
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
    assert_eq!(body["items"][0]["id"], 2);
    let (_, body) = get_alerts(&h, "?after=2").await;
    assert_eq!(body["items"], json!([]));
}

#[tokio::test]
async fn points_the_alert_at_the_page_of_the_one_device_that_joined() {
    let mut h = harness().await;
    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.30", TV),
    ]);
    h.app.poll_now().await;

    let (_, body) = get_alerts(&h, "").await;
    let link = &body["items"][0]["link"];
    assert_eq!(link["page"], "device");
    assert!(link["id"].as_i64().is_some_and(|id| id > 0), "{link}");

    // The id is the one the device list gives, so the page the click opens exists.
    let request = Request::builder()
        .uri("/api/v1/devices")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, bearer())
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let devices: Value = serde_json::from_slice(&bytes).unwrap();
    let ids: Vec<&Value> = devices["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|device| &device["id"])
        .collect();
    assert!(ids.contains(&&link["id"]), "{link} is not in {ids:?}");
}

#[tokio::test]
async fn points_the_alert_at_the_device_list_when_several_joined() {
    let mut h = harness().await;
    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.30", TV),
        neighbor("192.168.1.31", LAPTOP),
    ]);
    h.app.poll_now().await;

    let (_, body) = get_alerts(&h, "").await;
    assert_eq!(body["items"][0]["link"], json!({ "page": "devices" }));
}

#[tokio::test]
async fn refuses_a_query_it_does_not_understand() {
    let h = harness().await;
    for query in [
        "?after=abc",
        "?after=-1",
        "?since=1",
        "?after=1&x=2",
        "?after",
    ] {
        let (status, _) = get_alerts(&h, query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
    }
}
