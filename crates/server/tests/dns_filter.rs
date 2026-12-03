//! Blocking website names in the DNS sensor (ADR-032): the rules decide, the name server answers
//! "no" without asking anyone, with a fake operating system, a fake name server on loopback and
//! a clock that a test moves by hand.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::StatusCode;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use spiderred_core::api::{AdapterKind, BackendMode};
use spiderred_core::fake::FakeNetSource;
use spiderred_core::lan::dns::{
    QueryType, RecordData, build_query, first_question, parse_header, parse_message,
};
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{NeighborState, RawNeighbor, RawNetwork};
use spiderred_server::{ApiToken, App, Clock, ServerConfig};
use spiderred_store::Store;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

#[path = "support/harness.rs"]
mod harness_support;

use harness_support::{ADDR, TOKEN, get_json, send_empty, send_json};

const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);
const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);
const START: &str = "2026-12-03T10:00:00Z";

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
    }
}

/// A name server on loopback, over UDP and TCP on one port. It answers every lookup with an
/// address and remembers what it was asked.
struct Upstream {
    port: u16,
    received: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl Upstream {
    async fn start() -> Self {
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = udp.local_addr().unwrap().port();
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        let received: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
        let seen = Arc::clone(&received);
        tokio::spawn(async move {
            let mut buffer = vec![0_u8; 4096];
            loop {
                let Ok((length, from)) = udp.recv_from(&mut buffer).await else {
                    continue;
                };
                let query = buffer[..length].to_vec();
                seen.lock().unwrap().push(query.clone());
                let _ = udp.send_to(&answer_for(&query), from).await;
            }
        });
        let seen = Arc::clone(&received);
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = tcp.accept().await else {
                    continue;
                };
                let seen = Arc::clone(&seen);
                tokio::spawn(async move {
                    let mut length = [0_u8; 2];
                    if stream.read_exact(&mut length).await.is_err() {
                        return;
                    }
                    let mut query = vec![0_u8; usize::from(u16::from_be_bytes(length))];
                    if stream.read_exact(&mut query).await.is_err() {
                        return;
                    }
                    seen.lock().unwrap().push(query.clone());
                    let reply = answer_for(&query);
                    let mut frame = u16::try_from(reply.len()).unwrap().to_be_bytes().to_vec();
                    frame.extend_from_slice(&reply);
                    let _ = stream.write_all(&frame).await;
                });
            }
        });
        Self { port, received }
    }

    fn asked(&self) -> usize {
        self.received.lock().unwrap().len()
    }
}

/// The answer a name server gives: one address, 93.184.216.34.
fn answer_for(query: &[u8]) -> Vec<u8> {
    let question = first_question(query).unwrap();
    let mut reply = query[..2].to_vec();
    reply.extend_from_slice(&[0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0]);
    reply.extend_from_slice(question);
    reply.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 93, 184, 216, 34]);
    reply
}

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
    store: Arc<Store>,
    upstream: Upstream,
    now_ms: Arc<AtomicI64>,
}

impl Harness {
    fn move_clock_seconds(&self, seconds: i64) {
        self.now_ms.fetch_add(seconds * 1000, Ordering::SeqCst);
    }

    /// The device ids of this PC and of the phone.
    fn device_ids(&self) -> (i64, i64) {
        let devices = self.store.list_devices().unwrap();
        let find = |mac| {
            devices
                .iter()
                .find(|device| device.mac == mac)
                .unwrap()
                .id
                .0
        };
        (find(PC), find(PHONE))
    }

    fn sensor_port(&self) -> SocketAddr {
        *self.source.dns_listener_addrs().last().unwrap()
    }

    /// Lets the Blocker look at the rules once, so the name server follows them.
    async fn settle(&mut self) {
        self.app.blocking_now().await;
    }
}

