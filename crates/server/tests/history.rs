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
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use spiderred_core::api::{
    AdapterKind, DevicePresenceList, HistoryRange, HistoryResolution, HistorySize, NamedUsageList,
    Settings, UsageHistory,
};
use spiderred_core::devices::Sighting;
use spiderred_core::etw::dns_client::DnsAnswer;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::history::{NameKind, Scope};
use spiderred_core::host::Host;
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
    config.time_zone = TimeZone::UTC.into();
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

#[tokio::test]
async fn keeps_history_it_could_not_write_and_writes_it_with_the_next_flush() {
    let mut h = harness().await;
    // The first reading only starts the clock.
    h.source
        .set_program_traffic(Some(vec![program("early", "93.184.216.34", 5, 5)]));
    h.app.poll_now().await;

    h.advance(2);
    h.source
        .set_program_traffic(Some(vec![program("chrome", "93.184.216.34", 100, 2_000)]));
    h.app.poll_now().await;
    h.store.refuse_writes(true).unwrap();
    h.app.flush_history_now().await;
    h.store.refuse_writes(false).unwrap();
    assert_eq!(
        usage(&h, HistoryResolution::Minute, Scope::Pc),
        (0, 0, 0),
        "nothing could be written"
    );

    h.advance(2);
    h.source
        .set_program_traffic(Some(vec![program("chrome", "93.184.216.34", 10, 300)]));
    h.app.poll_now().await;
    h.app.flush_history_now().await;

    let (received, sent, measured) = usage(&h, HistoryResolution::Minute, Scope::Pc);
    assert_eq!(
        (received, sent, measured),
        (2_300, 110, 4_000),
        "the minute that failed is written with the next one"
    );
}

#[tokio::test]
async fn drops_the_oldest_unwritten_history_after_an_hour_without_a_database() {
    let mut h = harness().await;
    h.source
        .set_program_traffic(Some(vec![program("early", "93.184.216.34", 0, 0)]));
    h.app.poll_now().await;
    h.store.refuse_writes(true).unwrap();
    // 62 minutes in which nothing can be written, 1,000 bytes in each.
    for _ in 0..62 {
        h.advance(2);
        h.source
            .set_program_traffic(Some(vec![program("chrome", "93.184.216.34", 0, 1_000)]));
        h.app.poll_now().await;
        h.app.flush_history_now().await;
    }
    h.store.refuse_writes(false).unwrap();
    h.app.flush_history_now().await;

    let (received, _, measured) = usage(&h, HistoryResolution::Minute, Scope::Pc);
    assert_eq!(
        (received, measured),
        (60_000, 120_000),
        "the newest 60 batches are kept and the 2 oldest are gone"
    );
}

#[tokio::test]
async fn counts_no_time_when_the_clock_goes_backwards_and_goes_on_after() {
    let mut h = harness().await;
    h.advance(5);
    h.app.poll_now().await;
    h.advance(-3600);
    h.app.poll_now().await;
    h.advance(5);
    h.app.poll_now().await;
    h.app.flush_history_now().await;

    assert_eq!(
        usage(&h, HistoryResolution::Day, Scope::Watch).2,
        10_000,
        "5 seconds before the jump back, nothing for the jump, 5 seconds after it"
    );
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

/// Sends a request with the test token (or none) and returns the status and the raw body.
async fn send(h: &Harness, method: &str, uri: &str, token: bool) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, ADDR);
    if token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));
    }
    let response = h
        .router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, bytes.to_vec())
}

async fn get_body(h: &Harness, uri: &str) -> Vec<u8> {
    let (status, body) = send(h, "GET", uri, true).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    body
}

/// Asks for `uri` and reads the answer as whatever type the `let` names.
macro_rules! get {
    ($harness:expr, $uri:expr) => {
        serde_json::from_slice(&get_body(&$harness, $uri).await).unwrap()
    };
}

