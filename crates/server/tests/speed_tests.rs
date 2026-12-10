//! The speed test results (ADR-042): the desktop app saves them, everyone can read them, and
//! "Delete history" removes them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use axum::http::StatusCode;
use serde_json::{Value, json};
use spiderred_core::api::BackendMode;

#[path = "support/harness.rs"]
mod support;

use support::{get_json, harness, send_empty, send_json};

fn test_body(download: f64) -> Value {
    json!({
        "downloadMbps": download,
        "uploadMbps": 11.5,
        "latencyMs": 14.0,
        "server": "WAW",
    })
}

#[tokio::test]
async fn lists_nothing_before_the_first_test() {
    let h = harness(BackendMode::InProcess).await;

    let (status, body) = get_json(&h.router, "/api/v1/speed-tests").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "items": [] }));
}

#[tokio::test]
async fn saves_a_test_and_answers_with_words_and_the_server_time() {
    let h = harness(BackendMode::InProcess).await;

    let (status, body) =
        send_json(&h.router, "POST", "/api/v1/speed-tests", &test_body(120.0)).await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["downloadMbps"], 120.0);
    assert_eq!(body["server"], "WAW");
    assert_eq!(body["at"], "2026-12-03T10:00:00Z");
    assert_eq!(
        body["summary"],
        "Good for video in 4K on 4 screens at once."
    );
}

#[tokio::test]
async fn lists_the_newest_test_first() {
    let h = harness(BackendMode::InProcess).await;
    send_json(&h.router, "POST", "/api/v1/speed-tests", &test_body(40.0)).await;
    h.move_clock_minutes(60);
    send_json(&h.router, "POST", "/api/v1/speed-tests", &test_body(90.0)).await;

    let (_, body) = get_json(&h.router, "/api/v1/speed-tests").await;

    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["downloadMbps"], 90.0);
    assert_eq!(items[0]["at"], "2026-12-03T11:00:00Z");
    assert_eq!(items[1]["downloadMbps"], 40.0);
}

#[tokio::test]
async fn refuses_a_result_that_cannot_be_true() {
    let h = harness(BackendMode::InProcess).await;
    for body in [
        json!({ "downloadMbps": -5.0, "uploadMbps": 1.0, "latencyMs": 1.0, "server": null }),
        json!({ "downloadMbps": 5.0, "uploadMbps": 500_000.0, "latencyMs": 1.0, "server": null }),
        json!({ "downloadMbps": 5.0, "uploadMbps": 1.0, "latencyMs": 90_000.0, "server": null }),
        json!({ "downloadMbps": 5.0, "uploadMbps": 1.0, "latencyMs": 1.0, "server": "<script>" }),
    ] {
        let (status, answer) = send_json(&h.router, "POST", "/api/v1/speed-tests", &body).await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(answer["status"], 400);
    }
    let (_, listed) = get_json(&h.router, "/api/v1/speed-tests").await;
    assert_eq!(listed["items"], json!([]), "nothing was saved");
}

#[tokio::test]
async fn refuses_a_body_that_is_not_a_result() {
    let h = harness(BackendMode::InProcess).await;

    let (status, _) = send_json(
        &h.router,
        "POST",
        "/api/v1/speed-tests",
        &json!({ "downloadMbps": "fast" }),
    )
    .await;

    assert!(status.is_client_error(), "{status}");
}

#[tokio::test]
async fn deletes_the_tests_with_the_history() {
    let h = harness(BackendMode::InProcess).await;
    send_json(&h.router, "POST", "/api/v1/speed-tests", &test_body(40.0)).await;
    let (status, _) = send_empty(&h.router, "DELETE", "/api/v1/history").await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, body) = get_json(&h.router, "/api/v1/speed-tests").await;

    assert_eq!(body["items"], json!([]));
}
