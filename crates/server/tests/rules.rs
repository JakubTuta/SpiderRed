//! Rules (ADR-030): making, changing, removing and undoing them, and the preview, with a fake
//! operating system.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::time::Duration;

use axum::body::Body;
use axum::http::{StatusCode, header};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use spiderred_core::api::{BackendMode, CreateRuleRequest, RuleAction, RuleMode, RuleSubject};
use spiderred_core::devices::Sighting;
use spiderred_core::history::{DeviceLookup, HistoryBuffer, PcUse};
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::CallerRights;

#[path = "support/harness.rs"]
mod harness_support;

use harness_support::{Harness, get_json, harness, json_of, request, send, send_empty, send_json};

fn program_rule(program: &str) -> Value {
    json!({
        "subject": { "kind": "program", "program": program },
        "action": "block",
        "mode": "enforce",
        "timing": { "kind": "always" },
    })
}

fn websites_rule(names: &[&str], device_id: Option<i64>) -> Value {
    json!({
        "subject": { "kind": "websites", "names": names, "deviceId": device_id },
        "action": "block",
        "mode": "enforce",
        "timing": { "kind": "always" },
    })
}

async fn post_rule(h: &Harness, body: &Value) -> (StatusCode, Value) {
    send_json(&h.router, "POST", "/api/v1/rules", body).await
}

async fn patch_rule(h: &Harness, id: i64, body: &Value) -> (StatusCode, Value) {
    send_json(&h.router, "PATCH", &format!("/api/v1/rules/{id}"), body).await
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

async fn newest_change_id(h: &Harness) -> i64 {
    let (_, body) = get_json(&h.router, "/api/v1/changes").await;
    body["items"][0]["id"].as_i64().unwrap()
}

async fn rule_count(h: &Harness) -> usize {
    let (_, body) = get_json(&h.router, "/api/v1/rules").await;
    body["items"].as_array().unwrap().len()
}

fn problem_type(problem: &Value) -> &str {
    problem["type"].as_str().unwrap()
}

#[tokio::test]
async fn lists_no_rules_and_no_changes_at_first() {
    let h = harness(BackendMode::Service).await;
    let (status, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rules["items"], json!([]));
    let (status, changes) = get_json(&h.router, "/api/v1/changes").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changes["items"], json!([]));
}

