//! Blocking website names in the DNS sensor (ADR-032): the rules decide, the name server answers
//! "no" without asking anyone, with a fake operating system, a fake name server on loopback and
//! a clock that a test moves by hand.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::Ipv4Addr;
use std::time::Duration;

use axum::http::StatusCode;
use serde_json::{Value, json};
use spiderred_core::lan::dns::parse_header;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

#[path = "support/harness.rs"]
mod harness_support;
#[path = "support/name_server.rs"]
mod name_server_support;

use harness_support::{get_json, send_empty, send_json};
use name_server_support::{Harness, address_of, ask, harness, lookup};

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
