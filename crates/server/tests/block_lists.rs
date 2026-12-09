//! Block lists (ADR-033): a list comes in as text, the name server blocks what it names, and
//! every way it can be refused. With a fake operating system, a fake name server on loopback and
//! a clock that a test moves by hand.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::Ipv4Addr;
use std::sync::atomic::Ordering;

use axum::body::Body;
use axum::http::{StatusCode, header};
use jiff::Timestamp;
use serde_json::{Value, json};
use spiderred_core::api::BackendMode;
use spiderred_core::blocklists::MAX_LIST_BYTES;
use spiderred_core::net_source::CallerRights;
use spiderred_store::CopyCounts;

#[path = "support/harness.rs"]
mod harness_support;
#[path = "support/name_server.rs"]
mod name_server_support;

use harness_support::{get_json, json_of, request, send, send_json};
use name_server_support::{Harness, address_of, ask, harness, lookup};

const STEVENBLACK: &str = "stevenblack";
const HAGEZI: &str = "hagezi-light";

/// What the name server says for a name that nothing blocks.
const PASSED: Option<Ipv4Addr> = Some(Ipv4Addr::new(93, 184, 216, 34));
/// What it says for a blocked name.
const BLOCKED: Option<Ipv4Addr> = Some(Ipv4Addr::UNSPECIFIED);

/// A small list: one name with everything below it, one name on its own line in the hosts
/// style, and one name that is let through.
const LIST: &str = "# a test list\n\
                    0.0.0.0 ads.example.com\n\
                    ||tracker.example.net^\n\
                    ||example.org^\n\
                    @@||ok.example.org^\n";

async fn upload_as(
    h: &Harness,
    id: &str,
    content_type: Option<&str>,
    body: Vec<u8>,
) -> (StatusCode, Value) {
    let mut builder = request("POST", &format!("/api/v1/block-lists/{id}/upload"));
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    let response = send(&h.router, builder.body(Body::from(body)).unwrap()).await;
    let status = response.status();
    (status, json_of(response).await)
}

async fn upload(h: &Harness, id: &str, text: &str) -> (StatusCode, Value) {
    upload_as(h, id, Some("text/plain"), text.as_bytes().to_vec()).await
}

async fn patch_list(h: &Harness, id: &str, body: &Value) -> (StatusCode, Value) {
    send_json(
        &h.router,
        "PATCH",
        &format!("/api/v1/block-lists/{id}"),
        body,
    )
    .await
}

