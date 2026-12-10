//! Connection quality (ADR-041): echo requests to the router and to the name server this PC uses,
//! what they show, and what is saved. With a fake operating system whose answers a test sets.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::Ipv4Addr;
use std::time::Duration;

use axum::body::Body;
use axum::http::{StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spiderred_core::api::{AdapterKind, BackendMode};
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::RawNetwork;

#[path = "support/harness.rs"]
mod support;

use support::{Harness, get_json, harness, request, send, send_json};

const ROUTER: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);
const PROVIDER_DNS: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
const OTHER_DNS: Ipv4Addr = Ipv4Addr::new(8, 8, 8, 8);

fn network(dns: &[Ipv4Addr]) -> RawNetwork {
    RawNetwork {
        interface_index: 16,
        adapter_name: "Ethernet".into(),
        adapter_description: "Test adapter".into(),
        kind: AdapterKind::Ethernet,
        mac: MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]),
        local_ips: vec!["192.168.1.57".parse().unwrap()],
        ipv4_prefix_len: Some(24),
        gateways: vec![ROUTER.into()],
        dns_servers: dns.iter().map(|&address| address.into()).collect(),
        ipv6_prefixes: Vec::new(),
    }
}

async fn with_network(dns: &[Ipv4Addr]) -> Harness {
    let h = harness(BackendMode::InProcess).await;
    h.source.set_network(Some(network(dns)));
    h.source
        .set_echo_reply(ROUTER, Some(Duration::from_millis(2)));
    h.source
        .set_echo_reply(PROVIDER_DNS, Some(Duration::from_millis(15)));
    h
}

async fn rounds(h: &mut Harness, count: usize) {
    for _ in 0..count {
        h.app.check_quality_now().await;
    }
}

#[tokio::test]
async fn does_report_the_router_and_the_name_server_after_some_requests() {
    let mut h = with_network(&[PROVIDER_DNS]).await;

    rounds(&mut h, 8).await;

    let (status, body) = get_json(&h.router, "/api/v1/quality").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["enabled"], true);
    assert_eq!(body["everySeconds"], 5);
    assert_eq!(body["home"]["address"], "192.168.1.1");
    assert_eq!(body["home"]["level"], "good");
    assert_eq!(body["home"]["samples"], 8);
    assert_eq!(body["home"]["lossPercent"], 0.0);
    assert_eq!(body["home"]["averageMs"], 2.0);
    assert_eq!(body["internet"]["address"], "1.1.1.1");
    assert_eq!(body["internet"]["level"], "good");
    assert_eq!(body["internet"]["recentMs"].as_array().unwrap().len(), 8);
    assert_eq!(
        body["summary"],
        "Your home network and your internet are both working well."
    );
}

#[tokio::test]
async fn does_say_it_is_checking_before_enough_requests_were_sent() {
    let mut h = with_network(&[PROVIDER_DNS]).await;

    rounds(&mut h, 2).await;

    let (_, body) = get_json(&h.router, "/api/v1/quality").await;
    assert_eq!(body["home"]["level"], Value::Null);
    assert_eq!(body["summary"], "Checking your connection…");
}

#[tokio::test]
async fn does_only_ask_the_router_when_this_pc_gets_names_from_it() {
    let mut h = with_network(&[ROUTER]).await;

    rounds(&mut h, 8).await;

    let (_, body) = get_json(&h.router, "/api/v1/quality").await;
    assert_eq!(body["internet"], Value::Null);
    assert!(
        body["summary"]
            .as_str()
            .unwrap()
            .contains("asks your router for names")
    );
    assert!(h.source.echoed().iter().all(|&address| address == ROUTER));
}

#[tokio::test]
async fn does_never_send_a_request_to_anything_but_the_router_and_the_name_server() {
    let mut h = with_network(&[ROUTER, PROVIDER_DNS, OTHER_DNS]).await;

    rounds(&mut h, 4).await;

    let asked = h.source.echoed();
    assert_eq!(asked.len(), 8);
    assert!(
        asked
            .iter()
            .all(|&address| address == ROUTER || address == PROVIDER_DNS),
        "{asked:?}"
    );
}

#[tokio::test]
async fn does_point_at_the_provider_when_the_internet_stops_answering() {
    let mut h = with_network(&[PROVIDER_DNS]).await;
    rounds(&mut h, 4).await;
    h.source.set_echo_reply(PROVIDER_DNS, None);

    rounds(&mut h, 12).await;

    let (_, body) = get_json(&h.router, "/api/v1/quality").await;
    assert_eq!(body["home"]["level"], "good");
    assert_eq!(body["internet"]["level"], "bad");
    assert_eq!(body["internet"]["silent"], false);
    assert_eq!(body["internet"]["lossPercent"], 75.0);
    assert!(
        body["summary"]
            .as_str()
            .unwrap()
            .contains("internet provider")
    );
}

#[tokio::test]
async fn does_not_blame_the_provider_for_a_name_server_that_ignores_echo_requests() {
    let mut h = with_network(&[PROVIDER_DNS]).await;
    h.source.set_echo_reply(PROVIDER_DNS, None);

    rounds(&mut h, 8).await;

    let (_, body) = get_json(&h.router, "/api/v1/quality").await;
    assert_eq!(body["internet"]["silent"], true);
    assert_eq!(body["internet"]["level"], Value::Null);
    assert!(
        body["summary"]
            .as_str()
            .unwrap()
            .contains("cannot check the internet")
    );
}

