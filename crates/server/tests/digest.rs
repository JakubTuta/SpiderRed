//! The weekly summary notification (ADR-026): when it is sent, and when it is not.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use spiderred_core::api::{AdapterKind, Alert, AlertList, HistoryResolution, Settings};
use spiderred_core::fake::FakeNetSource;
use spiderred_core::history::{HistoryBatch, Scope, Totals, UsageRow};
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::RawNetwork;
use spiderred_server::{ApiToken, App, Clock, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
/// The token the test servers accept (ADR-019).
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);
const DAY_MS: i64 = 86_400_000;

/// A Wednesday. The week that began on Monday 30 November is the current one.
const WEDNESDAY: &str = "2026-12-02T10:00:00Z";
/// Monday 7 December, late morning: the first time a summary of 30 November to 6 December is due.
const MONDAY: &str = "2026-12-07T10:00:00Z";

struct Harness {
    app: App,
    store: Arc<Store>,
    /// What time the server thinks it is, in Unix milliseconds.
    time: Arc<AtomicI64>,
}

impl Harness {
    fn set_time(&self, at: &str) {
        self.time.store(ms(at), Ordering::SeqCst);
    }
}

fn ms(text: &str) -> i64 {
    text.parse::<Timestamp>().unwrap().as_millisecond()
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

async fn harness() -> Harness {
    harness_on(Arc::new(Store::open_in_memory().unwrap()), WEDNESDAY).await
}

/// A server on `store`, as of `now`, on a PC in the UTC time zone. Several can share a store,
/// like a service that restarts.
async fn harness_on(store: Arc<Store>, now: &str) -> Harness {
    harness_in(store, now, TimeZone::UTC).await
}

/// The same, on a PC in `zone`.
async fn harness_in(store: Arc<Store>, now: &str, zone: TimeZone) -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(RawNetwork {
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
    }));
    let time = Arc::new(AtomicI64::new(ms(now)));
    let clock_time = Arc::clone(&time);
    let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
    config.time_zone = zone.into();
    config.clock = Clock::from_fn(move || {
        Timestamp::from_millisecond(clock_time.load(Ordering::SeqCst)).unwrap()
    });
    let app = App::new(
        ADDR.parse().unwrap(),
        config,
        Host::in_process(Arc::clone(&source)),
        Arc::clone(&store),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    Harness { app, store, time }
}

/// Seven days from `first_day`, each watched and measured all day, with `bytes` downloaded by
/// this PC in all.
fn week_of_use(first_day: &str, bytes: u64) -> Vec<UsageRow> {
    let start = ms(&format!("{first_day}T00:00:00Z"));
    let mut rows = Vec::new();
    for day in 0..7 {
        for (scope, received) in [(Scope::Watch, 0), (Scope::Pc, bytes / 7)] {
            rows.push(UsageRow {
                resolution: HistoryResolution::Day,
                bucket_ms: start + day * DAY_MS,
                scope,
                totals: Totals {
                    received,
                    sent: 0,
                    measured_ms: u64::try_from(DAY_MS).unwrap(),
                },
            });
        }
    }
    rows
}

/// A busy week 30 November to 6 December, and a quieter one before it.
fn save_two_weeks(h: &Harness) {
    h.store
        .record_history(&HistoryBatch {
            usage: [
                week_of_use("2026-11-23", 3_500_000_000),
                week_of_use("2026-11-30", 7_000_000_000),
            ]
            .concat(),
            ..HistoryBatch::default()
        })
        .unwrap();
}

async fn send(h: &Harness, method: &str, uri: &str, body: Option<&Value>) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));
    let body = match body {
        Some(json) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let response = h
        .app
        .router()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, bytes.to_vec())
}

/// Asks for the alerts, as the desktop app does every few seconds. That also tells the server
/// that someone is there to show them.
async fn alerts(h: &Harness) -> Vec<Alert> {
    let (status, body) = send(h, "GET", "/api/v1/alerts", None).await;
    assert_eq!(status, StatusCode::OK);
    serde_json::from_slice::<AlertList>(&body).unwrap().items
}

