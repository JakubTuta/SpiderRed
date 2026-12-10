//! Live speed of this PC (ADR-040): the points the chart starts from, and the new ones the event
//! stream carries. With a fake operating system whose adapter counters a test sets by hand.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::time::Duration;

use axum::body::Body;
use axum::http::{StatusCode, header};
use http_body_util::BodyExt;
use serde_json::json;
use spiderred_core::api::BackendMode;
use spiderred_core::net_source::AdapterCounters;

#[path = "support/harness.rs"]
mod support;

use support::{Harness, get_json, harness, request, send};

const TWO_SECONDS: Duration = Duration::from_secs(2);

fn counters(interface_index: u32, received: u64, sent: u64) -> AdapterCounters {
    AdapterCounters {
        interface_index,
        received_bytes: received,
        sent_bytes: sent,
        receive_errors: 0,
        receive_discards: 0,
        send_errors: 0,
        send_discards: 0,
    }
}

/// Reads the adapter twice, two seconds apart: `received` and `sent` bytes more the second time.
async fn two_readings(h: &mut Harness, received: u64, sent: u64) {
    h.source
        .set_adapter_counters(Some(counters(16, 1_000, 100)));
    h.app.sample_live_speed_now(Duration::ZERO).await;
    h.source
        .set_adapter_counters(Some(counters(16, 1_000 + received, 100 + sent)));
    h.app.sample_live_speed_now(TWO_SECONDS).await;
}

#[tokio::test]
async fn does_serve_no_points_before_the_first_two_readings() {
    let mut h = harness(BackendMode::InProcess).await;
    h.source
        .set_adapter_counters(Some(counters(16, 1_000, 100)));
    h.app.sample_live_speed_now(Duration::ZERO).await;

    let (status, body) = get_json(&h.router, "/api/v1/live").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["intervalMs"], 2_000);
    assert_eq!(body["points"], json!([]));
}

#[tokio::test]
async fn does_report_bytes_per_second_between_two_readings() {
    let mut h = harness(BackendMode::InProcess).await;

    two_readings(&mut h, 20_000, 4_000).await;

    let (_, body) = get_json(&h.router, "/api/v1/live").await;
    let points = body["points"].as_array().unwrap();
    assert_eq!(points.len(), 1, "{body}");
    assert_eq!(points[0]["thisPc"]["downloadBytesPerSec"], 10_000);
    assert_eq!(points[0]["thisPc"]["uploadBytesPerSec"], 2_000);
    assert!(
        points[0]["wholeHome"].is_null(),
        "no router counters yet: {body}"
    );
}

#[tokio::test]
async fn does_keep_points_oldest_first() {
    let mut h = harness(BackendMode::InProcess).await;
    two_readings(&mut h, 2_000, 0).await;
    h.source
        .set_adapter_counters(Some(counters(16, 13_000, 100)));
    h.app.sample_live_speed_now(TWO_SECONDS).await;

    let (_, body) = get_json(&h.router, "/api/v1/live").await;

    let rates: Vec<_> = body["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|point| point["thisPc"]["downloadBytesPerSec"].as_u64().unwrap())
        .collect();
    assert_eq!(rates, [1_000, 5_000]);
}

#[tokio::test]
async fn does_add_no_point_while_this_pc_is_offline() {
    let mut h = harness(BackendMode::InProcess).await;
    two_readings(&mut h, 2_000, 0).await;

    h.source.set_adapter_counters(None);
    h.app.sample_live_speed_now(TWO_SECONDS).await;
    h.source
        .set_adapter_counters(Some(counters(16, 50_000, 100)));
    h.app.sample_live_speed_now(TWO_SECONDS).await;

    let (_, body) = get_json(&h.router, "/api/v1/live").await;
    assert_eq!(
        body["points"].as_array().unwrap().len(),
        1,
        "the reading after the gap only starts counting again: {body}"
    );
}

#[tokio::test]
async fn does_need_the_token() {
    let h = harness(BackendMode::InProcess).await;

    let response = send(
        &h.router,
        axum::http::Request::builder()
            .uri("/api/v1/live")
            .header(header::HOST, "127.0.0.1:47821")
            .body(Body::empty())
            .unwrap(),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn does_send_each_new_point_on_the_event_stream() {
    let mut h = harness(BackendMode::InProcess).await;
    let response = send(
        &h.router,
        request("GET", "/api/v1/events")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut stream = response.into_body();

    two_readings(&mut h, 20_000, 4_000).await;

    let mut text = String::new();
    while !text.contains("live.changed") || !text.contains("downloadBytesPerSec") {
        let frame = tokio::time::timeout(Duration::from_secs(2), stream.frame())
            .await
            .expect("an event within 2 seconds")
            .expect("stream still open")
            .expect("readable frame");
        if let Ok(data) = frame.into_data() {
            text.push_str(&String::from_utf8_lossy(&data));
        }
    }
    assert!(text.contains("event: live.changed"), "{text}");
    assert!(text.contains(r#""downloadBytesPerSec":10000"#), "{text}");
    assert!(text.contains(r#""uploadBytesPerSec":2000"#), "{text}");
}