async fn harness() -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_neighbors(vec![
        RawNeighbor {
            interface_index: 16,
            ip: ip("192.168.1.20"),
            mac: PHONE,
            state: NeighborState::Reachable,
        },
        RawNeighbor {
            interface_index: 16,
            ip: ip("192.168.1.1"),
            mac: MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]),
            state: NeighborState::Reachable,
        },
    ]);
    let upstream = Upstream::start().await;
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now_ms = Arc::new(AtomicI64::new(
        START.parse::<Timestamp>().unwrap().as_millisecond(),
    ));
    let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
    config.mode = BackendMode::Service;
    config.time_zone = TimeZone::UTC;
    config.dns_upstream_host = Some(Ipv4Addr::LOCALHOST);
    config.dns_upstream_port = upstream.port;
    config.dns_upstream_timeout = Duration::from_millis(300);
    let clock_ms = Arc::clone(&now_ms);
    config.clock = Clock::from_fn(move || {
        Timestamp::from_millisecond(clock_ms.load(Ordering::SeqCst)).unwrap()
    });
    let mut app = App::new(
        ADDR.parse().unwrap(),
        config,
        Arc::clone(&source) as _,
        Arc::clone(&store),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app
        .router()
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    app.poll_now().await;
    let (status, _) = send_json(
        &router,
        "PATCH",
        "/api/v1/settings",
        &json!({ "dnsSensor": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    app.dns_sensor_now().await;
    Harness {
        app,
        router,
        source,
        store,
        upstream,
        now_ms,
    }
}

/// A lookup of type `kind` (1 is an address, 28 an IPv6 address) with "recursion desired".
fn lookup(id: u16, name: &str, kind: u16) -> Vec<u8> {
    let mut packet = build_query(id, name, QueryType::A, false).unwrap();
    packet[2] |= 0x01;
    let at = packet.len() - 4;
    packet[at..at + 2].copy_from_slice(&kind.to_be_bytes());
    packet
}

async fn ask(target: SocketAddr, query: &[u8]) -> Vec<u8> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    socket.send_to(query, target).await.unwrap();
    let mut buffer = vec![0_u8; 4096];
    let (length, _) = timeout(Duration::from_secs(3), socket.recv_from(&mut buffer))
        .await
        .expect("an answer in time")
        .unwrap();
    buffer[..length].to_vec()
}

fn address_of(answer: &[u8]) -> Option<Ipv4Addr> {
    parse_message(answer)?
        .records
        .into_iter()
        .find_map(|record| match record.data {
            RecordData::A(address) => Some(address),
            _ => None,
        })
}

fn websites_rule(names: &[&str], device_id: Option<i64>, action: &str, mode: &str) -> Value {
    json!({
        "subject": { "kind": "websites", "names": names, "deviceId": device_id },
        "action": action,
        "mode": mode,
        "timing": { "kind": "always" },
    })
}

async fn make_rule(h: &Harness, body: &Value) -> i64 {
    let (status, rule) = send_json(&h.router, "POST", "/api/v1/rules", body).await;
    assert_eq!(status, StatusCode::CREATED, "{rule}");
    rule["id"].as_i64().unwrap()
}

async fn block(h: &mut Harness, names: &[&str]) -> i64 {
    let id = make_rule(h, &websites_rule(names, None, "block", "enforce")).await;
    h.settle().await;
    id
}

async fn rule_json(h: &Harness, id: i64) -> Value {
    let (_, list) = get_json(&h.router, "/api/v1/rules").await;
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rule| rule["id"] == id)
        .unwrap()
        .clone()
}

#[tokio::test]
async fn answers_a_blocked_name_at_once_without_asking_the_name_server() {
    let mut h = harness().await;
    block(&mut h, &["ads.example.com"]).await;
    let asked = h.upstream.asked();

    let answer = ask(
        h.sensor_port(),
        &lookup(0x1111, "tracker.ads.example.com", 1),
    )
    .await;

    let header = parse_header(&answer).unwrap();
    assert_eq!(header.id, 0x1111);
    assert!(header.is_response);
    assert_eq!(header.rcode, 0);
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));
    assert_eq!(h.upstream.asked(), asked, "nobody was asked");
}

#[tokio::test]
async fn passes_every_other_name_on_unchanged() {
    let mut h = harness().await;
    block(&mut h, &["ads.example.com"]).await;
    let asked = h.upstream.asked();

    for name in ["www.example.com", "example.com", "notads.example.com"] {
        let answer = ask(h.sensor_port(), &lookup(7, name, 1)).await;
        assert_eq!(
            address_of(&answer),
            Some(Ipv4Addr::new(93, 184, 216, 34)),
            "{name}"
        );
    }
    assert_eq!(h.upstream.asked(), asked + 3);
}

