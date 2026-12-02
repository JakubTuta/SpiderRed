//! History: what the monitor records and how old history is cleaned up (ADR-022, ADR-023).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::json;
use spiderred_core::api::{AdapterKind, HistoryResolution};
use spiderred_core::etw::dns_client::DnsAnswer;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::history::{NameKind, Scope};
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{
    NeighborState, ProcessLabel, ProgramBytes, RawNeighbor, RawNetwork,
};
use spiderred_server::{ApiToken, App, Clock, HISTORY_MAX_BYTES, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
/// The token the test servers accept (ADR-019).
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);
const ROUTER: MacAddress = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);

/// The history clock starts here and only moves when a test moves it.
const START: &str = "2026-12-02T10:00:00Z";

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
    store: Arc<Store>,
    clock_ms: Arc<AtomicI64>,
}

impl Harness {
    /// Moves the history clock on.
    fn advance(&self, seconds: i64) {
        self.clock_ms.fetch_add(seconds * 1000, Ordering::SeqCst);
    }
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
    harness_with(HISTORY_MAX_BYTES).await
}

async fn harness_with(history_max_bytes: u64) -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.20", PHONE),
    ]);
    let store = Arc::new(Store::open_in_memory().unwrap());
    let clock_ms = Arc::new(AtomicI64::new(
        START.parse::<Timestamp>().unwrap().as_millisecond(),
    ));
    let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
    config.time_zone = TimeZone::UTC;
    config.history_max_bytes = history_max_bytes;
    config.clock = {
        let clock_ms = Arc::clone(&clock_ms);
        Clock::from_fn(move || {
            Timestamp::from_millisecond(clock_ms.load(Ordering::SeqCst)).unwrap()
        })
    };
    let app = App::new(
        ADDR.parse().unwrap(),
        config,
        Arc::clone(&source) as _,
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
        clock_ms,
    }
}

fn at(text: &str) -> i64 {
    text.parse::<Timestamp>().unwrap().as_millisecond()
}

fn program(name: &str, remote: &str, sent: u64, received: u64) -> ProgramBytes {
    ProgramBytes {
        pid: 100,
        process: ProcessLabel::Named(name.to_owned()),
        sent,
        received,
        remote: ip(remote),
    }
}

/// Everything saved at one resolution, over all time.
fn usage(h: &Harness, resolution: HistoryResolution, scope: Scope) -> (u64, u64, u64) {
    h.store
        .usage_rows(resolution, 0, i64::MAX)
        .unwrap()
        .iter()
        .filter(|row| row.scope == scope)
        .fold((0, 0, 0), |(received, sent, measured), row| {
            (
                received + row.totals.received,
                sent + row.totals.sent,
                measured + row.totals.measured_ms,
            )
        })
}

fn names(h: &Harness, kind: NameKind) -> Vec<(String, u64, u64)> {
    h.store
        .top_names(kind, HistoryResolution::Day, 0, i64::MAX, 100)
        .unwrap()
        .into_iter()
        .map(|usage| (usage.name, usage.received_bytes, usage.sent_bytes))
        .collect()
}

#[tokio::test]
async fn records_the_time_it_watched_and_who_was_online() {
    let mut h = harness().await;
    h.advance(5);
    h.app.poll_now().await;
    h.app.flush_history_now().await;

    assert_eq!(usage(&h, HistoryResolution::Minute, Scope::Watch).2, 5_000);
    let phone = h
        .store
        .list_devices()
        .unwrap()
        .into_iter()
        .find(|device| device.mac == PHONE)
        .unwrap();
    let rows = h
        .store
        .presence_rows(HistoryResolution::Day, 0, i64::MAX)
        .unwrap();
    let phone_time: u64 = rows
        .iter()
        .filter(|row| row.device_id == phone.id)
        .map(|row| row.online_ms)
        .sum();
    assert_eq!(phone_time, 5_000);
    assert!(
        rows.len() >= 3,
        "the router, the phone and this PC: {rows:?}"
    );
}

#[tokio::test]
async fn counts_a_long_gap_as_two_polls_only() {
    let mut h = harness().await;
    h.advance(5);
    h.app.poll_now().await;
    // The PC slept for an hour.
    h.advance(3600);
    h.app.poll_now().await;
    h.app.flush_history_now().await;

    assert_eq!(
        usage(&h, HistoryResolution::Day, Scope::Watch).2,
        15_000,
        "5 seconds, then at most two polls of 5 seconds"
    );
}

