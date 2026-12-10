//! What the DNS sensor counted, saved with the history and read back (ADR-027).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use spiderred_core::api::{AdapterKind, HistoryResolution};
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::model::{DeviceId, MacAddress};
use spiderred_core::net_source::{NeighborState, RawNeighbor, RawNetwork};
use spiderred_server::{ApiToken, App, Clock, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);
const ROUTER: MacAddress = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);
const TV: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);

/// The history clock starts here and only moves when a test moves it.
const START: &str = "2026-12-02T10:00:00Z";

struct Harness {
    app: App,
    router: Router,
    store: Arc<Store>,
}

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

fn neighbor(address: &str, mac: MacAddress) -> RawNeighbor {
    RawNeighbor {
        interface_index: 16,
        ip: ip(address),
        mac,
        state: NeighborState::Reachable,
    }
}

async fn harness() -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.20", PHONE),
        neighbor("192.168.1.21", TV),
    ]);
    let store = Arc::new(Store::open_in_memory().unwrap());
    let clock_ms = Arc::new(AtomicI64::new(
        START.parse::<Timestamp>().unwrap().as_millisecond(),
    ));
    let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
    config.time_zone = TimeZone::UTC.into();
    // Nothing listens there, so the self-test is answered with a failure at once.
    config.dns_upstream_addresses = vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 9))];
    config.dns_lookup_budget = Duration::from_millis(100);
    config.clock = Clock::from_fn(move || {
        Timestamp::from_millisecond(clock_ms.load(Ordering::SeqCst)).unwrap()
    });
    let app = App::new(
        ADDR.parse().unwrap(),
        config,
        Host::service(Arc::clone(&source)),
        Arc::clone(&store),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    // The address a request came from is how the service finds out who sent it.
    let router = app
        .router()
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    Harness { app, router, store }
}

fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
}