#[tokio::test]
async fn answers_an_ipv6_lookup_with_the_unspecified_address_and_other_types_with_nothing() {
    let mut h = harness().await;
    block(&mut h, &["ads.example.com"]).await;
    let asked = h.upstream.asked();

    let answer = ask(h.sensor_port(), &lookup(1, "ads.example.com", 28)).await;
    assert_eq!(parse_header(&answer).unwrap().rcode, 0);
    assert!(answer.ends_with(&[0; 16]), "the address is ::");
    assert_eq!(answer.get(7), Some(&1), "one answer");

    for kind in [65_u16, 15, 16] {
        let answer = ask(h.sensor_port(), &lookup(2, "ads.example.com", kind)).await;
        assert_eq!(parse_header(&answer).unwrap().rcode, 0, "type {kind}");
        assert_eq!(answer.get(7), Some(&0), "type {kind}: no answer");
    }
    assert_eq!(h.upstream.asked(), asked);
}

#[tokio::test]
async fn blocks_over_tcp_too() {
    let mut h = harness().await;
    block(&mut h, &["ads.example.com"]).await;
    let asked = h.upstream.asked();

    let mut stream = TcpStream::connect(h.sensor_port()).await.unwrap();
    let query = lookup(0x2222, "ads.example.com", 1);
    let mut frame = u16::try_from(query.len()).unwrap().to_be_bytes().to_vec();
    frame.extend_from_slice(&query);
    stream.write_all(&frame).await.unwrap();
    let mut length = [0_u8; 2];
    timeout(Duration::from_secs(3), stream.read_exact(&mut length))
        .await
        .expect("an answer in time")
        .unwrap();
    let mut answer = vec![0_u8; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut answer).await.unwrap();

    assert_eq!(parse_header(&answer).unwrap().id, 0x2222);
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));
    assert_eq!(h.upstream.asked(), asked);
}

#[tokio::test]
async fn blocks_for_one_device_and_lets_the_others_through() {
    let mut h = harness().await;
    let (pc, phone) = h.device_ids();

    // A rule for the phone does not touch a lookup from this PC.
    make_rule(
        &h,
        &websites_rule(&["video.example"], Some(phone), "block", "enforce"),
    )
    .await;
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(1, "video.example", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::new(93, 184, 216, 34)));

    // A rule for this PC does.
    make_rule(
        &h,
        &websites_rule(&["video.example"], Some(pc), "block", "enforce"),
    )
    .await;
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(2, "video.example", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));
}

#[tokio::test]
async fn lets_an_allow_rule_free_a_name_below_a_blocked_one() {
    let mut h = harness().await;
    block(&mut h, &["example.com"]).await;
    make_rule(
        &h,
        &websites_rule(&["shop.example.com"], None, "allow", "enforce"),
    )
    .await;
    h.settle().await;

    let blocked = ask(h.sensor_port(), &lookup(1, "www.example.com", 1)).await;
    assert_eq!(address_of(&blocked), Some(Ipv4Addr::UNSPECIFIED));
    let freed = ask(h.sensor_port(), &lookup(2, "www.shop.example.com", 1)).await;
    assert_eq!(address_of(&freed), Some(Ipv4Addr::new(93, 184, 216, 34)));
}

#[tokio::test]
async fn only_counts_what_a_watched_rule_would_have_blocked() {
    let mut h = harness().await;
    let id = make_rule(
        &h,
        &websites_rule(&["ads.example.com"], None, "block", "watchOnly"),
    )
    .await;
    h.settle().await;

    for index in 0..3 {
        let answer = ask(h.sensor_port(), &lookup(index, "ads.example.com", 1)).await;
        assert_eq!(
            address_of(&answer),
            Some(Ipv4Addr::new(93, 184, 216, 34)),
            "a watched rule blocks nothing"
        );
    }
    h.move_clock_seconds(61);
    h.settle().await;

    let rule = rule_json(&h, id).await;
    assert_eq!(rule["wouldBlockLookups"], 3);
    assert_eq!(rule["blockedLookups"], 0);
}

