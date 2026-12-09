//! `GET /api/v1/insights`: the week report and what is worth a look (ADR-026).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::IpAddr;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use spiderred_core::api::UpdateSettingsRequest;
use spiderred_core::api::{AdapterKind, InsightKind, InsightReport, WeekComparison};
use spiderred_core::fake::FakeNetSource;
use spiderred_core::history::{HistoryBatch, NameKind, NameRow, Scope, Totals, UsageRow};
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::RawNetwork;
use spiderred_core::program_files::ProgramFileRow;
use spiderred_server::{ApiToken, App, Clock, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
/// The token the test servers accept (ADR-019).
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);

/// Wednesday. This week is 25 to 31 November, the week before 18 to 24 November.
const NOW: &str = "2026-12-02T10:00:00Z";
const DAY_MS: i64 = 86_400_000;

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
    router: Router,
    store: Arc<Store>,
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn at(text: &str) -> i64 {
    text.parse::<Timestamp>().unwrap().as_millisecond()
}

async fn harness() -> Harness {
    harness_with(search_off_store()).await
}

async fn harness_with(store: Arc<Store>) -> Harness {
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
    let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
    config.time_zone = TimeZone::UTC.into();
    config.clock = Clock::from_fn(|| NOW.parse().unwrap());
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
    Harness { router, store }
}

/// Seven days from `first_day` of a full day of watching and measuring, with `bytes` in all
/// downloaded by this PC.
fn week_of_use(first_day: &str, bytes: u64) -> Vec<UsageRow> {
    let start = at(&format!("{first_day}T00:00:00Z"));
    let mut rows = Vec::new();
    for day in 0..7 {
        for (scope, received) in [(Scope::Watch, 0), (Scope::Pc, bytes / 7)] {
            rows.push(UsageRow {
                resolution: spiderred_core::api::HistoryResolution::Day,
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

fn name_row(kind: NameKind, name: &str, day: &str, received: u64) -> NameRow {
    NameRow {
        resolution: spiderred_core::api::HistoryResolution::Day,
        bucket_ms: at(&format!("{day}T00:00:00Z")),
        kind,
        name: name.to_owned(),
        received,
        sent: 0,
    }
}

fn save(h: &Harness, batch: &HistoryBatch) {
    h.store.record_history(batch).unwrap();
}

async fn send(
    h: &Harness,
    method: &str,
    uri: &str,
    token: bool,
    body: Option<&Value>,
) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, ADDR);
    if token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));
    }
    let body = match body {
        Some(json) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let response = h
        .router
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, bytes.to_vec())
}

async fn insights(h: &Harness) -> InsightReport {
    let (status, body) = send(h, "GET", "/api/v1/insights", true, None).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    serde_json::from_slice(&body).unwrap()
}

fn kinds(report: &InsightReport) -> Vec<InsightKind> {
    report.items.iter().map(|item| item.kind).collect()
}

#[tokio::test]
async fn gives_only_tips_before_anything_was_watched() {
    let h = harness().await;
    let report = insights(&h).await;

    assert_eq!(report.week.this_week.watched_seconds, 0);
    assert_eq!(report.week.comparison, WeekComparison::TooLittleMeasured);
    assert_eq!(report.week.new_device_count, 0);
    assert_eq!(
        kinds(&report),
        [InsightKind::PerProgramUnavailable, InsightKind::SearchOff],
        "no news yet: traffic per program is not measured and search is off"
    );
}

#[tokio::test]
async fn does_not_tell_a_new_install_to_switch_search_on() {
    let h = harness_with(Arc::new(Store::open_in_memory().unwrap())).await;

    let report = insights(&h).await;

    assert_eq!(kinds(&report), [InsightKind::PerProgramUnavailable]);
}

#[tokio::test]
async fn adds_up_the_week_and_compares_it_with_the_week_before() {
    let h = harness().await;
    save(
        &h,
        &HistoryBatch {
            usage: [
                week_of_use("2026-11-18", 7_000_000_000),
                week_of_use("2026-11-25", 14_000_000_000),
            ]
            .concat(),
            ..HistoryBatch::default()
        },
    );
    let report = insights(&h).await;

    assert_eq!(report.week.this_week.watched_seconds, 7 * 86_400);
    assert_eq!(report.week.this_week.this_pc.received_bytes, 14_000_000_000);
    assert_eq!(
        report
            .week
            .week_before
            .map(|before| before.this_pc.received_bytes),
        Some(7_000_000_000)
    );
    assert_eq!(
        report.week.comparison,
        WeekComparison::Compared { percent: 100 }
    );
    assert_eq!(report.week.from.to_string(), "2026-11-25T00:00:00Z");
    assert_eq!(report.week.to.to_string(), "2026-12-02T00:00:00Z");
    assert!(
        kinds(&report).contains(&InsightKind::MoreDataThanUsual),
        "{:?}",
        report.items
    );
}

#[tokio::test]
async fn does_not_count_today_in_the_week() {
    let h = harness().await;
    save(
        &h,
        &HistoryBatch {
            usage: week_of_use("2026-11-26", 7_000_000_000),
            ..HistoryBatch::default()
        },
    );
    let report = insights(&h).await;
    // Nov 26 to Dec 2: the last day is today and is left out.
    assert_eq!(report.week.this_week.watched_seconds, 6 * 86_400);
}