/// Records a minute with two programs, one named website and some presence.
async fn record_some_use(h: &mut Harness) {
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
}

#[tokio::test]
async fn answers_usage_with_every_bucket_of_the_range() {
    let mut h = harness().await;
    record_some_use(&mut h).await;

    let hour: UsageHistory = get!(h, "/api/v1/history/usage?range=hour");
    assert_eq!(hour.range, HistoryRange::Hour);
    assert_eq!(hour.resolution, HistoryResolution::Minute);
    assert_eq!(hour.items.len(), 60);
    let received: u64 = hour.items.iter().map(|b| b.this_pc_received_bytes).sum();
    let sent: u64 = hour.items.iter().map(|b| b.this_pc_sent_bytes).sum();
    assert_eq!((received, sent), (12_500, 1_150));
    let measured: u32 = hour.items.iter().map(|b| b.this_pc_measured_seconds).sum();
    assert_eq!(measured, 2);
    assert!(
        hour.items.iter().any(|b| b.watched_seconds == 0),
        "minutes SpiderRed did not run are still listed, as not measured"
    );

    // No range means the last day, by hour.
    let day: UsageHistory = get!(h, "/api/v1/history/usage");
    assert_eq!(day.range, HistoryRange::Day);
    assert_eq!(day.resolution, HistoryResolution::Hour);
    assert_eq!(day.items.len(), 24);
    let week: UsageHistory = get!(h, "/api/v1/history/usage?range=week");
    assert_eq!(week.items.len(), 168);
    let month: UsageHistory = get!(h, "/api/v1/history/usage?range=month");
    assert_eq!(month.items.len(), 30);
    let year: UsageHistory = get!(h, "/api/v1/history/usage?range=year");
    assert_eq!(year.items.len(), 365);
}

#[tokio::test]
async fn answers_the_busiest_programs_and_websites() {
    let mut h = harness().await;
    record_some_use(&mut h).await;

    let programs: NamedUsageList = get!(h, "/api/v1/history/programs?range=day");
    let listed: Vec<(&str, u64, u64)> = programs
        .items
        .iter()
        .map(|item| (item.name.as_str(), item.received_bytes, item.sent_bytes))
        .collect();
    assert_eq!(listed, [("chrome", 12_000, 1_100), ("steam", 500, 50)]);
    assert_eq!(
        (programs.other_received_bytes, programs.other_sent_bytes),
        (0, 0)
    );

    let websites: NamedUsageList = get!(h, "/api/v1/history/websites?range=day");
    let listed: Vec<(&str, u64, u64)> = websites
        .items
        .iter()
        .map(|item| (item.name.as_str(), item.received_bytes, item.sent_bytes))
        .collect();
    assert_eq!(
        listed,
        [("YouTube", 10_000, 1_000)],
        "the website names of one service are counted together"
    );
    assert_eq!(
        websites.items.first().unwrap().includes,
        ["www.youtube.com"]
    );
    assert_eq!(
        (websites.other_received_bytes, websites.other_sent_bytes),
        (2_000, 100),
        "an address with no name is counted as everything else"
    );
}

#[tokio::test]
async fn answers_how_long_each_device_was_online() {
    let mut h = harness().await;
    h.advance(5);
    h.app.poll_now().await;
    h.app.flush_history_now().await;

    let devices: DevicePresenceList = get!(h, "/api/v1/history/devices?range=hour");
    assert_eq!(devices.starts.len(), 60);
    assert_eq!(devices.watched_seconds.len(), 60);
    assert_eq!(devices.watched_seconds.iter().sum::<u32>(), 5);
    let names: Vec<&str> = devices.items.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names.len(), 1, "only the phone: {names:?}");
    let phone = &devices.items[0];
    assert_eq!(phone.online_seconds, 5);
    assert_eq!(phone.buckets.len(), 60);
    assert_eq!(phone.buckets.iter().sum::<u32>(), 5);
}

