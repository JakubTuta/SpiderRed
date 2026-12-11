//! Tests of the settings API and of "Search my network", driven with a fake operating system.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spiderred_core::api::AdapterKind;
use spiderred_core::api::UpdateSettingsRequest;
use spiderred_core::etw::dns_client::DnsAnswer;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{
    AdapterCounters, EchoProbe, LanProbe, NetReader, NetSourceError, ProgramFile, RawConnection,
    RawNeighbor, RawNetwork, TcpLimits, TrafficReading, UdpQuery, UdpReply,
};
use spiderred_server::{ApiToken, App, ServerConfig};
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
const TV: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e]);
const SPEAKER: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5f]);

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

/// A config without the pause between probes, so sweeps finish quickly.
fn fast_config() -> ServerConfig {
    ServerConfig {
        probe_spacing: Duration::ZERO,
        ..config()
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
}

async fn harness_with(store: Arc<Store>) -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_arp_replies(HashMap::from([
        (Ipv4Addr::new(192, 168, 1, 30), TV),
        (Ipv4Addr::new(192, 168, 1, 31), SPEAKER),
    ]));
    let app = App::new(
        ADDR.parse().unwrap(),
        fast_config(),
        Host::in_process(Arc::clone(&source)),
        store,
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

async fn harness() -> Harness {
    harness_with(search_off_store()).await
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

async fn set_search(router: &Router, enabled: bool) {
    let response = send(
        router,
        patch_json("/api/v1/settings", &json!({ "discoveryEnabled": enabled })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

fn device_names(devices: &Value) -> Vec<String> {
    devices["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn returns_search_on_when_never_changed() {
    let h = harness_with(Arc::new(Store::open_in_memory().unwrap())).await;
    let (status, body) = get_json(&h.router, "/api/v1/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "discoveryEnabled": true,
            "notifyNewDevices": true,
            "historyDays": 30,
            "weeklyDigest": false,
            "dnsSensor": false,
            "checkUpdates": true,
            "qualityCheck": true,
            "liveIntervalSecs": 2
        })
    );
}

#[tokio::test]
async fn finds_the_devices_of_a_new_install_without_being_asked() {
    let mut h = harness_with(Arc::new(Store::open_in_memory().unwrap())).await;

    h.app.sweep_now().await;

    let (_, devices) = get_json(&h.router, "/api/v1/devices").await;
    assert_eq!(devices["items"].as_array().unwrap().len(), 3);
    assert!(!h.source.probed().is_empty());
}

#[tokio::test]
async fn saves_settings_when_patched() {
    let h = harness().await;

    let response = send(
        &h.router,
        patch_json("/api/v1/settings", &json!({ "discoveryEnabled": true })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json_of(response).await,
        json!({
            "discoveryEnabled": true,
            "notifyNewDevices": true,
            "historyDays": 30,
            "weeklyDigest": false,
            "dnsSensor": false,
            "checkUpdates": true,
            "qualityCheck": true,
            "liveIntervalSecs": 2
        })
    );
    let (_, body) = get_json(&h.router, "/api/v1/settings").await;
    assert_eq!(body["discoveryEnabled"], true);

    let response = send(&h.router, patch_json("/api/v1/settings", &json!({}))).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json_of(response).await["discoveryEnabled"],
        true,
        "an empty patch changes nothing"
    );

    set_search(&h.router, false).await;
    let (_, body) = get_json(&h.router, "/api/v1/settings").await;
    assert_eq!(body["discoveryEnabled"], false);
}

#[tokio::test]
async fn keeps_search_on_when_the_server_starts_again() {
    let store = search_off_store();
    let first = harness_with(Arc::clone(&store)).await;
    set_search(&first.router, true).await;
    drop(first);

    let second = harness_with(store).await;
    let (_, body) = get_json(&second.router, "/api/v1/settings").await;
    assert_eq!(body["discoveryEnabled"], true);
}

#[tokio::test]
async fn rejects_settings_patch_when_fields_are_unknown_or_wrong_type() {
    let h = harness().await;
    for bad in [
        json!({ "discoveryEnabled": "yes" }),
        json!({ "discoveryEnabled": null, "other": 1 }),
        json!({ "mac": "aa:bb:cc:dd:ee:ff" }),
    ] {
        let response = send(&h.router, patch_json("/api/v1/settings", &bad)).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
    }
    let (_, body) = get_json(&h.router, "/api/v1/settings").await;
    assert_eq!(body["discoveryEnabled"], false, "nothing was saved");
}

#[tokio::test]
async fn sends_no_probes_when_search_is_off() {
    let mut h = harness().await;
    h.app.sweep_now().await;
    assert!(h.source.probed().is_empty());
    let (_, network) = get_json(&h.router, "/api/v1/network").await;
    assert_eq!(network["searching"], false);
    assert_eq!(network["lastSearchAt"], Value::Null);
}

#[tokio::test]
async fn lists_answering_devices_as_online_when_sweep_runs() {
    let mut h = harness().await;
    let (_, before) = get_json(&h.router, "/api/v1/devices").await;
    assert_eq!(device_names(&before), ["This PC"]);

    set_search(&h.router, true).await;
    h.app.sweep_now().await;

    let (_, after) = get_json(&h.router, "/api/v1/devices").await;
    let items = after["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "this PC and the two answering devices");
    for device in &items[1..] {
        assert_eq!(device["online"], true, "{device}");
    }
    let addresses: Vec<&str> = items[1..]
        .iter()
        .map(|d| d["ips"][0].as_str().unwrap())
        .collect();
    assert_eq!(addresses, ["192.168.1.30", "192.168.1.31"]);

    // They are not in the neighbor table, yet they stay online on the next poll.
    h.app.poll_now().await;
    let (_, again) = get_json(&h.router, "/api/v1/devices").await;
    assert_eq!(again["items"][1]["online"], true);
    let (_, network) = get_json(&h.router, "/api/v1/network").await;
    assert_eq!(network["onlineDeviceCount"], 3);
}

#[tokio::test]
async fn probes_only_own_subnet_and_skips_this_pc_when_sweeping() {
    let mut h = harness().await;
    set_search(&h.router, true).await;
    h.app.sweep_now().await;

    let probed = h.source.probed();
    assert_eq!(
        probed.len(),
        254,
        "253 hosts besides this PC, and the router once more to tell which network this is"
    );
    assert!(!probed.contains(&Ipv4Addr::new(192, 168, 1, 57)));
    assert!(
        probed.iter().all(|ip| ip.octets()[..3] == [192, 168, 1]
            && ip.octets()[3] != 0
            && ip.octets()[3] != 255),
        "only host addresses of 192.168.1.0/24"
    );
}

#[tokio::test]
async fn sends_no_probes_when_the_network_is_not_private() {
    let mut h = harness().await;
    let mut public = network();
    public.local_ips = vec![IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))];
    h.source.set_network(Some(public));
    set_search(&h.router, true).await;
    h.app.sweep_now().await;
    assert!(h.source.probed().is_empty());
}

#[tokio::test]
async fn reports_last_search_time_when_sweep_ends() {
    let mut h = harness().await;
    set_search(&h.router, true).await;
    h.app.sweep_now().await;

    let (_, network) = get_json(&h.router, "/api/v1/network").await;
    assert_eq!(network["searching"], false);
    let finished = network["lastSearchAt"].as_str().expect("a search time");
    assert!(finished.ends_with('Z'), "RFC 3339 in UTC: {finished}");
}

#[tokio::test]
async fn announces_found_devices_with_change_events() {
    let mut h = harness().await;
    set_search(&h.router, true).await;
    let response = send(
        &h.router,
        request("GET", "/api/v1/events")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let mut body = response.into_body();

    h.app.sweep_now().await;

    let mut text = String::new();
    while !(text.contains("devices.changed") && text.contains("network.changed")) {
        let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .expect("events within 2 seconds")
            .expect("stream still open")
            .expect("readable frame");
        if let Ok(data) = frame.into_data() {
            text.push_str(&String::from_utf8_lossy(&data));
        }
    }
}

/// A source whose probes take a moment, so the test can see how many run at once.
struct SlowProbes {
    inner: FakeNetSource,
    running: AtomicUsize,
    most_at_once: AtomicUsize,
}

impl NetReader for SlowProbes {
    fn network(&self) -> Result<Option<RawNetwork>, NetSourceError> {
        self.inner.network()
    }

    fn neighbors(&self) -> Result<Vec<RawNeighbor>, NetSourceError> {
        self.inner.neighbors()
    }

    fn connections(&self) -> Result<Vec<RawConnection>, NetSourceError> {
        self.inner.connections()
    }

    fn program_traffic(&self) -> Result<TrafficReading, NetSourceError> {
        self.inner.program_traffic()
    }

    fn dns_answers(&self) -> Result<Vec<DnsAnswer>, NetSourceError> {
        self.inner.dns_answers()
    }

    fn program_files(&self) -> Result<Vec<ProgramFile>, NetSourceError> {
        self.inner.program_files()
    }

    fn adapter_counters(&self) -> Result<Option<AdapterCounters>, NetSourceError> {
        self.inner.adapter_counters()
    }
}

impl EchoProbe for SlowProbes {
    fn echo(
        &self,
        target: Ipv4Addr,
        timeout: Duration,
    ) -> Result<Option<Duration>, NetSourceError> {
        self.inner.echo(target, timeout)
    }
}

impl LanProbe for SlowProbes {
    fn arp_probe(&self, target: Ipv4Addr) -> Result<Option<MacAddress>, NetSourceError> {
        let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_at_once.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(15));
        self.running.fetch_sub(1, Ordering::SeqCst);
        self.inner.arp_probe(target)
    }

    fn udp_exchange(&self, query: &UdpQuery) -> Result<Vec<UdpReply>, NetSourceError> {
        self.inner.udp_exchange(query)
    }

    fn tcp_exchange(
        &self,
        target: SocketAddrV4,
        request: &[u8],
        limits: TcpLimits,
    ) -> Result<Vec<u8>, NetSourceError> {
        self.inner.tcp_exchange(target, request, limits)
    }
}

#[tokio::test]
async fn never_has_more_than_eight_probes_in_flight_when_sweeping() {
    let inner = FakeNetSource::new();
    inner.set_network(Some(network()));
    let source = Arc::new(SlowProbes {
        inner,
        running: AtomicUsize::new(0),
        most_at_once: AtomicUsize::new(0),
    });
    let mut app = App::new(
        ADDR.parse().unwrap(),
        fast_config(),
        Host::in_process(Arc::clone(&source)),
        search_off_store(),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app.router();
    set_search(&router, true).await;

    app.sweep_now().await;

    let most = source.most_at_once.load(Ordering::SeqCst);
    assert!(most <= 8, "{most} probes ran at once");
    assert!(most > 1, "probes should overlap, only {most} at once");
    assert_eq!(
        source.inner.probed().len(),
        254,
        "253 hosts, and the router once more to tell which network this is"
    );
}

#[tokio::test]
async fn background_search_finds_devices_when_switched_on() {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_arp_replies(HashMap::from([(Ipv4Addr::new(192, 168, 1, 30), TV)]));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let config = ServerConfig {
        network_interval: Duration::from_millis(50),
        ..fast_config()
    };
    let app = App::new(
        addr,
        config,
        Host::in_process(Arc::clone(&source)),
        search_off_store(),
        shutdown.clone(),
    )
    .await
    .unwrap();
    let router = app.router();
    let server = tokio::spawn(app.serve(listener));

    let host = addr.to_string();
    let patch = Request::builder()
        .method("PATCH")
        .uri("/api/v1/settings")
        .header(header::HOST, &host)
        .header(header::AUTHORIZATION, bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "discoveryEnabled": true }).to_string()))
        .unwrap();
    assert_eq!(send(&router, patch).await.status(), StatusCode::OK);

    let mut names = Vec::new();
    for _ in 0..60 {
        let get = Request::builder()
            .uri("/api/v1/devices")
            .header(header::HOST, &host)
            .header(header::AUTHORIZATION, bearer())
            .body(Body::empty())
            .unwrap();
        let response = send(&router, get).await;
        names = device_names(&json_of(response).await);
        if names.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        names.len(),
        2,
        "this PC and the device that answered: {names:?}"
    );

    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("server stops")
        .unwrap()
        .unwrap();
}

const HOME_ROUTER: MacAddress = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
const OTHER_ROUTER: MacAddress = MacAddress::new([0x10, 0x20, 0x30, 0x40, 0x50, 0x60]);

fn router_answers_with(source: &FakeNetSource, router: MacAddress) {
    source.set_arp_replies(HashMap::from([
        (Ipv4Addr::new(192, 168, 1, 1), router),
        (Ipv4Addr::new(192, 168, 1, 30), TV),
    ]));
}

fn accept_network_request() -> Request<Body> {
    request("POST", "/api/v1/network/home")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn does_not_search_a_network_other_than_the_home_network_until_told_to() {
    let store = search_off_store();
    store
        .set_home_gateway(HOME_ROUTER, jiff::Timestamp::now())
        .unwrap();
    let mut harness = harness_with(store).await;
    router_answers_with(&harness.source, OTHER_ROUTER);
    set_search(&harness.router, true).await;

    harness.app.sweep_now().await;

    let (_, network) = get_json(&harness.router, "/api/v1/network").await;
    assert_eq!(network["otherNetwork"], true);
    assert_eq!(network["lastSearchAt"], Value::Null);
    let (_, devices) = get_json(&harness.router, "/api/v1/devices").await;
    assert!(
        !device_names(&devices)
            .iter()
            .any(|name| name.contains("1.30")),
        "nobody was found: {devices}"
    );

    let response = send(&harness.router, accept_network_request()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_of(response).await["otherNetwork"], false);

    harness.app.sweep_now().await;

    let (_, network) = get_json(&harness.router, "/api/v1/network").await;
    assert_eq!(network["otherNetwork"], false);
    assert_ne!(network["lastSearchAt"], Value::Null, "the search ran");
    assert!(
        harness
            .source
            .probed()
            .contains(&Ipv4Addr::new(192, 168, 1, 30))
    );
}

#[tokio::test]
async fn makes_the_first_network_the_home_network_without_asking() {
    let store = search_off_store();
    let mut harness = harness_with(Arc::clone(&store)).await;
    router_answers_with(&harness.source, HOME_ROUTER);
    set_search(&harness.router, true).await;

    harness.app.sweep_now().await;

    assert_eq!(store.home_gateway().unwrap(), Some(HOME_ROUTER));
    let (_, network) = get_json(&harness.router, "/api/v1/network").await;
    assert_eq!(network["otherNetwork"], false);
    assert_ne!(network["lastSearchAt"], Value::Null);
}

#[tokio::test]
async fn refuses_to_make_a_network_home_when_the_router_does_not_answer() {
    let harness = harness().await;
    harness.source.set_arp_replies(HashMap::new());

    let response = send(&harness.router, accept_network_request()).await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json_of(response).await["type"],
        "urn:spiderred:problem:network-unknown"
    );
}

#[tokio::test]
async fn stops_saying_the_network_is_another_one_when_this_pc_moves_to_a_new_network() {
    let store = search_off_store();
    store
        .set_home_gateway(HOME_ROUTER, jiff::Timestamp::now())
        .unwrap();
    let mut harness = harness_with(store).await;
    router_answers_with(&harness.source, OTHER_ROUTER);
    set_search(&harness.router, true).await;
    harness.app.sweep_now().await;
    let (_, network) = get_json(&harness.router, "/api/v1/network").await;
    assert_eq!(network["otherNetwork"], true);

    let mut moved = network_for_move();
    moved.gateways = vec!["10.0.0.1".parse().unwrap()];
    harness.source.set_network(Some(moved));
    harness.app.poll_now().await;

    let (_, network) = get_json(&harness.router, "/api/v1/network").await;
    assert_eq!(
        network["otherNetwork"], false,
        "the old answer is about the network this PC left"
    );
}

fn network_for_move() -> RawNetwork {
    network()
}