#[tokio::test]
async fn makes_a_rule_and_writes_it_to_the_changes() {
    let h = harness(BackendMode::Service).await;
    let (status, rule) = post_rule(&h, &program_rule("chrome")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(rule["subject"]["program"], "chrome");
    assert_eq!(rule["enabled"], true);
    assert_eq!(rule["inEffect"], true);
    assert_eq!(rule["createdAt"], "2026-12-03T10:00:00Z");

    assert_eq!(rule_count(&h).await, 1);
    assert_eq!(change_texts(&h).await, ["Blocked chrome."]);
    let (_, body) = get_json(&h.router, "/api/v1/changes").await;
    assert_eq!(body["items"][0]["canUndo"], true);
    let (_, status) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(status["lastChangeId"], body["items"][0]["id"]);
}

#[tokio::test]
async fn cleans_up_the_name_of_a_program() {
    let h = harness(BackendMode::Service).await;
    let (status, rule) = post_rule(&h, &program_rule("  Chrome.EXE ")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(rule["subject"]["program"], "chrome");
}

#[tokio::test]
async fn says_when_a_rule_only_watches() {
    let h = harness(BackendMode::Service).await;
    let mut body = program_rule("chrome");
    body["mode"] = json!("watchOnly");
    let (status, rule) = post_rule(&h, &body).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(rule["mode"], "watchOnly");
    assert_eq!(
        change_texts(&h).await,
        ["Started watching chrome. Nothing is blocked yet."]
    );
}

#[tokio::test]
async fn refuses_a_program_that_windows_needs() {
    let h = harness(BackendMode::Service).await;
    for program in [
        "svchost",
        "lsass",
        "MsMpEng.exe",
        "spiderred-service",
        "Windows system",
        "Unknown program",
        "Protected program (needs admin)",
    ] {
        let (status, problem) = post_rule(&h, &program_rule(program)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{program}");
        assert_eq!(
            problem_type(&problem),
            "urn:spiderred:problem:protected",
            "{program}"
        );
    }
    assert_eq!(rule_count(&h).await, 0);
    assert!(change_texts(&h).await.is_empty());
}

#[tokio::test]
async fn says_too_big_and_not_bad_request_for_a_json_body_over_the_limit() {
    let h = harness(BackendMode::Service).await;
    let big = format!(r#"{{"subject":"{}"}}"#, "a".repeat(3 * 1024 * 1024));

    let response = send(
        &h.router,
        request("POST", "/api/v1/rules")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(big))
            .unwrap(),
    )
    .await;

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let problem = json_of(response).await;
    assert_eq!(problem["status"], 413);
}

#[tokio::test]
async fn refuses_rules_that_make_no_sense() {
    let h = harness(BackendMode::Service).await;
    let invalid = "urn:spiderred:problem:invalid-rule";

    let (status, problem) = post_rule(&h, &program_rule("a/b")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), invalid);

    let mut allow = program_rule("chrome");
    allow["action"] = json!("allow");
    let (status, problem) = post_rule(&h, &allow).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), invalid);

    let (status, problem) = post_rule(&h, &websites_rule(&[], None)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), invalid);

    let (status, problem) = post_rule(&h, &websites_rule(&["not a name"], None)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), invalid);

    let (status, problem) = post_rule(&h, &websites_rule(&["co.uk"], None)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "a public suffix");
    assert_eq!(problem_type(&problem), invalid);

    let (status, problem) = post_rule(&h, &websites_rule(&["example.com"], Some(999))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "unknown device");
    assert_eq!(problem_type(&problem), invalid);

    let mut past = program_rule("chrome");
    past["timing"] = json!({ "kind": "until", "until": "2026-12-03T09:00:00Z" });
    let (status, problem) = post_rule(&h, &past).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), invalid);

    let mut empty_week = program_rule("chrome");
    empty_week["timing"] =
        json!({ "kind": "weekly", "days": 0, "startMinute": 60, "endMinute": 120 });
    let (status, problem) = post_rule(&h, &empty_week).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), invalid);

    assert_eq!(rule_count(&h).await, 0);
}