async fn list_json(h: &Harness, id: &str) -> Value {
    let (status, lists) = get_json(&h.router, "/api/v1/block-lists").await;
    assert_eq!(status, StatusCode::OK);
    lists["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|list| list["id"] == id)
        .unwrap()
        .clone()
}

/// Switches a list on, gives it `LIST` and lets the Blocker take it.
async fn use_list(h: &mut Harness, id: &str, watch_only: bool) {
    let (status, body) =
        patch_list(h, id, &json!({ "enabled": true, "watchOnly": watch_only })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = upload(h, id, LIST).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    h.settle().await;
}

async fn answer(h: &Harness, id: u16, name: &str) -> Option<Ipv4Addr> {
    address_of(&ask(h.sensor_port(), &lookup(id, name, 1)).await)
}

#[tokio::test]
async fn reads_a_copy_again_after_a_minute_when_it_could_not_be_read() {
    let mut h = harness().await;
    let (status, _) = patch_list(&h, STEVENBLACK, &json!({ "enabled": true })).await;
    assert_eq!(status, StatusCode::OK);
    let at = Timestamp::from_millisecond(h.now_ms.load(Ordering::SeqCst)).unwrap();
    let counts = CopyCounts {
        names: 1,
        exceptions: 0,
        skipped: 0,
    };
    // A copy that cannot be used, as when the file was locked while it was read.
    h.store
        .save_block_list(STEVENBLACK, "<html>not a list</html>", counts, at)
        .unwrap();
    h.settle().await;
    assert_eq!(answer(&h, 1, "ads.example.com").await, PASSED);

    // The same copy, readable now.
    h.store
        .save_block_list(STEVENBLACK, LIST, counts, at)
        .unwrap();
    h.settle().await;
    assert_eq!(
        answer(&h, 2, "ads.example.com").await,
        PASSED,
        "it waits a minute"
    );

    h.move_clock_seconds(61);
    h.settle().await;
    assert_eq!(answer(&h, 3, "ads.example.com").await, BLOCKED);
}

#[tokio::test]
async fn lists_the_whole_catalog_switched_off_and_waiting_for_a_copy() {
    let h = harness().await;
    let (status, lists) = get_json(&h.router, "/api/v1/block-lists").await;
    assert_eq!(status, StatusCode::OK);
    let items = lists["items"].as_array().unwrap();
    let ids: Vec<&str> = items
        .iter()
        .map(|list| list["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["stevenblack", "hagezi-light", "adguard-dns"]);
    for list in items {
        assert_eq!(list["enabled"], false);
        assert_eq!(list["watchOnly"], false);
        assert_eq!(list["state"], "waitingForDownload");
        assert_eq!(list["updatedAt"], Value::Null);
        assert_eq!(list["nameCount"], 0);
        assert!(!list["title"].as_str().unwrap().is_empty());
        assert!(!list["license"].as_str().unwrap().is_empty());
    }
}

#[tokio::test]
async fn keeps_a_copy_and_says_how_big_it_is() {
    let h = harness().await;
    let (status, list) = upload(&h, STEVENBLACK, LIST).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["state"], "ready");
    assert_eq!(list["nameCount"], 3);
    assert_eq!(list["exceptionCount"], 1);
    assert!(list["updatedAt"].is_string());
    // Sending a copy does not switch the list on.
    assert_eq!(list["enabled"], false);
    assert_eq!(list_json(&h, STEVENBLACK).await["nameCount"], 3);
}

#[tokio::test]
async fn calls_a_copy_old_after_thirty_days() {
    let h = harness().await;
    upload(&h, STEVENBLACK, LIST).await;
    h.move_clock_seconds(29 * 86_400);
    assert_eq!(list_json(&h, STEVENBLACK).await["state"], "ready");
    h.move_clock_seconds(2 * 86_400);
    assert_eq!(list_json(&h, STEVENBLACK).await["state"], "old");
}

#[tokio::test]
async fn blocks_the_names_of_a_list_that_is_switched_on() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;

    assert_eq!(answer(&h, 1, "ads.example.com").await, BLOCKED);
    assert_eq!(answer(&h, 2, "tracker.example.net").await, BLOCKED);
    // A name covers every name below it.
    assert_eq!(answer(&h, 3, "www.example.org").await, BLOCKED);
    assert_eq!(answer(&h, 4, "fine.example.com").await, PASSED);
}

#[tokio::test]
async fn lets_through_a_name_that_the_list_frees_itself() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    assert_eq!(answer(&h, 1, "www.ok.example.org").await, PASSED);
}

#[tokio::test]
async fn blocks_nothing_while_no_copy_has_come() {
    let mut h = harness().await;
    patch_list(&h, STEVENBLACK, &json!({ "enabled": true })).await;
    h.settle().await;
    assert_eq!(answer(&h, 1, "ads.example.com").await, PASSED);
    let list = list_json(&h, STEVENBLACK).await;
    assert_eq!(list["enabled"], true);
    assert_eq!(list["state"], "waitingForDownload");
}

#[tokio::test]
async fn blocks_nothing_from_a_copy_that_is_not_switched_on() {
    let mut h = harness().await;
    upload(&h, STEVENBLACK, LIST).await;
    h.settle().await;
    assert_eq!(answer(&h, 1, "ads.example.com").await, PASSED);
}

#[tokio::test]
async fn only_counts_what_a_watched_list_would_have_blocked() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, true).await;

    for index in 0..3 {
        assert_eq!(answer(&h, index, "ads.example.com").await, PASSED);
    }
    h.move_clock_seconds(61);
    h.settle().await;

    let list = list_json(&h, STEVENBLACK).await;
    assert_eq!(list["wouldBlockLookups"], 3);
    assert_eq!(list["blockedLookups"], 0);
}

#[tokio::test]
async fn counts_what_a_list_blocked_once_a_minute() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    for index in 0..4 {
        assert_eq!(answer(&h, index, "ads.example.com").await, BLOCKED);
    }

    h.settle().await;
    assert_eq!(
        list_json(&h, STEVENBLACK).await["blockedLookups"],
        0,
        "not written yet"
    );
    h.move_clock_seconds(61);
    h.settle().await;
    assert_eq!(list_json(&h, STEVENBLACK).await["blockedLookups"], 4);

    // The next minute adds to it and does not count the same lookups twice.
    answer(&h, 9, "ads.example.com").await;
    h.move_clock_seconds(61);
    h.settle().await;
    assert_eq!(list_json(&h, STEVENBLACK).await["blockedLookups"], 5);
}