#[tokio::test]
async fn says_the_week_before_is_not_kept_when_history_is_kept_for_a_week() {
    let h = harness().await;
    save(
        &h,
        &HistoryBatch {
            usage: [
                week_of_use("2026-11-18", 7_000_000_000),
                week_of_use("2026-11-25", 14_000_000_000),
            ]
            .concat(),
            ..HistoryBatch::default()
        },
    );
    let (status, _) = send(
        &h,
        "PATCH",
        "/api/v1/settings",
        true,
        Some(&json!({ "historyDays": 7 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let report = insights(&h).await;
    assert_eq!(report.week.comparison, WeekComparison::NotKept);
    assert_eq!(report.week.week_before, None);
}

#[tokio::test]
async fn names_the_busiest_programs_and_groups_the_websites_of_one_service() {
    let h = harness().await;
    save(
        &h,
        &HistoryBatch {
            usage: week_of_use("2026-11-25", 10_000_000_000),
            names: vec![
                name_row(NameKind::Program, "msedge", "2026-11-26", 7_000_000_000),
                name_row(NameKind::Program, "hellotool", "2026-11-27", 1_000_000_000),
                name_row(
                    NameKind::Website,
                    "rr3---sn-abc.googlevideo.com",
                    "2026-11-26",
                    4_000_000_000,
                ),
                name_row(
                    NameKind::Website,
                    "www.youtube.com",
                    "2026-11-27",
                    500_000_000,
                ),
                name_row(NameKind::Website, "example.org", "2026-11-28", 900_000_000),
            ],
            program_files: vec![ProgramFileRow {
                program: "hellotool".to_owned(),
                description: Some("Hello Greeter".to_owned()),
                company: Some("Example Ltd".to_owned()),
                mixed: false,
            }],
            ..HistoryBatch::default()
        },
    );
    let report = insights(&h).await;

    let programs: Vec<(&str, Option<&str>)> = report
        .week
        .top_programs
        .iter()
        .map(|item| {
            (
                item.name.as_str(),
                item.about.as_ref().map(|about| about.title.as_str()),
            )
        })
        .collect();
    assert_eq!(
        programs,
        [
            ("msedge", Some("Microsoft Edge")),
            ("hellotool", Some("Hello Greeter"))
        ]
    );
    let websites: Vec<&str> = report
        .week
        .top_websites
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(websites, ["YouTube", "example.org"]);
    let youtube = report.week.top_websites.first().unwrap();
    assert_eq!(youtube.received_bytes, 4_500_000_000);
    assert_eq!(
        youtube.includes,
        ["rr3---sn-abc.googlevideo.com", "www.youtube.com"]
    );

    let one = report
        .items
        .iter()
        .find(|item| item.kind == InsightKind::OneProgramUsedMost)
        .expect("msedge used 70% of the week");
    assert_eq!(one.title, "Microsoft Edge used most of your data");
}

#[tokio::test]
async fn adds_up_the_updates_of_the_week() {
    let h = harness().await;
    save(
        &h,
        &HistoryBatch {
            usage: week_of_use("2026-11-25", 20_000_000_000),
            names: vec![
                name_row(
                    NameKind::Program,
                    "usocoreworker",
                    "2026-11-26",
                    1_200_000_000,
                ),
                name_row(
                    NameKind::Program,
                    "microsoftedgeupdate",
                    "2026-11-27",
                    900_000_000,
                ),
                name_row(NameKind::Program, "chrome", "2026-11-27", 5_000_000_000),
            ],
            ..HistoryBatch::default()
        },
    );
    let report = insights(&h).await;
    let updates = report
        .items
        .iter()
        .find(|item| item.kind == InsightKind::UpdatesUsedALot)
        .expect("2.1 GB of updates");
    assert!(
        updates.body.contains("2.1 GB of updates"),
        "{}",
        updates.body
    );
}

#[tokio::test]
async fn ignores_history_older_than_the_two_weeks() {
    let h = harness().await;
    save(
        &h,
        &HistoryBatch {
            usage: week_of_use("2026-11-04", 70_000_000_000),
            names: vec![name_row(
                NameKind::Program,
                "chrome",
                "2026-11-05",
                50_000_000_000,
            )],
            ..HistoryBatch::default()
        },
    );
    let report = insights(&h).await;
    assert_eq!(report.week.this_week.watched_seconds, 0);
    assert_eq!(
        report.week.week_before.map(|before| before.watched_seconds),
        Some(0)
    );
    assert!(report.week.top_programs.is_empty());
}

#[tokio::test]
async fn asks_for_the_token() {
    let h = harness().await;
    let (status, _) = send(&h, "GET", "/api/v1/insights", false, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn answers_in_camel_case_with_a_tagged_comparison() {
    let h = harness().await;
    let (_, body) = send(&h, "GET", "/api/v1/insights", true, None).await;
    let value: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(value["week"]["comparison"]["kind"], "tooLittleMeasured");
    assert!(value["week"]["thisWeek"]["thisPc"]["receivedBytes"].is_number());
    assert!(value["items"][0]["action"]["page"].is_string());
}
