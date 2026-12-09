//! Tests of whole-home internet use: the router's UPnP byte counters, driven with a fake
//! operating system and a fake router.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use spiderred_core::api::{AdapterKind, HistoryResolution};
use spiderred_core::fake::FakeNetSource;
use spiderred_core::history::Scope;
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{RawNetwork, UdpReply};
use spiderred_server::{ApiToken, App, Clock, ServerConfig};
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
const ROUTER_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);
const SSDP_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);

const SERVICE: &str = "urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1";

fn network() -> RawNetwork {
    RawNetwork {
        interface_index: 16,
        adapter_name: "Ethernet".into(),
        adapter_description: "Test adapter".into(),
        kind: AdapterKind::Ethernet,
        mac: PC,
        local_ips: vec!["192.168.1.57".parse().unwrap()],
        ipv4_prefix_len: Some(24),
        gateways: vec![ROUTER_IP.into()],
        dns_servers: vec![ROUTER_IP.into()],
        ipv6_prefixes: Vec::new(),
    }
}

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
    store: Arc<Store>,
}

async fn harness() -> Harness {
    harness_with(ServerConfig {
        probe_spacing: Duration::ZERO,
        ..config()
    })
    .await
}

async fn harness_with(config: ServerConfig) -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_arp_replies(HashMap::from([(ROUTER_IP, ROUTER)]));
    let store = Arc::new(Store::open_in_memory().unwrap());
    let app = App::new(
        ADDR.parse().unwrap(),
        config,
        Host::in_process(Arc::clone(&source)),
        Arc::clone(&store),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app.router();
    Harness {
        app,
        router,
        source,
        store,
    }
}

async fn set_search(h: &Harness, enabled: bool) {
    let request = Request::builder()
        .method("PATCH")
        .uri("/api/v1/settings")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "discoveryEnabled": enabled }).to_string(),
        ))
        .unwrap();
    h.router.clone().oneshot(request).await.unwrap();
}

async fn network_json(h: &Harness) -> Value {
    let request = Request::builder()
        .uri("/api/v1/network")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, bearer())
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

fn description(control: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><root xmlns=\"urn:schemas-upnp-org:device-1-0\"><device>\
         <deviceType>urn:schemas-upnp-org:device:InternetGatewayDevice:1</deviceType>\
         <friendlyName>Home Router</friendlyName><modelName>R1</modelName>\
         <serviceList><service><serviceType>{SERVICE}</serviceType>\
         <controlURL>{control}</controlURL></service></serviceList></device></root>"
    )
}

fn http_ok(body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn counter_answer(name: &str, value: u64) -> Vec<u8> {
    http_ok(&format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"x\"><s:Body>\
         <u:Get{name}Response xmlns:u=\"{SERVICE}\"><New{name}>{value}</New{name}>\
         </u:Get{name}Response></s:Body></s:Envelope>"
    ))
}

/// The router answers the search, serves its description at `/rootDesc.xml`, and reports
/// counters that grow by `step` bytes at every reading.
fn install_router(source: &FakeNetSource, control: &'static str, step: u64) {
    source.set_udp_responder(|query| {
        if *query.target.ip() != SSDP_GROUP {
            return Vec::new();
        }
        let answer = "HTTP/1.1 200 OK\r\nLOCATION: http://192.168.1.1:5000/rootDesc.xml\r\n\
                      ST: upnp:rootdevice\r\n\r\n";
        vec![UdpReply {
            from: SocketAddrV4::new(ROUTER_IP, 1900),
            payload: answer.as_bytes().to_vec(),
        }]
    });
    let received = AtomicU64::new(1_000_000);
    let sent = AtomicU64::new(500_000);
    source.set_tcp_responder(move |target, request| {
        let text = String::from_utf8_lossy(request);
        if *target.ip() != ROUTER_IP {
            return None;
        }
        if text.starts_with("GET /rootDesc.xml ") {
            return Some(http_ok(&description(control)));
        }
        if text.contains("#GetTotalBytesReceived") {
            let value = received.fetch_add(step, Ordering::SeqCst);
            return Some(counter_answer("TotalBytesReceived", value));
        }
        if text.contains("#GetTotalBytesSent") {
            let value = sent.fetch_add(step / 10, Ordering::SeqCst);
            return Some(counter_answer("TotalBytesSent", value));
        }
        None
    });
}