#[tokio::test]
async fn counts_each_list_on_its_own() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    patch_list(&h, HAGEZI, &json!({ "enabled": true })).await;
    upload(
        &h,
        HAGEZI,
        "||other.example.net^\n0.0.0.0 more.example.net\n",
    )
    .await;
    h.settle().await;

    answer(&h, 1, "ads.example.com").await;
    answer(&h, 2, "other.example.net").await;
    answer(&h, 3, "other.example.net").await;
    h.move_clock_seconds(61);
    h.settle().await;

    assert_eq!(list_json(&h, STEVENBLACK).await["blockedLookups"], 1);
    assert_eq!(list_json(&h, HAGEZI).await["blockedLookups"], 2);
}

#[tokio::test]
async fn lets_an_allow_rule_free_a_name_that_a_list_blocks() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    let (status, rule) = send_json(
        &h.router,
        "POST",
        "/api/v1/rules",
        &json!({
            "subject": { "kind": "websites", "names": ["ads.example.com"], "deviceId": null },
            "action": "allow",
            "mode": "enforce",
            "timing": { "kind": "always" },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rule}");
    h.settle().await;

    assert_eq!(answer(&h, 1, "ads.example.com").await, PASSED);
    assert_eq!(answer(&h, 2, "tracker.example.net").await, BLOCKED);
}

#[tokio::test]
async fn stops_blocking_when_the_list_is_switched_off_and_starts_again_when_it_is_on() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    assert_eq!(answer(&h, 1, "ads.example.com").await, BLOCKED);

    patch_list(&h, STEVENBLACK, &json!({ "enabled": false })).await;
    h.settle().await;
    assert_eq!(answer(&h, 2, "ads.example.com").await, PASSED);

    patch_list(&h, STEVENBLACK, &json!({ "enabled": true })).await;
    h.settle().await;
    assert_eq!(answer(&h, 3, "ads.example.com").await, BLOCKED);
}

#[tokio::test]
async fn stops_blocking_when_the_list_only_watches_from_now_on() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    patch_list(&h, STEVENBLACK, &json!({ "watchOnly": true })).await;
    h.settle().await;
    assert_eq!(answer(&h, 1, "ads.example.com").await, PASSED);
}

#[tokio::test]
async fn stops_blocking_while_blocking_is_paused_and_starts_again_after() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;

    let (status, _) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "oneHour" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;
    assert_eq!(answer(&h, 1, "ads.example.com").await, PASSED);

    let (status, _) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "resume" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;
    assert_eq!(answer(&h, 2, "ads.example.com").await, BLOCKED);
}

#[tokio::test]
async fn takes_a_new_copy_in_place_of_the_old_one() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    assert_eq!(answer(&h, 1, "ads.example.com").await, BLOCKED);

    // The copy is told apart by its time, so a copy that comes in the same millisecond would not
    // be read again. A real one comes days later.
    h.move_clock_seconds(60);
    let (status, _) = upload(&h, STEVENBLACK, "||newer.example.net^\n").await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;

    assert_eq!(answer(&h, 2, "ads.example.com").await, PASSED);
    assert_eq!(answer(&h, 3, "newer.example.net").await, BLOCKED);
    assert_eq!(list_json(&h, STEVENBLACK).await["nameCount"], 1);
}

#[tokio::test]
async fn keeps_the_old_copy_when_a_bad_one_comes() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    h.move_clock_seconds(60);

    let (status, problem) = upload(&h, STEVENBLACK, "<html><body>Not found</body></html>\n").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    assert_eq!(
        problem["type"], "urn:spiderred:problem:list-unusable",
        "{problem}"
    );
    assert!(!problem["detail"].as_str().unwrap().is_empty());
    h.settle().await;

    assert_eq!(answer(&h, 1, "ads.example.com").await, BLOCKED);
    assert_eq!(list_json(&h, STEVENBLACK).await["nameCount"], 3);
}

#[tokio::test]
async fn refuses_a_list_without_a_single_name() {
    let h = harness().await;
    let (status, problem) = upload(&h, STEVENBLACK, "# nothing here\n\n").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    assert_eq!(
        list_json(&h, STEVENBLACK).await["state"],
        "waitingForDownload"
    );
}

