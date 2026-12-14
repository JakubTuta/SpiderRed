//! The live feed (ADR-043): what the monitor and the name server tell it, what
//! `GET /api/v1/feed` answers, and that it is only in memory.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::sync::Arc;
use std::sync::atomic::AtomicI64;
use std::time::Duration;

use axum::body::Body;
use axum::http::{StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spiderred_core::api::BackendMode;
use spiderred_core::etw::dns_client::DnsAnswer;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{
    NeighborState, ProcessLabel, ProgramBytes, RawConnection, RawNeighbor, TcpState,
};
use spiderred_server::{ApiToken, App, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;

#[path = "support/harness.rs"]
mod harness_support;
#[path = "support/name_server.rs"]
mod name_server_support;

use harness_support::{
    START_MS, get_json, harness, harness_with, request, send, send_empty, send_json,
};

const SERVER: &str = "93.184.216.34";

fn chrome(remote: &str, local_port: u16) -> RawConnection {
    RawConnection {
        local_ip: "192.168.1.57".parse().unwrap(),
        local_port,
        remote_ip: remote.parse().unwrap(),
        remote_port: 443,
        state: TcpState::Established,
        pid: 100,
        process: ProcessLabel::Named("chrome".to_owned()),
    }
}

fn looked_up(name: &str, address: &str) -> DnsAnswer {
    DnsAnswer {
        pid: 100,
        name: name.to_owned(),
        addresses: vec![address.parse().unwrap()],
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

fn moved(received: u64, sent: u64) -> Vec<ProgramBytes> {
    vec![ProgramBytes {
        pid: 100,
        process: ProcessLabel::Named("chrome".to_owned()),
        sent,
        received,
        remote: SERVER.parse().unwrap(),
    }]
}

async fn items(router: &axum::Router, path: &str) -> Vec<Value> {
    let (status, body) = get_json(router, path).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["items"].as_array().unwrap().clone()
}

async fn texts(router: &axum::Router) -> Vec<String> {
    items(router, "/api/v1/feed")
        .await
        .iter()
        .map(|line| line["text"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn is_empty_before_anything_happens() {
    let h = harness(BackendMode::InProcess).await;

    let (status, body) = get_json(&h.router, "/api/v1/feed").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "items": [], "latestId": 0, "about": { "programs": {}, "websites": {} } })
    );
}

#[tokio::test]
async fn does_not_report_what_was_open_when_the_app_started() {
    let source = Arc::new(FakeNetSource::new());
    source.set_connections(vec![chrome(SERVER, 50_000)]);
    let mut app = App::new(
        harness_support::ADDR.parse().unwrap(),
        ServerConfig::new(ApiToken::from_hex(harness_support::TOKEN).unwrap()),
        Host::in_process(Arc::clone(&source)),
        Arc::new(Store::open_in_memory().unwrap()),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app.router();

    app.poll_now().await;
    assert!(texts(&router).await.is_empty());

    source.set_connections(vec![chrome(SERVER, 50_000), chrome(SERVER, 50_001)]);
    app.poll_now().await;
    assert_eq!(
        texts(&router).await,
        ["chrome connected to a server on the internet for secure web pages."]
    );
}

#[tokio::test]
async fn tells_about_a_name_a_program_looked_up_and_the_connection_that_followed() {
    let mut h = harness(BackendMode::InProcess).await;
    h.app.poll_now().await;
    h.source
        .set_dns_answers(vec![looked_up("example.com", SERVER)]);
    h.source.set_connections(vec![chrome(SERVER, 50_000)]);

    h.app.poll_now().await;

    assert_eq!(
        texts(&h.router).await,
        [
            "chrome looked up example.com.",
            "chrome connected to example.com for secure web pages."
        ]
    );
    let (_, body) = get_json(&h.router, "/api/v1/feed").await;
    let connected = &body["items"][1];
    assert_eq!(connected["kind"], "connection");
    assert_eq!(connected["who"], "chrome");
    assert_eq!(connected["website"], "example.com");
    assert_eq!(connected["address"], SERVER);
    assert_eq!(connected["port"], 443);
    assert_eq!(connected["service"], "secure web pages");
    assert_eq!(body["latestId"], 2);
}

#[tokio::test]
async fn gives_only_the_lines_after_the_one_the_window_has() {
    let mut h = harness(BackendMode::InProcess).await;
    h.app.poll_now().await;
    h.source
        .set_dns_answers(vec![looked_up("example.com", SERVER)]);
    h.source.set_connections(vec![chrome(SERVER, 50_000)]);
    h.app.poll_now().await;

    let (_, newer) = get_json(&h.router, "/api/v1/feed?after=1").await;

    assert_eq!(newer["items"].as_array().unwrap().len(), 1);
    assert_eq!(newer["items"][0]["id"], 2);
    assert_eq!(newer["latestId"], 2);
    let (_, none) = get_json(&h.router, "/api/v1/feed?after=2").await;
    assert_eq!(none["items"], json!([]));
    assert_eq!(
        none["latestId"], 2,
        "the newest id is known when nothing is new"
    );
}

#[tokio::test]
async fn refuses_a_query_it_does_not_know() {
    let h = harness(BackendMode::InProcess).await;

    for path in [
        "/api/v1/feed?after=soon",
        "/api/v1/feed?after=-1",
        "/api/v1/feed?program=chrome",
    ] {
        let (status, body) = get_json(&h.router, path).await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(body["status"], 400);
    }
}

#[tokio::test]
async fn tells_what_a_program_moved_once_ten_seconds_are_over() {
    let mut h = harness(BackendMode::InProcess).await;
    h.source
        .set_dns_answers(vec![looked_up("example.com", SERVER)]);
    // The first reading only starts the clock of the traffic.
    h.source.set_program_traffic(Some(moved(0, 0)));
    h.app.poll_now().await;
    h.source.set_program_traffic(Some(moved(3_000_000, 20_000)));
    h.app.poll_now().await;
    let before = texts(&h.router).await;
    assert!(
        before.iter().all(|text| !text.contains("moved")),
        "not yet: {before:?}"
    );

    h.move_clock_minutes(1);
    h.source.set_program_traffic(Some(moved(0, 0)));
    h.app.poll_now().await;

    let data: Vec<Value> = items(&h.router, "/api/v1/feed")
        .await
        .into_iter()
        .filter(|line| line["kind"] == "data")
        .collect();
    assert_eq!(data.len(), 1, "{data:?}");
    assert_eq!(data[0]["bytes"], 3_020_000);
    assert_eq!(data[0]["website"], "example.com");
    let text = data[0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("chrome moved ") && text.contains(" with example.com: "),
        "{text}"
    );
}

#[tokio::test]
async fn lists_the_connections_that_are_open_with_when_they_opened_and_what_they_moved() {
    let mut h = harness(BackendMode::InProcess).await;
    h.source.set_program_traffic(Some(moved(0, 0)));
    h.app.poll_now().await;
    h.source
        .set_dns_answers(vec![looked_up("example.com", SERVER)]);
    h.source
        .set_connections(vec![chrome(SERVER, 50_000), chrome(SERVER, 50_001)]);
    h.source.set_program_traffic(Some(moved(3_000, 400)));
    h.app.poll_now().await;

    let (status, body) = get_json(&h.router, "/api/v1/feed/open").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["usageMeasured"], true);
    let rows = body["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "two connections to one place are one row");
    let row = &rows[0];
    assert_eq!(row["program"], "chrome");
    assert_eq!(row["remoteKind"], "website");
    assert_eq!(row["remoteName"], "example.com");
    assert_eq!(row["address"], SERVER);
    assert_eq!(row["port"], 443);
    assert_eq!(row["connections"], 2);
    assert_eq!(row["openedBeforeStart"], false);
    assert_eq!(row["receivedBytes"], 3_000);
    assert_eq!(row["sentBytes"], 400);
    assert!(row["openedAt"].as_str().unwrap().ends_with('Z'), "{row}");
}

#[tokio::test]
async fn says_a_connection_was_open_before_it_looked_and_forgets_it_when_it_closes() {
    let source = Arc::new(FakeNetSource::new());
    source.set_connections(vec![chrome(SERVER, 50_000)]);
    let mut app = App::new(
        harness_support::ADDR.parse().unwrap(),
        ServerConfig::new(ApiToken::from_hex(harness_support::TOKEN).unwrap()),
        Host::in_process(Arc::clone(&source)),
        Arc::new(Store::open_in_memory().unwrap()),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app.router();
    app.poll_now().await;

    let rows = items(&router, "/api/v1/feed/open").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["openedBeforeStart"], true);
    assert_eq!(rows[0]["remoteKind"], "internet");

    source.set_connections(vec![]);
    app.poll_now().await;

    assert!(items(&router, "/api/v1/feed/open").await.is_empty());
}

#[tokio::test]
async fn leaves_the_bytes_out_when_data_per_program_is_not_measured() {
    let mut h = harness(BackendMode::InProcess).await;
    h.source.set_connections(vec![chrome(SERVER, 50_000)]);
    h.app.poll_now().await;

    let (_, body) = get_json(&h.router, "/api/v1/feed/open").await;

    assert_eq!(body["usageMeasured"], false);
    assert_eq!(body["items"][0]["receivedBytes"], Value::Null);
    assert_eq!(body["items"][0]["sentBytes"], Value::Null);
}

#[tokio::test]
async fn asks_for_the_token_on_the_open_connections() {
    let h = harness(BackendMode::InProcess).await;
    let response = send(
        &h.router,
        axum::http::Request::builder()
            .uri("/api/v1/feed/open")
            .header(header::HOST, harness_support::ADDR)
            .body(Body::empty())
            .unwrap(),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn leaves_out_small_amounts_of_data() {
    let mut h = harness(BackendMode::InProcess).await;
    h.source.set_program_traffic(Some(moved(0, 0)));
    h.app.poll_now().await;
    h.source.set_program_traffic(Some(moved(2_000, 500)));
    h.app.poll_now().await;
    h.move_clock_minutes(1);
    h.source.set_program_traffic(Some(moved(0, 0)));
    h.app.poll_now().await;

    assert!(texts(&h.router).await.is_empty());
}

#[tokio::test]
async fn tells_which_device_asked_for_a_name() {
    let mut h = harness(BackendMode::Service).await;
    h.source
        .set_neighbors(vec![neighbor("192.168.1.20", name_server_support::PHONE)]);
    h.app.poll_now().await;

    h.app
        .count_lookup_now("192.168.1.20".parse().unwrap(), "tiktok.com");

    let lines = items(&h.router, "/api/v1/feed").await;
    let lookups: Vec<&Value> = lines
        .iter()
        .filter(|line| line["kind"] == "lookup")
        .collect();
    assert_eq!(lookups.len(), 1, "{lines:?}");
    assert_eq!(lookups[0]["address"], "192.168.1.20");
    assert_eq!(lookups[0]["website"], "tiktok.com");
}

#[tokio::test]
async fn says_the_same_lookup_of_a_device_only_once_in_a_moment() {
    let mut h = harness(BackendMode::Service).await;
    h.app.poll_now().await;
    let client = "192.168.1.20".parse().unwrap();

    h.app.count_lookup_now(client, "tiktok.com");
    h.app.count_lookup_now(client, "tiktok.com");

    assert_eq!(texts(&h.router).await.len(), 1);
}

#[tokio::test]
async fn tells_about_lookups_that_came_through_the_name_server_and_which_were_blocked() {
    let mut h = name_server_support::harness().await;
    let rule = json!({
        "subject": { "kind": "websites", "names": ["ads.example.com"] },
        "action": "block",
        "mode": "enforce",
        "timing": { "kind": "always" },
    });
    let (status, body) = send_json(&h.router, "POST", "/api/v1/rules", &rule).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    h.settle().await;

    name_server_support::ask(
        h.sensor_port(),
        &name_server_support::lookup(1, "www.example.com", 1),
    )
    .await;
    name_server_support::ask(
        h.sensor_port(),
        &name_server_support::lookup(2, "tracker.ads.example.com", 1),
    )
    .await;

    let lines = items(&h.router, "/api/v1/feed").await;
    let seen: Vec<(&str, &str)> = lines
        .iter()
        .map(|line| {
            (
                line["kind"].as_str().unwrap(),
                line["website"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("lookup", "www.example.com"),
            ("blocked", "tracker.ads.example.com")
        ]
    );
    assert!(
        lines[1]["text"]
            .as_str()
            .unwrap()
            .starts_with("tracker.ads.example.com was blocked for "),
        "{lines:?}"
    );
}

#[tokio::test]
async fn tells_about_a_device_that_joins_the_network() {
    let mut h = name_server_support::harness().await;
    assert!(
        items(&h.router, "/api/v1/feed")
            .await
            .iter()
            .all(|line| line["kind"] != "device"),
        "the devices that were there at the start are not news"
    );

    h.source.set_neighbors(vec![
        neighbor("192.168.1.20", name_server_support::PHONE),
        neighbor(
            "192.168.1.1",
            MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]),
        ),
        neighbor("192.168.1.31", MacAddress::new([0x02, 0, 0, 0, 0, 0x31])),
    ]);
    h.app.poll_now().await;

    let joined: Vec<String> = items(&h.router, "/api/v1/feed")
        .await
        .iter()
        .filter(|line| line["kind"] == "device")
        .map(|line| line["text"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(joined.len(), 1, "{joined:?}");
    assert!(joined[0].ends_with(" joined the network."), "{joined:?}");
}

#[tokio::test]
async fn forgets_everything_when_the_history_is_deleted() {
    let mut h = harness(BackendMode::InProcess).await;
    h.app.poll_now().await;
    h.source
        .set_dns_answers(vec![looked_up("example.com", SERVER)]);
    h.app.poll_now().await;
    assert_eq!(texts(&h.router).await.len(), 1);

    let (status, _) = send_empty(&h.router, "DELETE", "/api/v1/history").await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, body) = get_json(&h.router, "/api/v1/feed").await;
    assert_eq!(body["items"], json!([]));
    assert_eq!(
        body["latestId"], 1,
        "numbers go on, so a window is not confused"
    );
}

#[tokio::test]
async fn needs_the_token() {
    let h = harness(BackendMode::InProcess).await;
    let response = send(
        &h.router,
        axum::http::Request::builder()
            .uri("/api/v1/feed")
            .header(header::HOST, harness_support::ADDR)
            .body(Body::empty())
            .unwrap(),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn sends_feed_changed_on_the_event_stream_without_the_lines() {
    let mut h = harness(BackendMode::InProcess).await;
    h.app.poll_now().await;
    let response = send(
        &h.router,
        request("GET", "/api/v1/events")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut stream = response.into_body();

    h.source
        .set_dns_answers(vec![looked_up("example.com", SERVER)]);
    h.app.poll_now().await;

    let mut text = String::new();
    while !text.contains("feed.changed") {
        let frame = tokio::time::timeout(Duration::from_secs(2), stream.frame())
            .await
            .expect("an event within 2 seconds")
            .expect("the stream is still open")
            .expect("a readable frame");
        if let Ok(data) = frame.into_data() {
            text.push_str(&String::from_utf8_lossy(&data));
        }
    }
    assert!(
        !text.contains("example.com"),
        "the event carries no lines: {text}"
    );
}

#[tokio::test]
async fn keeps_nothing_in_the_database_file() {
    let folder = std::env::temp_dir().join(format!(
        "spiderred-feed-test-{}-{}",
        std::process::id(),
        START_MS
    ));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("spiderred.db");
    let store = Arc::new(Store::open(&file).unwrap());
    let mut h = harness_with(
        BackendMode::InProcess,
        Arc::clone(&store),
        Arc::new(AtomicI64::new(START_MS)),
    )
    .await;
    h.app.poll_now().await;
    h.source
        .set_dns_answers(vec![looked_up("feed-only-name.example", SERVER)]);
    h.source.set_connections(vec![chrome(SERVER, 50_000)]);
    h.app.poll_now().await;
    assert_eq!(texts(&h.router).await.len(), 2);
    h.move_clock_minutes(10);
    h.app.poll_now().await;
    drop(h);
    drop(store);

    let mut saved = Vec::new();
    for entry in std::fs::read_dir(&folder).unwrap() {
        saved.extend(std::fs::read(entry.unwrap().path()).unwrap());
    }
    let found = saved
        .windows(b"feed-only-name.example".len())
        .any(|window| window == b"feed-only-name.example");
    std::fs::remove_dir_all(&folder).unwrap();

    assert!(!found, "the name of a lookup was saved to disk");
}