fn posts(source: &FakeNetSource) -> Vec<SocketAddrV4> {
    source
        .tcp_sent()
        .into_iter()
        .filter(|(_, request)| request.starts_with(b"POST "))
        .map(|(target, _)| target)
        .collect()
}

async fn pause() {
    tokio::time::sleep(Duration::from_millis(30)).await;
}

#[tokio::test]
async fn measures_the_whole_homes_internet_use_from_the_routers_counters() {
    let mut h = harness().await;
    install_router(&h.source, "/ctl/CmnIfCfg", 3_000_000);
    set_search(&h, true).await;
    h.app.sweep_now().await;

    h.app.measure_traffic_now().await;
    let first = network_json(&h).await;
    assert_eq!(first["routerSharesTraffic"], true);
    assert_eq!(
        first["homeTraffic"],
        Value::Null,
        "one reading is not a speed"
    );

    pause().await;
    h.app.measure_traffic_now().await;
    let second = network_json(&h).await;
    let speed = &second["homeTraffic"];
    assert!(
        speed["downloadBytesPerSec"].as_u64().unwrap() > 0,
        "{second}"
    );
    assert!(speed["uploadBytesPerSec"].as_u64().unwrap() > 0);
    assert!(speed["measuredAt"].is_string());
}

#[tokio::test]
async fn saves_the_bytes_between_two_readings_in_the_history() {
    // The history clock only moves when the test moves it: the second reading is 10 s later.
    let start = "2026-12-02T10:00:00Z"
        .parse::<Timestamp>()
        .unwrap()
        .as_millisecond();
    let now_ms = Arc::new(AtomicI64::new(start));
    let config = ServerConfig {
        probe_spacing: Duration::ZERO,
        time_zone: TimeZone::UTC.into(),
        clock: {
            let now_ms = Arc::clone(&now_ms);
            Clock::from_fn(move || {
                Timestamp::from_millisecond(now_ms.load(Ordering::SeqCst)).unwrap()
            })
        },
        ..self::config()
    };
    let mut h = harness_with(config).await;
    install_router(&h.source, "/ctl/CmnIfCfg", 3_000_000);
    set_search(&h, true).await;
    h.app.sweep_now().await;

    h.app.measure_traffic_now().await;
    now_ms.store(start + 10_000, Ordering::SeqCst);
    h.app.measure_traffic_now().await;
    h.app.flush_history_now().await;

    let rows = h
        .store
        .usage_rows(HistoryResolution::Day, 0, i64::MAX)
        .unwrap();
    let home = rows
        .iter()
        .find(|row| row.scope == Scope::Home)
        .expect("the home row");
    assert_eq!(home.totals.received, 3_000_000);
    assert_eq!(home.totals.sent, 300_000);
    assert_eq!(home.totals.measured_ms, 10_000);
}

#[tokio::test]
async fn only_ever_sends_counter_requests_to_the_router() {
    let mut h = harness().await;
    install_router(&h.source, "/ctl/CmnIfCfg", 1_000);
    set_search(&h, true).await;
    h.app.sweep_now().await;
    h.app.measure_traffic_now().await;
    h.app.measure_traffic_now().await;

    let posts = posts(&h.source);
    assert_eq!(posts.len(), 4, "two counters, two readings");
    assert!(
        posts
            .iter()
            .all(|target| *target == SocketAddrV4::new(ROUTER_IP, 5000))
    );
}

#[tokio::test]
async fn says_the_router_does_not_share_when_it_has_no_upnp() {
    let mut h = harness().await;
    set_search(&h, true).await;
    h.app.sweep_now().await;
    h.app.measure_traffic_now().await;

    let summary = network_json(&h).await;
    assert_eq!(summary["routerSharesTraffic"], false);
    assert_eq!(summary["homeTraffic"], Value::Null);
    assert!(posts(&h.source).is_empty());
}