async fn turn_digest(h: &Harness, on: bool) -> Settings {
    let (status, body) = send(
        h,
        "PATCH",
        "/api/v1/settings",
        Some(&json!({ "weeklyDigest": on })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    serde_json::from_slice(&body).unwrap()
}

/// A server whose summary is on since Wednesday and whose weeks are saved, now Monday morning.
async fn ready_on_monday() -> Harness {
    let mut h = harness().await;
    save_two_weeks(&h);
    assert!(turn_digest(&h, true).await.weekly_digest);
    h.set_time(MONDAY);
    h.app.poll_now().await;
    h
}

fn monday_start() -> Timestamp {
    "2026-12-07T00:00:00Z".parse().unwrap()
}

#[tokio::test]
async fn sends_the_summary_once_a_week_when_it_is_on() {
    let mut h = ready_on_monday().await;
    assert!(alerts(&h).await.is_empty(), "nothing yet");

    h.app.send_digest_now().await;
    let sent = alerts(&h).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].title, "Your week on the network");
    assert_eq!(
        sent[0].body,
        "This PC used 7.0 GB in the last 7 days, about 100% more than the week before. \
         Open SpiderRed to see more."
    );

    // The desktop app keeps asking, and the server keeps checking, all week.
    h.app.send_digest_now().await;
    h.set_time("2026-12-08T15:00:00Z");
    assert_eq!(alerts(&h).await.len(), 1);
    h.app.send_digest_now().await;
    assert_eq!(alerts(&h).await.len(), 1, "once for this week");
    assert_eq!(h.store.digest_week().unwrap(), Some(monday_start()));

    // The next Monday is a new week.
    save_next_week(&h);
    h.set_time("2026-12-14T09:30:00Z");
    alerts(&h).await;
    h.app.send_digest_now().await;
    assert_eq!(alerts(&h).await.len(), 2, "once for the next week");
}

/// The week 7 to 13 December, with a little more than the week before.
fn save_next_week(h: &Harness) {
    h.store
        .record_history(&HistoryBatch {
            usage: week_of_use("2026-12-07", 7_700_000_000),
            ..HistoryBatch::default()
        })
        .unwrap();
}

#[tokio::test]
async fn says_nothing_while_the_summary_is_off() {
    let mut h = harness().await;
    save_two_weeks(&h);
    h.set_time(MONDAY);
    h.app.poll_now().await;
    assert!(!h.store.settings().unwrap().weekly_digest, "off by default");

    alerts(&h).await;
    h.app.send_digest_now().await;

    assert!(alerts(&h).await.is_empty());
    assert_eq!(
        h.store.digest_week().unwrap(),
        None,
        "the week is not used up"
    );
}

#[tokio::test]
async fn waits_until_the_desktop_app_is_there_to_show_it() {
    let mut h = ready_on_monday().await;

    // Nobody asked for alerts yet: the notification would have nobody to show it.
    h.app.send_digest_now().await;
    assert!(
        h.store.digest_week().unwrap() < Some(monday_start()),
        "the week is not used up"
    );

    assert!(alerts(&h).await.is_empty());
    h.app.send_digest_now().await;
    assert_eq!(alerts(&h).await.len(), 1, "sent as soon as the app asked");
}

#[tokio::test]
async fn waits_for_daytime_on_this_pc() {
    let mut h = ready_on_monday().await;

    for night in [
        "2026-12-07T00:05:00Z",
        "2026-12-07T08:59:00Z",
        "2026-12-07T21:00:00Z",
    ] {
        h.set_time(night);
        alerts(&h).await;
        h.app.send_digest_now().await;
        assert!(alerts(&h).await.is_empty(), "not at {night}");
    }

    h.set_time("2026-12-07T09:00:00Z");
    alerts(&h).await;
    h.app.send_digest_now().await;
    assert_eq!(alerts(&h).await.len(), 1, "from 09:00 on");
}

#[tokio::test]
async fn follows_the_clock_of_this_pc_not_the_one_of_london() {
    // A PC in Central Europe, where 09:00 on Monday 7 December is 08:00 UTC.
    let zone = TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
    let mut h = harness_in(Arc::new(Store::open_in_memory().unwrap()), WEDNESDAY, zone).await;
    save_two_weeks(&h);
    assert!(turn_digest(&h, true).await.weekly_digest);

    h.set_time("2026-12-07T07:30:00Z");
    alerts(&h).await;
    h.app.send_digest_now().await;
    assert!(alerts(&h).await.is_empty(), "08:30 in the morning there");

    h.set_time("2026-12-07T08:00:00Z");
    alerts(&h).await;
    h.app.send_digest_now().await;
    assert_eq!(alerts(&h).await.len(), 1, "09:00 there");
}