/// The phone leaves the network: the table has the router only.
fn phone_leaves(h: &Harness) {
    h.source
        .set_neighbors(vec![neighbor("192.168.1.1", ROUTER)]);
}

fn phone_is_back(h: &Harness) {
    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.20", PHONE),
    ]);
}

async fn phone_online_seconds(h: &Harness) -> u32 {
    let devices: DevicePresenceList = get!(h, "/api/v1/history/devices?range=hour");
    devices.items.iter().map(|d| d.online_seconds).sum()
}

#[tokio::test]
async fn counts_a_device_online_only_up_to_its_last_confirmation() {
    let mut h = harness().await;
    h.advance(5);
    h.app.poll_now().await;
    phone_leaves(&h);
    // The phone still shows as online for ten minutes, but nobody has seen it.
    for _ in 0..6 {
        h.advance(5);
        h.app.poll_now().await;
    }
    h.app.flush_history_now().await;

    assert_eq!(phone_online_seconds(&h).await, 5);
}

#[tokio::test]
async fn counts_the_quiet_stretch_when_a_device_answers_again() {
    let mut h = harness().await;
    h.advance(5);
    h.app.poll_now().await;
    phone_leaves(&h);
    for _ in 0..4 {
        h.advance(5);
        h.app.poll_now().await;
    }
    phone_is_back(&h);
    h.advance(5);
    h.app.poll_now().await;
    h.app.flush_history_now().await;

    assert_eq!(phone_online_seconds(&h).await, 30);
}

#[tokio::test]
async fn forgets_old_addresses_of_devices_when_it_cleans_up() {
    let mut h = harness().await;
    let phone = |ips: &[&str]| Sighting {
        mac: PHONE,
        ips: ips.iter().map(|ip| ip.parse().unwrap()).collect(),
        confirmed: true,
        is_this_pc: false,
    };
    // An address from a month ago, and the one the phone has now.
    let month_ago = Timestamp::now() - SignedDuration::from_hours(30 * 24);
    h.store
        .record_sightings(&[phone(&["192.168.1.99"])], month_ago)
        .unwrap();
    h.store
        .record_sightings(&[phone(&["192.168.1.20"])], Timestamp::now())
        .unwrap();

    h.app.maintain_history_now().await;

    let devices = h.store.list_devices().unwrap();
    let ips: Vec<String> = devices
        .iter()
        .find(|device| device.mac == PHONE)
        .unwrap()
        .ips
        .iter()
        .map(|stored| stored.ip.to_string())
        .collect();
    assert_eq!(ips, ["192.168.1.20"]);
}

#[tokio::test]
async fn refuses_a_range_it_does_not_know() {
    let h = harness().await;
    for uri in [
        "/api/v1/history/usage?range=decade",
        "/api/v1/history/programs?range=",
        "/api/v1/history/websites?other=1",
        "/api/v1/history/devices?range=day&range=forever",
    ] {
        let (status, body) = send(&h, "GET", uri, true).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        let problem: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(problem["status"], 400);
    }
}

#[tokio::test]
async fn answers_how_many_bytes_the_saved_data_uses() {
    let mut h = harness().await;
    record_some_use(&mut h).await;

    let size: HistorySize = get!(h, "/api/v1/history/size");

    assert!(size.used_bytes > 0, "an open database is never empty");
    assert_eq!(size.used_bytes, h.store.used_bytes().unwrap());
    let body: Value = serde_json::from_slice(&get_body(&h, "/api/v1/history/size").await).unwrap();
    assert!(body["usedBytes"].is_u64(), "{body}");
}

#[tokio::test]
async fn asks_for_the_token_on_every_history_address() {
    let h = harness().await;
    for (method, uri) in [
        ("GET", "/api/v1/history/usage"),
        ("GET", "/api/v1/history/programs"),
        ("GET", "/api/v1/history/websites"),
        ("GET", "/api/v1/history/devices"),
        ("GET", "/api/v1/history/size"),
        ("DELETE", "/api/v1/history"),
    ] {
        let (status, _) = send(&h, method, uri, false).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
    }
}