#[tokio::test]
async fn refuses_a_counter_address_that_points_at_another_device() {
    for control in ["http://192.168.1.77:80/ctl", "http://8.8.8.8/ctl"] {
        let mut h = harness().await;
        install_router(&h.source, control, 1_000);
        set_search(&h, true).await;
        h.app.sweep_now().await;
        h.app.measure_traffic_now().await;

        assert!(posts(&h.source).is_empty(), "{control}");
        assert_eq!(
            network_json(&h).await["routerSharesTraffic"],
            false,
            "{control}"
        );
    }
}

#[tokio::test]
async fn forgets_the_speed_when_search_is_turned_off() {
    let mut h = harness().await;
    install_router(&h.source, "/ctl/CmnIfCfg", 3_000_000);
    set_search(&h, true).await;
    h.app.sweep_now().await;
    h.app.measure_traffic_now().await;
    pause().await;
    h.app.measure_traffic_now().await;
    assert!(network_json(&h).await["homeTraffic"].is_object());

    set_search(&h, false).await;
    let before = posts(&h.source).len();
    h.app.measure_traffic_now().await;

    let summary = network_json(&h).await;
    assert_eq!(summary["homeTraffic"], Value::Null);
    assert_eq!(summary["routerSharesTraffic"], Value::Null);
    assert_eq!(
        posts(&h.source).len(),
        before,
        "nothing is sent while search is off"
    );
}

#[tokio::test]
async fn gives_up_after_three_failed_readings() {
    let mut h = harness().await;
    install_router(&h.source, "/ctl/CmnIfCfg", 1_000);
    set_search(&h, true).await;
    h.app.sweep_now().await;
    h.app.measure_traffic_now().await;
    assert_eq!(network_json(&h).await["routerSharesTraffic"], true);

    // The router stops answering counter requests.
    h.source.set_tcp_responder(|_, _| None);
    for _ in 0..3 {
        h.app.measure_traffic_now().await;
    }
    assert_eq!(network_json(&h).await["routerSharesTraffic"], false);

    let sent = h.source.tcp_sent().len();
    h.app.measure_traffic_now().await;
    assert_eq!(
        h.source.tcp_sent().len(),
        sent,
        "it stops asking until the next search"
    );
}

#[tokio::test]
async fn shows_no_speed_when_the_router_restarts_and_its_counters_drop() {
    let mut h = harness().await;
    let received = Arc::new(AtomicU64::new(900_000));
    let reading = Arc::clone(&received);
    h.source.set_udp_responder(|query| {
        if *query.target.ip() != SSDP_GROUP {
            return Vec::new();
        }
        let answer = "HTTP/1.1 200 OK\r\nLOCATION: http://192.168.1.1:5000/rootDesc.xml\r\n\r\n";
        vec![UdpReply {
            from: SocketAddrV4::new(ROUTER_IP, 1900),
            payload: answer.as_bytes().to_vec(),
        }]
    });
    h.source.set_tcp_responder(move |_, request| {
        let text = String::from_utf8_lossy(request);
        if text.starts_with("GET ") {
            return Some(http_ok(&description("/ctl")));
        }
        if text.contains("#GetTotalBytesReceived") {
            return Some(counter_answer(
                "TotalBytesReceived",
                reading.load(Ordering::SeqCst),
            ));
        }
        Some(counter_answer("TotalBytesSent", 10))
    });
    set_search(&h, true).await;
    h.app.sweep_now().await;
    h.app.measure_traffic_now().await;

    received.store(5_000, Ordering::SeqCst);
    pause().await;
    h.app.measure_traffic_now().await;

    let summary = network_json(&h).await;
    assert_eq!(summary["routerSharesTraffic"], true);
    assert_eq!(summary["homeTraffic"], Value::Null);
}