#[tokio::test]
async fn refuses_unknown_fields_in_a_rule() {
    let h = harness(BackendMode::Service).await;
    let mut body = program_rule("chrome");
    body["extra"] = json!(1);
    let (status, _) = post_rule(&h, &body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn keeps_one_rule_for_each_program() {
    let h = harness(BackendMode::Service).await;
    post_rule(&h, &program_rule("chrome")).await;
    let (status, problem) = post_rule(&h, &program_rule("Chrome")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:invalid-rule");
    assert_eq!(rule_count(&h).await, 1);
}

#[tokio::test]
async fn cleans_up_the_websites_of_a_rule() {
    let h = harness(BackendMode::Service).await;
    let (status, rule) = post_rule(
        &h,
        &websites_rule(&["*.Ads.Example.com", "example.com", "example.com"], None),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    // A name below another name of the same rule is covered already.
    assert_eq!(rule["subject"]["names"], json!(["example.com"]));
    assert_eq!(change_texts(&h).await, ["Blocked example.com."]);
}

#[tokio::test]
async fn never_blocks_a_name_that_spiderred_or_windows_needs() {
    let h = harness(BackendMode::Service).await;
    let (status, problem) = post_rule(&h, &websites_rule(&["github.com"], None)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:protected");
}

#[tokio::test]
async fn names_what_a_rule_is_about_in_the_changes() {
    let h = harness(BackendMode::Service).await;
    post_rule(&h, &websites_rule(&["example.com", "example.org"], None)).await;
    assert_eq!(change_texts(&h).await, ["Blocked example.com and 1 more."]);
}

#[tokio::test]
async fn stops_at_the_most_rules_of_a_kind() {
    let h = harness(BackendMode::Service).await;
    let now: Timestamp = "2026-12-03T10:00:00Z".parse().unwrap();
    for number in 0..50 {
        h.store
            .create_rule(
                &CreateRuleRequest {
                    subject: RuleSubject::Program {
                        program: format!("program{number}"),
                    },
                    action: RuleAction::Block,
                    mode: RuleMode::Enforce,
                    timing: spiderred_core::api::RuleTiming::Always,
                },
                now,
                "Blocked a program.",
            )
            .unwrap();
    }
    let (status, problem) = post_rule(&h, &program_rule("one-more")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        problem_type(&problem),
        "urn:spiderred:problem:too-many-rules"
    );

    // Websites have their own room.
    let (status, _) = post_rule(&h, &websites_rule(&["example.com"], None)).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn says_when_a_rule_applies_by_its_timing() {
    let h = harness(BackendMode::Service).await;
    // 2026-12-03 is a Thursday. Every day from 09:00 to 11:00.
    let mut body = program_rule("chrome");
    body["timing"] = json!({ "kind": "weekly", "days": 127, "startMinute": 540, "endMinute": 660 });
    let (status, rule) = post_rule(&h, &body).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(rule["inEffect"], true);
    assert_eq!(change_texts(&h).await, ["Blocked chrome. On a schedule."]);

    h.move_clock_minutes(120);
    let (_, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert_eq!(rules["items"][0]["inEffect"], false, "12:00 is after 11:00");
    assert_eq!(rules["items"][0]["enabled"], true);

    let mut timer = program_rule("firefox");
    timer["timing"] = json!({ "kind": "until", "until": "2026-12-03T13:00:00Z" });
    let (_, rule) = post_rule(&h, &timer).await;
    assert_eq!(rule["inEffect"], true);
    h.move_clock_minutes(61);
    let (_, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert_eq!(rules["items"][0]["inEffect"], false, "the timer ran out");
}

#[tokio::test]
async fn changes_a_rule_and_says_what_changed() {
    let h = harness(BackendMode::Service).await;
    let (_, rule) = post_rule(&h, &program_rule("chrome")).await;
    let id = rule["id"].as_i64().unwrap();

    let (status, rule) = patch_rule(&h, id, &json!({ "enabled": false })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rule["enabled"], false);
    assert_eq!(rule["inEffect"], false);

    let (_, rule) = patch_rule(&h, id, &json!({ "enabled": true, "mode": "watchOnly" })).await;
    assert_eq!(rule["mode"], "watchOnly");
    assert_eq!(rule["inEffect"], true);

    patch_rule(&h, id, &json!({ "mode": "enforce" })).await;
    patch_rule(
        &h,
        id,
        &json!({ "timing": { "kind": "until", "until": "2026-12-03T12:00:00Z" } }),
    )
    .await;

    assert_eq!(
        change_texts(&h).await,
        [
            "Changed when the rule for chrome applies.",
            "Now blocking chrome for real.",
            "Changed the rule for chrome.",
            "Switched the rule for chrome off.",
            "Blocked chrome.",
        ]
    );
}

#[tokio::test]
async fn writes_nothing_when_a_change_changes_nothing() {
    let h = harness(BackendMode::Service).await;
    let (_, rule) = post_rule(&h, &program_rule("chrome")).await;
    let id = rule["id"].as_i64().unwrap();
    let (status, same) = patch_rule(&h, id, &json!({ "enabled": true, "mode": "enforce" })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(same, rule);
    let (status, same) = patch_rule(&h, id, &json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(same, rule);
    assert_eq!(change_texts(&h).await.len(), 1);
}

#[tokio::test]
async fn refuses_to_change_a_rule_that_is_not_there_or_to_a_bad_timing() {
    let h = harness(BackendMode::Service).await;
    let (status, problem) = patch_rule(&h, 77, &json!({ "enabled": false })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(problem["status"], 404);

    let (_, rule) = post_rule(&h, &program_rule("chrome")).await;
    let id = rule["id"].as_i64().unwrap();
    let (status, problem) = patch_rule(
        &h,
        id,
        &json!({ "timing": { "kind": "until", "until": "2020-01-01T00:00:00Z" } }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:invalid-rule");

    let (status, _) = patch_rule(&h, id, &json!({ "subject": { "kind": "program" } })).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the subject is fixed"
    );
}

#[tokio::test]
async fn removes_a_rule() {
    let h = harness(BackendMode::Service).await;
    let (_, rule) = post_rule(&h, &program_rule("chrome")).await;
    let id = rule["id"].as_i64().unwrap();

    let (status, body) = send_empty(&h.router, "DELETE", &format!("/api/v1/rules/{id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(body, Value::Null);
    assert_eq!(rule_count(&h).await, 0);
    assert_eq!(
        change_texts(&h).await,
        ["Removed the rule for chrome.", "Blocked chrome."]
    );

    let (status, _) = send_empty(&h.router, "DELETE", &format!("/api/v1/rules/{id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send_empty(&h.router, "DELETE", "/api/v1/rules/not-a-number").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn takes_back_a_new_rule() {
    let h = harness(BackendMode::Service).await;
    post_rule(&h, &program_rule("chrome")).await;
    let id = newest_change_id(&h).await;

    let (status, blocking) =
        send_empty(&h.router, "POST", &format!("/api/v1/changes/{id}/undo")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(blocking["lastChangeId"].is_null(), "the undo has no undo");
    assert_eq!(rule_count(&h).await, 0);
    assert_eq!(
        change_texts(&h).await,
        ["Undid: Blocked chrome.", "Blocked chrome."]
    );

    // The same change cannot be undone twice.
    let (status, problem) =
        send_empty(&h.router, "POST", &format!("/api/v1/changes/{id}/undo")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:cannot-undo");
}

#[tokio::test]
async fn takes_back_a_removed_rule_with_the_same_settings() {
    let h = harness(BackendMode::Service).await;
    let mut body = program_rule("chrome");
    body["mode"] = json!("watchOnly");
    let (_, rule) = post_rule(&h, &body).await;
    let id = rule["id"].as_i64().unwrap();
    send_empty(&h.router, "DELETE", &format!("/api/v1/rules/{id}")).await;

    let change = newest_change_id(&h).await;
    let (status, _) =
        send_empty(&h.router, "POST", &format!("/api/v1/changes/{change}/undo")).await;
    assert_eq!(status, StatusCode::OK);
    let (_, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert_eq!(rules["items"].as_array().unwrap().len(), 1);
    assert_eq!(rules["items"][0]["id"], id);
    assert_eq!(rules["items"][0]["mode"], "watchOnly");
    assert_eq!(rules["items"][0]["subject"]["program"], "chrome");
}

#[tokio::test]
async fn takes_back_an_edit() {
    let h = harness(BackendMode::Service).await;
    let (_, rule) = post_rule(&h, &program_rule("chrome")).await;
    let id = rule["id"].as_i64().unwrap();
    patch_rule(&h, id, &json!({ "enabled": false })).await;

    let change = newest_change_id(&h).await;
    send_empty(&h.router, "POST", &format!("/api/v1/changes/{change}/undo")).await;
    let (_, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert_eq!(rules["items"][0]["enabled"], true);
}

#[tokio::test]
async fn undoes_only_the_newest_change() {
    let h = harness(BackendMode::Service).await;
    post_rule(&h, &program_rule("chrome")).await;
    let older = newest_change_id(&h).await;
    post_rule(&h, &program_rule("firefox")).await;

    let (status, problem) =
        send_empty(&h.router, "POST", &format!("/api/v1/changes/{older}/undo")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:cannot-undo");
    assert_eq!(rule_count(&h).await, 2);

    let (_, body) = get_json(&h.router, "/api/v1/changes").await;
    assert_eq!(body["items"][0]["canUndo"], true);
    assert_eq!(body["items"][1]["canUndo"], false);
}

#[tokio::test]
async fn cannot_undo_a_pause_and_does_not_know_a_change_that_is_not_there() {
    let h = harness(BackendMode::Service).await;
    send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "oneHour" }),
    )
    .await;
    let id = newest_change_id(&h).await;
    let (status, problem) =
        send_empty(&h.router, "POST", &format!("/api/v1/changes/{id}/undo")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:cannot-undo");

    let (status, _) = send_empty(&h.router, "POST", "/api/v1/changes/9999/undo").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn lets_only_an_administrator_change_rules() {
    let h = harness(BackendMode::Service).await;
    let (_, rule) = post_rule(&h, &program_rule("chrome")).await;
    let id = rule["id"].as_i64().unwrap();
    let change = newest_change_id(&h).await;

    h.source.set_caller_rights(CallerRights::Standard);
    let needs_admin = "urn:spiderred:problem:needs-admin";
    let (status, problem) = post_rule(&h, &program_rule("firefox")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(problem_type(&problem), needs_admin);
    let (status, _) = patch_rule(&h, id, &json!({ "enabled": false })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send_empty(&h.router, "DELETE", &format!("/api/v1/rules/{id}")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) =
        send_empty(&h.router, "POST", &format!("/api/v1/changes/{change}/undo")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Reading is open to everyone who can reach the app.
    assert_eq!(rule_count(&h).await, 1);
    let (status, _) = get_json(&h.router, "/api/v1/changes").await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_json(&h.router, "/api/v1/rules/preview?program=chrome").await;
    assert_eq!(status, StatusCode::OK);
    let (_, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert_eq!(rules["items"][0]["enabled"], true, "nothing was changed");
}

#[tokio::test]
async fn needs_the_helper_to_change_rules_but_not_to_read_them() {
    let h = harness(BackendMode::InProcess).await;
    let (status, problem) = post_rule(&h, &program_rule("chrome")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        problem_type(&problem),
        "urn:spiderred:problem:needs-service"
    );
    let (status, _) = send_empty(&h.router, "DELETE", "/api/v1/rules/1").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rules["items"], json!([]));
}

fn day(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn phone() -> MacAddress {
    MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01])
}

#[tokio::test]
async fn previews_what_a_program_did_in_the_last_week() {
    let h = harness(BackendMode::Service).await;
    let mut buffer = HistoryBuffer::new();
    for (minute, received) in [
        ("2026-12-01T10:05:10Z", 1_000),
        ("2026-12-02T10:05:10Z", 500),
    ] {
        let when = day(minute);
        buffer.add_watch(when, Duration::from_secs(10));
        buffer.add_pc(
            when,
            Duration::from_secs(10),
            &[PcUse {
                program: "chrome",
                website: Some("example.com"),
                internet: true,
                received,
                sent: 0,
            }],
        );
    }
    // Older than a week: not counted.
    let old = day("2026-11-20T10:05:10Z");
    buffer.add_watch(old, Duration::from_secs(10));
    buffer.add_pc(
        old,
        Duration::from_secs(10),
        &[PcUse {
            program: "chrome",
            website: None,
            internet: true,
            received: 99_999,
            sent: 0,
        }],
    );
    h.store
        .record_history(&buffer.drain(&TimeZone::UTC))
        .unwrap();

    let (status, preview) = get_json(&h.router, "/api/v1/rules/preview?program=Chrome").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview["bytesLastWeek"], 1_500);
    assert_eq!(preview["daysSeen"], 2);
    assert!(preview["lookupsLastWeek"].is_null());

    let (_, nothing) = get_json(&h.router, "/api/v1/rules/preview?program=firefox").await;
    assert_eq!(nothing["bytesLastWeek"], 0);
    assert_eq!(nothing["daysSeen"], 0);
}

#[tokio::test]
async fn previews_how_often_websites_were_asked_for() {
    let h = harness(BackendMode::Service).await;
    h.store
        .record_sightings(
            &[Sighting {
                mac: phone(),
                ips: vec!["192.168.1.20".parse().unwrap()],
                confirmed: true,
                is_this_pc: false,
            }],
            day("2026-12-01T00:00:00Z"),
        )
        .unwrap();
    let device = h.store.list_devices().unwrap()[0].id;

    // The sensor was off: SpiderRed cannot say how often, and does not say zero.
    let (_, unknown) = get_json(&h.router, "/api/v1/rules/preview?names=example.com").await;
    assert!(unknown["lookupsLastWeek"].is_null());
    assert!(unknown["bytesLastWeek"].is_null());

    let mut buffer = HistoryBuffer::new();
    buffer.add_lookups(
        day("2026-12-02T10:05:10Z"),
        Duration::from_secs(60),
        7,
        0,
        &[
            DeviceLookup {
                device,
                name: "ads.example.com",
                count: 3,
                blocked: 0,
            },
            DeviceLookup {
                device,
                name: "example.org",
                count: 4,
                blocked: 0,
            },
        ],
    );
    h.store
        .record_history(&buffer.drain(&TimeZone::UTC))
        .unwrap();

    let (_, preview) = get_json(&h.router, "/api/v1/rules/preview?names=example.com").await;
    assert_eq!(
        preview["lookupsLastWeek"], 3,
        "a name covers the names below it"
    );
    assert_eq!(preview["daysSeen"], 1);

    let (_, other) = get_json(
        &h.router,
        &format!(
            "/api/v1/rules/preview?names=example.com&deviceId={}",
            device.0 + 1
        ),
    )
    .await;
    assert_eq!(other["lookupsLastWeek"], 0);
    let (_, same) = get_json(
        &h.router,
        &format!(
            "/api/v1/rules/preview?names=example.com,example.org&deviceId={}",
            device.0
        ),
    )
    .await;
    assert_eq!(same["lookupsLastWeek"], 7);
}

#[tokio::test]
async fn refuses_to_preview_what_cannot_be_asked() {
    let h = harness(BackendMode::Service).await;
    let (status, _) = get_json(&h.router, "/api/v1/rules/preview").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = get_json(
        &h.router,
        "/api/v1/rules/preview?program=chrome&names=example.com",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = get_json(&h.router, "/api/v1/rules/preview?other=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, problem) = get_json(&h.router, "/api/v1/rules/preview?program=svchost").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:protected");
    let (status, problem) = get_json(&h.router, "/api/v1/rules/preview?names=not%20a%20name").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem_type(&problem), "urn:spiderred:problem:invalid-rule");
}

#[tokio::test]
async fn needs_the_token_for_every_rule_route() {
    let h = harness(BackendMode::Service).await;
    for (method, path) in [
        ("GET", "/api/v1/rules"),
        ("POST", "/api/v1/rules"),
        ("GET", "/api/v1/rules/preview?program=chrome"),
        ("PATCH", "/api/v1/rules/1"),
        ("DELETE", "/api/v1/rules/1"),
        ("GET", "/api/v1/changes"),
        ("POST", "/api/v1/changes/1/undo"),
    ] {
        let response = harness_support::send(
            &h.router,
            axum::http::Request::builder()
                .method(method)
                .uri(path)
                .header(axum::http::header::HOST, harness_support::ADDR)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
    }
}