#[tokio::test]
async fn counts_what_a_blocking_rule_blocked_once_a_minute() {
    let mut h = harness().await;
    let id = block(&mut h, &["ads.example.com"]).await;
    for index in 0..4 {
        ask(h.sensor_port(), &lookup(index, "ads.example.com", 1)).await;
    }

    h.settle().await;
    assert_eq!(
        rule_json(&h, id).await["blockedLookups"],
        0,
        "not written yet"
    );
    h.move_clock_seconds(61);
    h.settle().await;
    let rule = rule_json(&h, id).await;
    assert_eq!(rule["blockedLookups"], 4);
    assert_eq!(rule["wouldBlockLookups"], 0);

    // The next minute adds to it and does not count the same lookups twice.
    ask(h.sensor_port(), &lookup(9, "ads.example.com", 1)).await;
    h.move_clock_seconds(61);
    h.settle().await;
    assert_eq!(rule_json(&h, id).await["blockedLookups"], 5);
}

#[tokio::test]
async fn still_counts_a_blocked_lookup_as_a_lookup_of_the_device() {
    let mut h = harness().await;
    block(&mut h, &["ads.example.com"]).await;
    let (_, before) = get_json(&h.router, "/api/v1/lookups").await;
    assert_eq!(before["lookupsLastHour"], 0);

    ask(h.sensor_port(), &lookup(1, "ads.example.com", 1)).await;
    h.app.dns_sensor_now().await;
    let (_, after) = get_json(&h.router, "/api/v1/lookups").await;
    assert_eq!(after["lookupsLastHour"], 1);
}

#[tokio::test]
async fn stops_blocking_while_blocking_is_paused_and_starts_again_after() {
    let mut h = harness().await;
    block(&mut h, &["ads.example.com"]).await;

    let (status, _) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "oneHour" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(1, "ads.example.com", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::new(93, 184, 216, 34)));

    let (status, _) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "resume" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(2, "ads.example.com", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));
}

#[tokio::test]
async fn stops_blocking_when_the_rule_is_switched_off_or_removed() {
    let mut h = harness().await;
    let id = block(&mut h, &["ads.example.com"]).await;

    let (status, _) = send_json(
        &h.router,
        "PATCH",
        &format!("/api/v1/rules/{id}"),
        &json!({ "enabled": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(1, "ads.example.com", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::new(93, 184, 216, 34)));

    let (status, _) = send_json(
        &h.router,
        "PATCH",
        &format!("/api/v1/rules/{id}"),
        &json!({ "enabled": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(2, "ads.example.com", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));

    let (status, _) = send_empty(&h.router, "DELETE", &format!("/api/v1/rules/{id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(3, "ads.example.com", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::new(93, 184, 216, 34)));
}

#[tokio::test]
async fn stops_blocking_when_a_timed_rule_runs_out() {
    let mut h = harness().await;
    let until = "2026-12-03T10:30:00Z";
    let mut body = websites_rule(&["ads.example.com"], None, "block", "enforce");
    body["timing"] = json!({ "kind": "until", "until": until });
    make_rule(&h, &body).await;
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(1, "ads.example.com", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));

    h.move_clock_seconds(31 * 60);
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(2, "ads.example.com", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::new(93, 184, 216, 34)));
}

#[tokio::test]
async fn follows_a_rule_that_an_undo_takes_back() {
    let mut h = harness().await;
    block(&mut h, &["ads.example.com"]).await;
    let (_, changes) = get_json(&h.router, "/api/v1/changes").await;
    let change = changes["items"][0]["id"].as_i64().unwrap();

    let (status, _) =
        send_empty(&h.router, "POST", &format!("/api/v1/changes/{change}/undo")).await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(1, "ads.example.com", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::new(93, 184, 216, 34)));
}

#[tokio::test]
async fn never_blocks_a_name_that_windows_and_spiderred_need() {
    let mut h = harness().await;
    let (status, problem) = send_json(
        &h.router,
        "POST",
        "/api/v1/rules",
        &websites_rule(&["github.com"], None, "block", "enforce"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    h.settle().await;
    let answer = ask(h.sensor_port(), &lookup(1, "github.com", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::new(93, 184, 216, 34)));
}