#[tokio::test]
async fn records_bytes_per_program_and_per_website() {
    let mut h = harness().await;
    // The first reading only starts the clock.
    h.source
        .set_program_traffic(Some(vec![program("early", "93.184.216.34", 5, 5)]));
    h.app.poll_now().await;

    h.advance(2);
    h.source.set_dns_answers(vec![DnsAnswer {
        pid: 100,
        name: "www.youtube.com".to_owned(),
        addresses: vec![ip("142.250.74.46")],
    }]);
    h.source.set_program_traffic(Some(vec![
        program("chrome", "142.250.74.46", 1_000, 10_000),
        program("chrome", "93.184.216.34", 100, 2_000),
        program("steam", "192.168.1.20", 50, 500),
    ]));
    h.app.poll_now().await;
    h.app.flush_history_now().await;

    let (received, sent, measured) = usage(&h, HistoryResolution::Minute, Scope::Pc);
    assert_eq!((received, sent), (12_500, 1_150));
    assert_eq!(measured, 2_000);
    let (internet_received, internet_sent, _) =
        usage(&h, HistoryResolution::Minute, Scope::Internet);
    assert_eq!(
        (internet_received, internet_sent),
        (12_000, 1_100),
        "the phone on the home network is not the internet"
    );

    assert_eq!(
        names(&h, NameKind::Program),
        [
            ("chrome".to_owned(), 12_000, 1_100),
            ("steam".to_owned(), 500, 50)
        ]
    );
    assert_eq!(
        names(&h, NameKind::Website),
        [("www.youtube.com".to_owned(), 10_000, 1_000)],
        "an address nobody looked up has no website"
    );
}

#[tokio::test]
async fn records_nothing_for_traffic_when_it_cannot_be_measured() {
    let mut h = harness().await;
    h.advance(2);
    h.app.poll_now().await;
    h.app.flush_history_now().await;

    assert_eq!(usage(&h, HistoryResolution::Minute, Scope::Pc), (0, 0, 0));
    assert!(names(&h, NameKind::Program).is_empty());
}

#[tokio::test]
async fn writes_nothing_twice() {
    let mut h = harness().await;
    h.advance(5);
    h.app.poll_now().await;
    h.app.flush_history_now().await;
    let once = usage(&h, HistoryResolution::Minute, Scope::Watch);
    h.app.flush_history_now().await;
    h.app.flush_history_now().await;
    assert_eq!(usage(&h, HistoryResolution::Minute, Scope::Watch), once);
}

async fn patch_settings(h: &Harness, body: &serde_json::Value) {
    let request = Request::builder()
        .method("PATCH")
        .uri("/api/v1/settings")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert!(response.status().is_success());
}

#[tokio::test]
async fn deletes_history_that_is_older_than_the_user_keeps_it() {
    let mut h = harness().await;
    h.advance(5);
    h.app.poll_now().await;
    h.app.flush_history_now().await;
    let start = at(START);
    let rows = |resolution| {
        h.store
            .usage_rows(resolution, start - 86_400_000, start + 86_400_000)
            .unwrap()
            .len()
    };
    assert!(rows(HistoryResolution::Minute) > 0);

    // Ten days later with the default month: minute rows (two days) are gone, the rest stays.
    h.advance(10 * 86_400);
    h.app.maintain_history_now().await;
    assert_eq!(rows(HistoryResolution::Minute), 0);
    assert!(rows(HistoryResolution::Hour) > 0);
    assert!(rows(HistoryResolution::Day) > 0);

    // The user keeps a week only: the rest goes at once.
    patch_settings(&h, &json!({ "historyDays": 7 })).await;
    h.app.maintain_history_now().await;
    assert_eq!(rows(HistoryResolution::Hour), 0);
    assert_eq!(rows(HistoryResolution::Day), 0);
    assert_eq!(h.store.list_devices().unwrap().len(), 3, "devices stay");
}

#[tokio::test]
async fn trims_history_when_the_database_is_over_the_size_cap() {
    // A cap the database is always over: all history goes, but never the devices.
    let mut h = harness_with(1).await;
    h.advance(5);
    h.app.poll_now().await;
    h.app.flush_history_now().await;
    assert!(
        !h.store
            .usage_rows(HistoryResolution::Day, 0, i64::MAX)
            .unwrap()
            .is_empty()
    );

    h.app.maintain_history_now().await;
    assert!(
        h.store
            .usage_rows(HistoryResolution::Day, 0, i64::MAX)
            .unwrap()
            .is_empty()
    );
    assert_eq!(h.store.list_devices().unwrap().len(), 3);
}