#[tokio::test]
async fn skips_a_week_that_was_watched_less_than_a_day() {
    let mut h = harness().await;
    // One hour of watching in the whole week.
    h.store
        .record_history(&HistoryBatch {
            usage: vec![UsageRow {
                resolution: HistoryResolution::Day,
                bucket_ms: ms("2026-12-01T00:00:00Z"),
                scope: Scope::Watch,
                totals: Totals {
                    received: 0,
                    sent: 0,
                    measured_ms: 3_600_000,
                },
            }],
            ..HistoryBatch::default()
        })
        .unwrap();
    turn_digest(&h, true).await;
    h.set_time(MONDAY);
    h.app.poll_now().await;

    alerts(&h).await;
    h.app.send_digest_now().await;

    assert!(alerts(&h).await.is_empty(), "nothing true to say");
    assert_eq!(
        h.store.digest_week().unwrap(),
        Some(monday_start()),
        "but the week is done: it does not try again all week"
    );
}

#[tokio::test]
async fn does_not_say_it_again_after_a_restart() {
    let mut h = ready_on_monday().await;
    alerts(&h).await;
    h.app.send_digest_now().await;
    assert_eq!(alerts(&h).await.len(), 1);
    let store = Arc::clone(&h.store);
    drop(h);

    // The service starts again later the same day. Its list of alerts is empty again.
    let mut again = harness_on(store, "2026-12-07T16:00:00Z").await;
    assert!(again.store.settings().unwrap().weekly_digest, "still on");
    alerts(&again).await;
    again.app.send_digest_now().await;
    assert!(alerts(&again).await.is_empty());
}

#[tokio::test]
async fn starts_with_the_next_week_when_it_is_turned_on() {
    let mut h = harness().await;
    save_two_weeks(&h);
    h.set_time(MONDAY);
    h.app.poll_now().await;

    // Turned on on Monday morning: the notification would come at once. It waits a week.
    turn_digest(&h, true).await;
    assert_eq!(h.store.digest_week().unwrap(), Some(monday_start()));
    alerts(&h).await;
    h.app.send_digest_now().await;
    assert!(alerts(&h).await.is_empty());

    save_next_week(&h);
    h.set_time("2026-12-14T11:00:00Z");
    alerts(&h).await;
    h.app.send_digest_now().await;
    assert_eq!(alerts(&h).await.len(), 1, "next Monday");
}

#[tokio::test]
async fn keeps_the_week_when_it_is_turned_off_and_on_again() {
    let mut h = ready_on_monday().await;
    alerts(&h).await;
    h.app.send_digest_now().await;
    assert_eq!(alerts(&h).await.len(), 1);

    turn_digest(&h, false).await;
    turn_digest(&h, true).await;
    h.set_time("2026-12-09T10:00:00Z");
    alerts(&h).await;
    h.app.send_digest_now().await;
    assert_eq!(alerts(&h).await.len(), 1, "not twice in one week");
}

#[tokio::test]
async fn saves_the_setting_and_refuses_a_wrong_one() {
    let h = harness().await;
    let (_, body) = send(&h, "GET", "/api/v1/settings", None).await;
    let settings: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(settings["weeklyDigest"], false, "off by default");

    assert!(turn_digest(&h, true).await.weekly_digest);
    assert!(h.store.settings().unwrap().weekly_digest, "saved");
    let (_, body) = send(&h, "GET", "/api/v1/settings", None).await;
    let settings: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(settings["weeklyDigest"], true);
    assert_eq!(settings["notifyNewDevices"], true, "the rest is untouched");

    let (status, _) = send(
        &h,
        "PATCH",
        "/api/v1/settings",
        Some(&json!({ "weeklyDigest": "yes" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(h.store.settings().unwrap().weekly_digest, "unchanged");

    assert!(!turn_digest(&h, false).await.weekly_digest);
}
