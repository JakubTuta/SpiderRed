//! Blocking the whole internet of one device through the home name server (ADR-034): the rules
//! decide, a lookup from the device is answered "no", with a fake operating system, a fake name
//! server on loopback and a phone that asks from its own loopback address.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::Ipv4Addr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::http::StatusCode;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use spiderred_core::api::BackendMode;
use spiderred_core::devices::Sighting;
use spiderred_core::history::{DeviceLookup, HistoryBuffer};
use spiderred_core::model::{DeviceId, MacAddress};
use spiderred_core::net_source::{CallerRights, NeighborState, RawNeighbor};

#[path = "support/harness.rs"]
mod harness_support;
#[path = "support/name_server.rs"]
mod name_server_support;

use harness_support::{get_json, send_empty, send_json};
use name_server_support::{
    Harness, PHONE, address_of, ask, ask_from, harness as harness_with_phone, ip, lookup,
};

/// The address the phone asks from. Every address of 127.0.0.0/8 is this PC's own, so a test can
/// send a lookup "from the phone" without a network.
const PHONE_AT: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);
const ANSWER: Ipv4Addr = Ipv4Addr::new(93, 184, 216, 34);
const SECOND_PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);

fn device_rule(device: i64, mode: &str) -> Value {
    json!({
        "subject": { "kind": "device", "deviceId": device },
        "action": "block",
        "mode": mode,
        "timing": { "kind": "always" },
    })
}

fn allow_rule(names: &[&str], device: Option<i64>) -> Value {
    json!({
        "subject": { "kind": "websites", "names": names, "deviceId": device },
        "action": "allow",
        "mode": "enforce",
        "timing": { "kind": "always" },
    })
}

/// A name server whose phone last asked from `PHONE_AT`: the phone is not on the network now, and
/// the address it was last seen at is a loopback address, so a test can send a lookup "from the
/// phone" without a second network card.
async fn harness() -> Harness {
    let mut h = harness_with_phone().await;
    h.source.set_neighbors(vec![router_neighbor()]);
    h.store
        .record_sightings(
            &[Sighting {
                mac: PHONE,
                ips: vec![PHONE_AT.into()],
                confirmed: true,
                is_this_pc: false,
            }],
            Timestamp::from_millisecond(h.now_ms.load(Ordering::SeqCst)).unwrap(),
        )
        .unwrap();
    h.app.poll_now().await;
    h.settle().await;
    h
}

fn router_neighbor() -> RawNeighbor {
    RawNeighbor {
        interface_index: 16,
        ip: ip("192.168.1.1"),
        mac: MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]),
        state: NeighborState::Reachable,
    }
}

async fn post_rule(h: &Harness, body: &Value) -> (StatusCode, Value) {
    send_json(&h.router, "POST", "/api/v1/rules", body).await
}

async fn block_phone(h: &mut Harness, mode: &str) -> i64 {
    let (_, phone) = h.device_ids();
    let (status, rule) = post_rule(h, &device_rule(phone, mode)).await;
    assert_eq!(status, StatusCode::CREATED, "{rule}");
    h.settle().await;
    rule["id"].as_i64().unwrap()
}