#[tokio::test]
async fn refuses_a_body_that_is_not_plain_text() {
    let h = harness().await;
    let (status, problem) = upload_as(
        &h,
        STEVENBLACK,
        Some("application/json"),
        LIST.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{problem}");
    let (status, _) = upload_as(&h, STEVENBLACK, None, LIST.as_bytes().to_vec()).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(
        list_json(&h, STEVENBLACK).await["state"],
        "waitingForDownload"
    );
}

#[tokio::test]
async fn takes_plain_text_with_a_character_set() {
    let h = harness().await;
    let (status, body) = upload_as(
        &h,
        STEVENBLACK,
        Some("text/plain; charset=utf-8"),
        LIST.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn refuses_a_list_over_sixteen_megabytes() {
    let h = harness().await;
    let big = vec![b'a'; MAX_LIST_BYTES + 1];
    let (status, problem) = upload_as(&h, STEVENBLACK, Some("text/plain"), big).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{problem}");
    assert_eq!(
        list_json(&h, STEVENBLACK).await["state"],
        "waitingForDownload"
    );
}

#[tokio::test]
async fn knows_no_list_that_is_not_in_the_catalog() {
    let h = harness().await;
    let (status, _) = upload(&h, "my-own-list", LIST).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = patch_list(&h, "my-own-list", &json!({ "enabled": true })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn refuses_a_change_from_someone_who_is_not_an_administrator() {
    let h = harness().await;
    h.source.set_caller_rights(CallerRights::Standard);

    let (status, problem) = patch_list(&h, STEVENBLACK, &json!({ "enabled": true })).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_eq!(problem["type"], "urn:spiderred:problem:needs-admin");
    let (status, problem) = upload(&h, STEVENBLACK, LIST).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_eq!(problem["type"], "urn:spiderred:problem:needs-admin");

    // Reading is open to everyone.
    let (status, _) = get_json(&h.router, "/api/v1/block-lists").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_json(&h, STEVENBLACK).await["enabled"], false);
}

#[tokio::test]
async fn does_not_read_the_body_of_someone_who_may_not_send_it() {
    let h = harness().await;
    h.source.set_caller_rights(CallerRights::Standard);
    let big = vec![b'a'; MAX_LIST_BYTES + 1];
    let (status, _) = upload_as(&h, STEVENBLACK, Some("text/plain"), big).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "no 413 before the 403");
}

#[tokio::test]
async fn needs_the_background_helper_for_a_change() {
    let h = harness_support::harness(BackendMode::InProcess).await;
    let (status, problem) = send_json(
        &h.router,
        "PATCH",
        &format!("/api/v1/block-lists/{STEVENBLACK}"),
        &json!({ "enabled": true }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    assert_eq!(problem["type"], "urn:spiderred:problem:needs-service");

    let response = send(
        &h.router,
        request("POST", &format!("/api/v1/block-lists/{STEVENBLACK}/upload"))
            .header(header::CONTENT_TYPE, "text/plain")
            .body(Body::from(LIST))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // The lists can still be looked at.
    let (status, lists) = get_json(&h.router, "/api/v1/block-lists").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lists["items"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn refuses_a_field_it_does_not_know() {
    let h = harness().await;
    let (status, _) = patch_list(
        &h,
        STEVENBLACK,
        &json!({ "url": "https://example.com/list" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn writes_a_change_that_cannot_be_undone_for_each_switch() {
    let h = harness().await;
    patch_list(&h, STEVENBLACK, &json!({ "enabled": true })).await;
    patch_list(&h, STEVENBLACK, &json!({ "watchOnly": true })).await;
    // Nothing differs, so nothing is written.
    patch_list(&h, STEVENBLACK, &json!({ "enabled": true })).await;

    let (_, changes) = get_json(&h.router, "/api/v1/changes").await;
    let items = changes["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{changes}");
    assert!(items[0]["text"].as_str().unwrap().contains("only watches"));
    assert!(
        items[1]["text"]
            .as_str()
            .unwrap()
            .starts_with("Switched on the list")
    );
    assert!(items.iter().all(|change| change["canUndo"] == false));
}

#[tokio::test]
async fn never_asks_the_name_server_for_a_name_a_list_blocks() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    let before = h.upstream.asked();
    answer(&h, 1, "ads.example.com").await;
    answer(&h, 2, "tracker.example.net").await;
    assert_eq!(
        h.upstream.asked(),
        before,
        "a blocked name is never asked for"
    );
    answer(&h, 3, "fine.example.com").await;
    assert_eq!(h.upstream.asked(), before + 1);
}