#[tokio::test]
async fn deletes_all_history_and_forgets_the_minute_not_written_yet() {
    let mut h = harness().await;
    record_some_use(&mut h).await;
    // One more reading that is still waiting in memory.
    h.advance(3);
    h.app.poll_now().await;

    let (status, body) = send(&h, "DELETE", "/api/v1/history", true).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(body.is_empty());

    h.app.flush_history_now().await;
    let usage: UsageHistory = get!(h, "/api/v1/history/usage?range=hour");
    assert!(
        usage
            .items
            .iter()
            .all(|b| b.watched_seconds == 0 && b.this_pc_received_bytes == 0),
        "nothing comes back after a delete"
    );
    let programs: NamedUsageList = get!(h, "/api/v1/history/programs");
    assert!(programs.items.is_empty());
    assert_eq!(h.store.list_devices().unwrap().len(), 3, "devices stay");
}

#[tokio::test]
async fn does_not_bring_history_back_when_it_is_deleted_while_it_is_being_saved() {
    // The save and the delete run on different threads, so one try may hide the race.
    for round in 0..30 {
        let mut h = harness().await;
        record_some_use(&mut h).await;
        h.advance(3);
        h.app.poll_now().await;
        let router = h.router.clone();
        let delete = async move {
            let request = Request::builder()
                .method("DELETE")
                .uri("/api/v1/history")
                .header(header::HOST, ADDR)
                .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
                .body(Body::empty())
                .unwrap();
            router.oneshot(request).await.unwrap().status()
        };

        let (status, ()) = tokio::join!(delete, h.app.flush_history_now());
        assert_eq!(status, StatusCode::NO_CONTENT);
        h.app.flush_history_now().await;

        let usage: UsageHistory = get!(h, "/api/v1/history/usage?range=hour");
        assert!(
            usage
                .items
                .iter()
                .all(|b| b.watched_seconds == 0 && b.this_pc_received_bytes == 0),
            "history came back after a delete (round {round})"
        );
    }
}

#[tokio::test]
async fn keeps_history_for_a_month_unless_told_otherwise() {
    let h = harness().await;
    let settings: Settings = get!(h, "/api/v1/settings");
    assert_eq!(settings.history_days, 30);

    patch_settings(&h, &json!({ "historyDays": 90 })).await;
    let settings: Settings = get!(h, "/api/v1/settings");
    assert_eq!(settings.history_days, 90);
}

#[tokio::test]
async fn refuses_a_number_of_days_that_is_not_a_choice() {
    let h = harness().await;
    let request = Request::builder()
        .method("PATCH")
        .uri("/api/v1/settings")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "historyDays": 45 }).to_string()))
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let settings: Settings = get!(h, "/api/v1/settings");
    assert_eq!(settings.history_days, 30, "nothing was saved");
}

#[tokio::test]
async fn reads_the_speed_every_two_seconds_unless_told_otherwise() {
    let h = harness().await;
    let settings: Settings = get!(h, "/api/v1/settings");
    assert_eq!(settings.live_interval_secs, 2);

    patch_settings(&h, &json!({ "liveIntervalSecs": 5 })).await;
    let settings: Settings = get!(h, "/api/v1/settings");
    assert_eq!(settings.live_interval_secs, 5);
}

#[tokio::test]
async fn refuses_a_speed_interval_that_is_not_a_choice() {
    let h = harness().await;
    let request = Request::builder()
        .method("PATCH")
        .uri("/api/v1/settings")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "liveIntervalSecs": 3 }).to_string()))
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let settings: Settings = get!(h, "/api/v1/settings");
    assert_eq!(settings.live_interval_secs, 2, "nothing was saved");
}