fn problem_type(problem: &Value) -> &str {
    problem["type"].as_str().unwrap()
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

async fn change_texts(h: &Harness) -> Vec<String> {
    let (_, body) = get_json(&h.router, "/api/v1/changes").await;
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["text"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn answers_every_name_of_the_blocked_device_with_no_and_leaves_the_others_alone() {
    let mut h = harness().await;
    block_phone(&mut h, "enforce").await;
    let asked = h.upstream.asked();

    let answer = ask_from(
        PHONE_AT,
        h.sensor_port(),
        &lookup(1, "video.example.org", 1),
    )
    .await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));
    assert_eq!(h.upstream.asked(), asked, "nobody was asked");

    // This PC asks through the same name server and is not touched.
    let answer = ask(h.sensor_port(), &lookup(2, "video.example.org", 1)).await;
    assert_eq!(address_of(&answer), Some(ANSWER));
}

#[tokio::test]
async fn follows_the_blocked_device_to_the_address_it_has_now() {
    let mut h = harness().await;
    block_phone(&mut h, "enforce").await;
    // The router gives the phone another address.
    let new_at = Ipv4Addr::new(127, 0, 0, 3);
    let later = h.now_ms.load(Ordering::SeqCst) + 60_000;
    h.store
        .record_sightings(
            &[Sighting {
                mac: PHONE,
                ips: vec![new_at.into()],
                confirmed: true,
                is_this_pc: false,
            }],
            Timestamp::from_millisecond(later).unwrap(),
        )
        .unwrap();
    h.app.poll_now().await;
    h.settle().await;

    let answer = ask_from(new_at, h.sensor_port(), &lookup(3, "video.example.org", 1)).await;
    assert_eq!(
        address_of(&answer),
        Some(Ipv4Addr::UNSPECIFIED),
        "the phone is still blocked at its new address"
    );
}

#[tokio::test]
async fn lets_an_always_allow_rule_free_a_website_for_the_blocked_device() {
    let mut h = harness().await;
    block_phone(&mut h, "enforce").await;
    let (status, rule) = post_rule(&h, &allow_rule(&["school.example"], None)).await;
    assert_eq!(status, StatusCode::CREATED, "{rule}");
    h.settle().await;

    let answer = ask_from(
        PHONE_AT,
        h.sensor_port(),
        &lookup(1, "www.school.example", 1),
    )
    .await;
    assert_eq!(address_of(&answer), Some(ANSWER));
    let answer = ask_from(PHONE_AT, h.sensor_port(), &lookup(2, "game.example", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));
}

#[tokio::test]
async fn never_blocks_a_name_that_windows_and_spiderred_need() {
    let mut h = harness().await;
    block_phone(&mut h, "enforce").await;

    let answer = ask_from(PHONE_AT, h.sensor_port(), &lookup(1, "github.com", 1)).await;
    assert_eq!(address_of(&answer), Some(ANSWER));
}

#[tokio::test]
async fn only_counts_what_a_watched_device_rule_would_have_blocked() {
    let mut h = harness().await;
    let id = block_phone(&mut h, "watchOnly").await;

    for index in 0..3 {
        let answer = ask_from(PHONE_AT, h.sensor_port(), &lookup(index, "game.example", 1)).await;
        assert_eq!(
            address_of(&answer),
            Some(ANSWER),
            "a watched rule blocks nothing"
        );
    }
    h.move_clock_seconds(61);
    h.settle().await;

    let rule = rule_json(&h, id).await;
    assert_eq!(rule["wouldBlockLookups"], 3);
    assert_eq!(rule["blockedLookups"], 0);
    let (_, status) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(status["blockedDevices"], 0, "it only watches");
}

#[tokio::test]
async fn follows_a_pause_and_a_removed_rule() {
    let mut h = harness().await;
    let id = block_phone(&mut h, "enforce").await;
    let (_, status) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(status["blockedDevices"], 1);

    let (status, _) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "oneHour" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;
    let answer = ask_from(PHONE_AT, h.sensor_port(), &lookup(1, "game.example", 1)).await;
    assert_eq!(address_of(&answer), Some(ANSWER));
    let (_, status) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(status["blockedDevices"], 0, "paused");

    send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "resume" }),
    )
    .await;
    h.settle().await;
    let answer = ask_from(PHONE_AT, h.sensor_port(), &lookup(2, "game.example", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));

    let (status, _) = send_empty(&h.router, "DELETE", &format!("/api/v1/rules/{id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    h.settle().await;
    let answer = ask_from(PHONE_AT, h.sensor_port(), &lookup(3, "game.example", 1)).await;
    assert_eq!(address_of(&answer), Some(ANSWER));
}

#[tokio::test]
async fn says_the_device_in_plain_words_and_can_undo_the_rule() {
    let mut h = harness().await;
    block_phone(&mut h, "enforce").await;
    let texts = change_texts(&h).await;
    assert_eq!(texts.len(), 1);
    assert!(
        texts[0].starts_with("Blocked ") && texts[0].contains("'s internet."),
        "{texts:?}"
    );

    let (_, changes) = get_json(&h.router, "/api/v1/changes").await;
    let change = changes["items"][0]["id"].as_i64().unwrap();
    let (status, _) =
        send_empty(&h.router, "POST", &format!("/api/v1/changes/{change}/undo")).await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;
    let answer = ask_from(PHONE_AT, h.sensor_port(), &lookup(1, "game.example", 1)).await;
    assert_eq!(address_of(&answer), Some(ANSWER));
}

#[tokio::test]
async fn does_not_put_a_rule_back_on_a_device_that_has_become_the_router() {
    let mut h = harness().await;
    let rule = block_phone(&mut h, "enforce").await;
    let (status, _) = send_empty(&h.router, "DELETE", &format!("/api/v1/rules/{rule}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // The router's address now answers with the phone's hardware address.
    h.source.set_neighbors(vec![RawNeighbor {
        mac: PHONE,
        ..router_neighbor()
    }]);
    h.app.poll_now().await;
    h.settle().await;
    let (_, changes) = get_json(&h.router, "/api/v1/changes").await;
    let change = changes["items"][0]["id"].as_i64().unwrap();

    let (status, problem) = send_json(
        &h.router,
        "POST",
        &format!("/api/v1/changes/{change}/undo"),
        &json!({}),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:cannot-undo");
    let (_, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert!(rules["items"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn refuses_to_block_the_router_and_this_pc() {
    let h = harness().await;
    let (_, devices) = get_json(&h.router, "/api/v1/devices").await;
    let find = |flag: &str| {
        devices["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|device| device[flag] == true)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    for flag in ["isRouter", "isThisPc"] {
        let (status, problem) = post_rule(&h, &device_rule(find(flag), "enforce")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{flag}");
        assert_eq!(
            problem_type(&problem),
            "urn:spiderred:problem:protected",
            "{flag}"
        );
    }
    let (_, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert!(rules["items"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn refuses_a_second_rule_for_a_device_an_allow_rule_and_an_unknown_device() {
    let mut h = harness().await;
    block_phone(&mut h, "enforce").await;
    let (_, phone) = h.device_ids();
    let invalid = "urn:spiderred:problem:invalid-rule";

    let (status, problem) = post_rule(&h, &device_rule(phone, "enforce")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), invalid);

    let mut allow = device_rule(phone, "enforce");
    allow["action"] = json!("allow");
    let (status, problem) = post_rule(&h, &allow).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), invalid);

    let (status, problem) = post_rule(&h, &device_rule(9_999, "enforce")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), invalid);
}

#[tokio::test]
async fn lets_only_an_administrator_block_a_device() {
    let h = harness().await;
    let (_, phone) = h.device_ids();

    h.source.set_caller_rights(CallerRights::Standard);
    let (status, problem) = post_rule(&h, &device_rule(phone, "enforce")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:needs-admin");

    h.source.set_caller_rights(CallerRights::Unknown);
    let (status, _) = post_rule(&h, &device_rule(phone, "enforce")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn needs_the_service_when_the_app_runs_the_backend_itself() {
    let h = harness_support::harness(BackendMode::InProcess).await;
    let (status, problem) = send_json(
        &h.router,
        "POST",
        "/api/v1/rules",
        &device_rule(1, "enforce"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        problem_type(&problem),
        "urn:spiderred:problem:needs-service"
    );
}

#[tokio::test]
async fn previews_how_often_a_device_asked_last_week() {
    let h = harness().await;
    let (_, phone) = h.device_ids();
    let path = format!("/api/v1/rules/preview?deviceId={phone}");

    // The name server was not listening: SpiderRed cannot say how often, and does not say zero.
    let (status, unknown) = get_json(&h.router, &path).await;
    assert_eq!(status, StatusCode::OK, "{unknown}");
    assert!(unknown["bytesLastWeek"].is_null());
    assert!(unknown["lookupsLastWeek"].is_null());

    let at = "2026-12-02T10:05:10Z".parse::<Timestamp>().unwrap();
    let mut buffer = HistoryBuffer::new();
    buffer.add_lookups(
        at,
        Duration::from_secs(60),
        7,
        0,
        &[
            DeviceLookup {
                device: DeviceId(phone),
                name: "ads.example.com",
                count: 3,
                blocked: 0,
            },
            DeviceLookup {
                device: DeviceId(phone),
                name: "example.org",
                count: 4,
                blocked: 0,
            },
        ],
    );
    h.store
        .record_history(&buffer.drain(&TimeZone::UTC))
        .unwrap();

    let (_, preview) = get_json(&h.router, &path).await;
    assert_eq!(preview["lookupsLastWeek"], 7, "every name counts");
    assert_eq!(preview["daysSeen"], 1);
    let (_, other) = get_json(
        &h.router,
        &format!("/api/v1/rules/preview?deviceId={}", phone + 100),
    )
    .await;
    assert_eq!(other["lookupsLastWeek"], 0);

    let (status, _) = get_json(&h.router, "/api/v1/rules/preview").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// Adds a second phone to the network and answers its id.
async fn add_second_phone(h: &mut Harness) -> i64 {
    let neighbor = |address: &str, mac: MacAddress| RawNeighbor {
        interface_index: 16,
        ip: ip(address),
        mac,
        state: NeighborState::Reachable,
    };
    h.source.set_neighbors(vec![
        router_neighbor(),
        neighbor("192.168.1.21", SECOND_PHONE),
    ]);
    h.app.poll_now().await;
    let (_, devices) = get_json(&h.router, "/api/v1/devices").await;
    devices["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|device| device["mac"] == SECOND_PHONE.to_string())
        .unwrap()["id"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn needs_an_administrator_to_combine_devices_that_have_rules() {
    let mut h = harness().await;
    let other = add_second_phone(&mut h).await;
    let (_, phone) = h.device_ids();
    let (status, rule) = post_rule(&h, &device_rule(other, "enforce")).await;
    assert_eq!(status, StatusCode::CREATED, "{rule}");
    let body = json!({ "otherId": other });
    let path = format!("/api/v1/devices/{phone}/merge");

    h.source.set_caller_rights(CallerRights::Standard);
    let (status, problem) = send_json(&h.router, "POST", &path, &body).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:needs-admin");

    h.source.set_caller_rights(CallerRights::Administrator);
    let (status, merged) = send_json(&h.router, "POST", &path, &body).await;
    assert_eq!(status, StatusCode::OK, "{merged}");
    h.settle().await;

    // The rule went with the device, and the change says so and cannot be undone.
    let (_, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert_eq!(rules["items"][0]["subject"]["deviceId"], phone);
    let texts = change_texts(&h).await;
    assert!(texts[0].starts_with("Moved the rules of "), "{texts:?}");
    let (_, changes) = get_json(&h.router, "/api/v1/changes").await;
    assert_eq!(changes["items"][0]["canUndo"], false);
    let answer = ask_from(PHONE_AT, h.sensor_port(), &lookup(1, "game.example", 1)).await;
    assert_eq!(address_of(&answer), Some(Ipv4Addr::UNSPECIFIED));
}

#[tokio::test]
async fn lets_anybody_combine_devices_that_have_no_rules() {
    let mut h = harness().await;
    let other = add_second_phone(&mut h).await;
    let (_, phone) = h.device_ids();

    h.source.set_caller_rights(CallerRights::Standard);
    let (status, merged) = send_json(
        &h.router,
        "POST",
        &format!("/api/v1/devices/{phone}/merge"),
        &json!({ "otherId": other }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{merged}");
    assert!(change_texts(&h).await.is_empty());
}

async fn switch_name_server(h: &mut Harness, on: bool) {
    let (status, _) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/settings",
        &json!({ "dnsSensor": on }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    h.app.dns_sensor_now().await;
    h.settle().await;
}

#[tokio::test]
async fn says_that_name_rules_wait_while_the_home_name_server_is_off() {
    let mut h = harness().await;
    let (_, status) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(status["nameRulesWaiting"], false, "no rule yet");

    block_phone(&mut h, "enforce").await;
    let (_, status) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(status["nameRulesWaiting"], false, "the name server is on");

    switch_name_server(&mut h, false).await;
    let (_, status) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(status["state"], "on");
    assert_eq!(status["nameRulesWaiting"], true, "nothing stops the phone");

    send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "oneHour" }),
    )
    .await;
    let (_, status) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(
        status["nameRulesWaiting"], false,
        "a pause is the reason now"
    );
}

#[tokio::test]
async fn does_not_say_a_watched_rule_waits_for_the_home_name_server() {
    let mut h = harness().await;
    switch_name_server(&mut h, false).await;
    block_phone(&mut h, "watchOnly").await;

    let (_, status) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(
        status["nameRulesWaiting"], false,
        "it blocks nothing anyway"
    );
}