#[tokio::test]
async fn does_start_counting_again_when_the_name_server_changes() {
    let mut h = with_network(&[PROVIDER_DNS]).await;
    h.source
        .set_echo_reply(OTHER_DNS, Some(Duration::from_millis(30)));
    rounds(&mut h, 8).await;

    h.source.set_network(Some(network(&[OTHER_DNS])));
    rounds(&mut h, 2).await;

    let (_, body) = get_json(&h.router, "/api/v1/quality").await;
    assert_eq!(body["internet"]["address"], "8.8.8.8");
    assert_eq!(body["internet"]["samples"], 2);
    assert_eq!(body["home"]["samples"], 10, "the router is the same");
}

#[tokio::test]
async fn does_forget_the_links_when_this_pc_has_no_network() {
    let mut h = with_network(&[PROVIDER_DNS]).await;
    rounds(&mut h, 8).await;

    h.source.set_network(None);
    rounds(&mut h, 1).await;

    let (_, body) = get_json(&h.router, "/api/v1/quality").await;
    assert_eq!(body["home"], Value::Null);
    assert_eq!(body["internet"], Value::Null);
}

#[tokio::test]
async fn does_send_nothing_while_the_check_is_off() {
    let mut h = with_network(&[PROVIDER_DNS]).await;
    rounds(&mut h, 8).await;
    let before = h.source.echoed().len();

    let (status, settings) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/settings",
        &json!({ "qualityCheck": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["qualityCheck"], false);
    rounds(&mut h, 3).await;

    assert_eq!(h.source.echoed().len(), before);
    let (_, body) = get_json(&h.router, "/api/v1/quality").await;
    assert_eq!(body["enabled"], false);
    assert_eq!(body["home"], Value::Null);
    assert_eq!(body["summary"], "The connection check is switched off.");

    send_json(
        &h.router,
        "PATCH",
        "/api/v1/settings",
        &json!({ "qualityCheck": true }),
    )
    .await;
    rounds(&mut h, 1).await;
    assert_eq!(h.source.echoed().len(), before + 2);
}

#[tokio::test]
async fn does_start_with_the_check_on() {
    let h = harness(BackendMode::InProcess).await;

    let (_, settings) = get_json(&h.router, "/api/v1/settings").await;

    assert_eq!(settings["qualityCheck"], true);
}

#[tokio::test]
async fn does_save_each_minute_to_the_history() {
    let mut h = with_network(&[PROVIDER_DNS]).await;
    h.source.set_echo_reply(PROVIDER_DNS, None);

    rounds(&mut h, 3).await;
    h.app.save_quality_now().await;
    h.move_clock_minutes(1);
    rounds(&mut h, 2).await;
    h.app.save_quality_now().await;

    let (status, body) = get_json(&h.router, "/api/v1/history/quality?range=hour").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["resolution"], "minute");
    let items = body["items"].as_array().unwrap();
    let filled: Vec<&Value> = items
        .iter()
        .filter(|item| !item["home"].is_null())
        .collect();
    assert_eq!(filled.len(), 2, "{body}");
    assert_eq!(filled[0]["home"]["samples"], 3);
    assert_eq!(filled[1]["home"]["samples"], 2);
    assert_eq!(filled[0]["home"]["averageMs"], 2.0);
    assert_eq!(filled[0]["internet"]["lossPercent"], 100.0);
    assert_eq!(filled[0]["internet"]["averageMs"], Value::Null);

    let (_, day) = get_json(&h.router, "/api/v1/history/quality?range=day").await;
    let total: u64 = day["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["home"]["samples"].as_u64())
        .sum();
    assert_eq!(total, 5, "the same requests, as hours");
}

#[tokio::test]
async fn does_not_save_what_was_counted_before_the_history_was_deleted() {
    let mut h = with_network(&[PROVIDER_DNS]).await;
    rounds(&mut h, 3).await;

    let (status, _) = send_json(&h.router, "DELETE", "/api/v1/history", &Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    h.app.save_quality_now().await;

    let (_, body) = get_json(&h.router, "/api/v1/history/quality?range=hour").await;
    assert!(
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["home"].is_null() && item["internet"].is_null()),
        "{body}"
    );
}

#[tokio::test]
async fn does_refuse_a_range_it_does_not_know() {
    let h = harness(BackendMode::InProcess).await;

    let (status, _) = get_json(&h.router, "/api/v1/history/quality?range=century").await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn does_need_the_token() {
    let h = harness(BackendMode::InProcess).await;

    for path in ["/api/v1/quality", "/api/v1/history/quality"] {
        let response = send(
            &h.router,
            axum::http::Request::builder()
                .uri(path)
                .header(header::HOST, "127.0.0.1:47821")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn does_announce_every_round_on_the_event_stream() {
    let mut h = with_network(&[PROVIDER_DNS]).await;
    let response = send(
        &h.router,
        request("GET", "/api/v1/events")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let mut stream = response.into_body();

    rounds(&mut h, 1).await;

    let mut text = String::new();
    while !text.contains("quality.changed") {
        let frame = tokio::time::timeout(Duration::from_secs(2), stream.frame())
            .await
            .expect("an event within 2 seconds")
            .expect("stream still open")
            .expect("readable frame");
        if let Ok(data) = frame.into_data() {
            text.push_str(&String::from_utf8_lossy(&data));
        }
    }
}