async fn get_json(router: &Router, path: &str) -> (StatusCode, Value) {
    let response = router
        .clone()
        .oneshot(request("GET", path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn turn_on(h: &mut Harness) {
    let response = h
        .router
        .clone()
        .oneshot(
            request("PATCH", "/api/v1/settings")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "dnsSensor": true }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    h.app.dns_sensor_now().await;
}

fn device_id(h: &Harness, mac: MacAddress) -> DeviceId {
    h.store
        .list_devices()
        .unwrap()
        .into_iter()
        .find(|device| device.mac == mac)
        .unwrap()
        .id
}

#[tokio::test]
async fn saves_what_each_device_asked_for_with_the_history() {
    let mut h = harness().await;
    let phone = ip("192.168.1.20");
    for _ in 0..3 {
        h.app.count_lookup_now(phone, "www.example.com");
    }
    h.app.count_lookup_now(phone, "api.example.com");
    h.app
        .count_lookup_now(ip("192.168.1.99"), "stranger.example");
    h.app.count_lookup_now(ip("127.0.0.1"), "pc.example");
    h.app.flush_history_now().await;

    let phone_id = device_id(&h, PHONE);
    let pc_id = device_id(&h, PC);
    let by_device = h
        .store
        .lookups_by_device(HistoryResolution::Day, 0, i64::MAX)
        .unwrap();
    assert_eq!(by_device, vec![(phone_id, 4), (pc_id, 1)]);

    let (status, body) = get_json(&h.router, "/api/v1/history/lookup-devices?range=day").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["range"], "day");
    assert_eq!(
        body["items"].as_array().unwrap().len(),
        1,
        "this PC is left out"
    );
    assert_eq!(body["items"][0]["deviceId"], phone_id.0);
    assert_eq!(body["items"][0]["lookups"], 4);
    assert_eq!(
        body["totalLookups"], 6,
        "a lookup from an unknown address still counts in the total"
    );
}

#[tokio::test]
async fn lists_the_names_one_device_asked_for_most_often_first() {
    let mut h = harness().await;
    let phone = ip("192.168.1.20");
    for _ in 0..3 {
        h.app.count_lookup_now(phone, "www.example.com");
    }
    h.app.count_lookup_now(phone, "api.example.org");
    h.app.flush_history_now().await;

    let phone_id = device_id(&h, PHONE);
    let (status, body) = get_json(
        &h.router,
        &format!("/api/v1/history/lookups?range=week&device={}", phone_id.0),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["deviceId"], phone_id.0);
    let names: Vec<(&str, u64)> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["name"].as_str().unwrap(),
                item["lookups"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(names, vec![("www.example.com", 3), ("api.example.org", 1)]);
    assert_eq!(body["otherLookups"], 0);
}

#[tokio::test]
async fn puts_the_names_of_one_owner_together_in_what_a_device_asked_for() {
    let mut h = harness().await;
    let phone = ip("192.168.1.20");
    for _ in 0..2 {
        h.app.count_lookup_now(phone, "a.cdn.sample.org");
    }
    h.app.count_lookup_now(phone, "b.cdn.sample.org");
    h.app.count_lookup_now(phone, "www.sample.org");
    h.app.count_lookup_now(phone, "single.example.net");
    h.app.flush_history_now().await;

    let phone_id = device_id(&h, PHONE);
    let (status, body) = get_json(
        &h.router,
        &format!("/api/v1/history/lookups?range=week&device={}", phone_id.0),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{body}");
    assert_eq!(items[0]["name"], "sample.org");
    assert_eq!(items[0]["lookups"], 4);
    assert_eq!(
        items[0]["includes"],
        json!(["a.cdn.sample.org", "b.cdn.sample.org", "www.sample.org"])
    );
    assert_eq!(items[1]["name"], "single.example.net");
    assert_eq!(items[1]["includes"], json!([]));
}

#[tokio::test]
async fn refuses_questions_it_cannot_answer() {
    let h = harness().await;
    let phone_id = device_id(&h, PHONE).0;
    for path in [
        "/api/v1/history/lookup-devices?range=hour".to_owned(),
        "/api/v1/history/lookups?range=hour&device=1".to_owned(),
        "/api/v1/history/lookups?range=day".to_owned(),
        "/api/v1/history/lookups?device=abc".to_owned(),
        "/api/v1/history/lookup-devices?device=1".to_owned(),
        format!("/api/v1/history/lookups?range=day&device={phone_id}&other=1"),
    ] {
        let (status, body) = get_json(&h.router, &path).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(body["status"], 400, "{path}");
    }
    let (status, _) = get_json(&h.router, "/api/v1/history/lookups?range=day&device=999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn tells_who_asks_and_who_does_not_while_the_sensor_is_on() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    let phone = ip("192.168.1.20");
    h.app.count_lookup_now(phone, "www.example.com");
    h.app.count_lookup_now(phone, "dns.google");
    h.app.flush_history_now().await;

    let (status, body) = get_json(&h.router, "/api/v1/lookups").await;
    assert_eq!(status, StatusCode::OK);
    let coverage = &body["coverage"];
    assert_eq!(
        coverage["devicesOnline"], 2,
        "the phone and the TV: {coverage}"
    );
    let ids = |list: &Value| -> Vec<i64> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|device| device["id"].as_i64().unwrap())
            .collect()
    };
    assert_eq!(ids(&coverage["using"]), vec![device_id(&h, PHONE).0]);
    assert_eq!(ids(&coverage["notUsing"]), vec![device_id(&h, TV).0]);
    assert_eq!(
        ids(&coverage["encryptedDns"]),
        vec![device_id(&h, PHONE).0],
        "the phone looked up the name of an encrypted lookup service"
    );
}

#[tokio::test]
async fn says_nothing_about_who_asks_while_the_sensor_is_off() {
    let mut h = harness().await;
    h.app
        .count_lookup_now(ip("192.168.1.20"), "www.example.com");
    h.app.flush_history_now().await;
    let (_, body) = get_json(&h.router, "/api/v1/lookups").await;
    assert_eq!(body["state"], "off");
    assert_eq!(body["coverage"]["devicesOnline"], 0);
    assert!(body["coverage"]["using"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn keeps_how_long_it_listened_so_a_quiet_hour_is_not_a_gap() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    h.app.dns_sensor_now().await;
    h.app.flush_history_now().await;

    let hours = h
        .store
        .sensor_rows(HistoryResolution::Hour, 0, i64::MAX)
        .unwrap();
    assert_eq!(hours.len(), 1);
    assert!(hours[0].measured_ms >= 1_000, "{hours:?}");
    assert_eq!(hours[0].lookups, 0, "nobody asked");
    let (_, body) = get_json(&h.router, "/api/v1/history/lookup-devices?range=day").await;
    assert!(body["measuredSeconds"].as_u64().unwrap() >= 1);
    assert_eq!(body["totalLookups"], 0);
}

#[tokio::test]
async fn writes_nothing_while_the_sensor_never_ran() {
    let mut h = harness().await;
    h.app.flush_history_now().await;
    assert!(
        h.store
            .sensor_rows(HistoryResolution::Minute, 0, i64::MAX)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn forgets_lookups_that_were_not_saved_yet_when_history_is_deleted() {
    let mut h = harness().await;
    h.app
        .count_lookup_now(ip("192.168.1.20"), "www.example.com");
    let response = h
        .router
        .clone()
        .oneshot(
            request("DELETE", "/api/v1/history")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    h.app.flush_history_now().await;

    assert!(h.store.lookup_pairs_since(0).unwrap().is_empty());
    assert!(
        h.store
            .sensor_rows(HistoryResolution::Day, 0, i64::MAX)
            .unwrap()
            .is_empty()
    );
}
