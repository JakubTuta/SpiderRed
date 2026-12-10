//! Block lists (ADR-033): the service downloads the lists that are switched on, the name server
//! blocks what they name, and every way a download can go wrong. With a fake operating system, a
//! fake name server on loopback, a fake web and a clock that a test moves by hand.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::http::StatusCode;
use jiff::Timestamp;
use serde_json::{Value, json};
use spiderred_core::api::BackendMode;
use spiderred_core::blocklists::{self, MAX_LIST_BYTES, SOURCES};
use spiderred_core::https_fetch::FetchError;
use spiderred_core::net_source::CallerRights;
use spiderred_store::CopyCounts;

#[path = "support/harness.rs"]
mod harness_support;
#[path = "support/name_server.rs"]
mod name_server_support;

use harness_support::{get_json, send_json};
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

/// The address a list is downloaded from.
fn url_of(id: &str) -> &'static str {
    blocklists::source(id).unwrap().url
}

/// Makes the fake web serve `text` as the list.
fn serve(h: &Harness, id: &str, text: &str) {
    h.fetch.set_answer(url_of(id), Ok(text.as_bytes().to_vec()));
}

/// What the service says about its downloads.
async fn refresh_json(h: &Harness) -> Value {
    let (status, lists) = get_json(&h.router, "/api/v1/block-lists").await;
    assert_eq!(status, StatusCode::OK);
    lists["refresh"].clone()
}

/// `POST /api/v1/block-lists/refresh`.
async fn refresh(router: &axum::Router, force: bool) -> (StatusCode, Value) {
    send_json(
        router,
        "POST",
        "/api/v1/block-lists/refresh",
        &json!({ "force": force }),
    )
    .await
}

async fn switch_on(h: &Harness, id: &str) {
    let (status, body) = patch_list(h, id, &json!({ "enabled": true })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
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

/// Switches a list on, lets the service download `LIST` for it and lets the Blocker take it.
async fn use_list(h: &mut Harness, id: &str, watch_only: bool) {
    let (status, body) =
        patch_list(h, id, &json!({ "enabled": true, "watchOnly": watch_only })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    serve(h, id, LIST);
    h.app.fetch_lists_now(false).await;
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
    let mut h = harness().await;
    switch_on(&h, STEVENBLACK).await;
    serve(&h, STEVENBLACK, LIST);

    h.app.fetch_lists_now(false).await;

    let list = list_json(&h, STEVENBLACK).await;
    assert_eq!(list["state"], "ready");
    assert_eq!(list["nameCount"], 3);
    assert_eq!(list["exceptionCount"], 1);
    assert!(list["updatedAt"].is_string());
    assert_eq!(list["enabled"], true);
}

#[tokio::test]
async fn calls_a_copy_old_after_thirty_days() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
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
    use_list(&mut h, STEVENBLACK, false).await;
    assert_eq!(answer(&h, 1, "ads.example.com").await, BLOCKED);

    let (status, _) = patch_list(&h, STEVENBLACK, &json!({ "enabled": false })).await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;

    assert_eq!(answer(&h, 2, "ads.example.com").await, PASSED);
    assert_eq!(list_json(&h, STEVENBLACK).await["state"], "ready");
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
    switch_on(&h, HAGEZI).await;
    serve(
        &h,
        HAGEZI,
        "||other.example.net^\n0.0.0.0 more.example.net\n",
    );
    h.app.fetch_lists_now(false).await;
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

    // A copy is replaced when it is a week old.
    h.move_clock_seconds(8 * 86_400);
    serve(&h, STEVENBLACK, "||newer.example.net^\n");
    h.app.fetch_lists_now(false).await;
    h.settle().await;

    assert_eq!(answer(&h, 2, "ads.example.com").await, PASSED);
    assert_eq!(answer(&h, 3, "newer.example.net").await, BLOCKED);
    assert_eq!(list_json(&h, STEVENBLACK).await["nameCount"], 1);
}

#[tokio::test]
async fn keeps_the_old_copy_when_a_bad_one_comes() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    h.move_clock_seconds(8 * 86_400);
    serve(&h, STEVENBLACK, "<html><body>Not found</body></html>\n");

    h.app.fetch_lists_now(false).await;
    h.settle().await;

    let refresh = refresh_json(&h).await;
    let problems = refresh["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1, "{refresh}");
    assert_eq!(problems[0]["id"], STEVENBLACK);
    assert!(
        problems[0]["message"]
            .as_str()
            .unwrap()
            .contains("does not look like a block list"),
        "{refresh}"
    );
    assert_eq!(answer(&h, 1, "ads.example.com").await, BLOCKED);
    assert_eq!(list_json(&h, STEVENBLACK).await["nameCount"], 3);
}

#[tokio::test]
async fn keeps_nothing_from_a_list_without_a_single_name() {
    let mut h = harness().await;
    switch_on(&h, STEVENBLACK).await;
    serve(&h, STEVENBLACK, "# nothing here\n\n");

    h.app.fetch_lists_now(false).await;

    assert_eq!(
        refresh_json(&h).await["problems"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        list_json(&h, STEVENBLACK).await["state"],
        "waitingForDownload"
    );
}

#[tokio::test]
async fn refuses_a_list_over_sixteen_megabytes() {
    let mut h = harness().await;
    switch_on(&h, STEVENBLACK).await;
    h.fetch
        .set_answer(url_of(STEVENBLACK), Ok(vec![b'a'; MAX_LIST_BYTES + 1]));

    h.app.fetch_lists_now(false).await;

    let refresh = refresh_json(&h).await;
    assert!(
        refresh["problems"][0]["message"]
            .as_str()
            .unwrap()
            .contains("bigger than SpiderRed takes"),
        "{refresh}"
    );
    assert_eq!(
        list_json(&h, STEVENBLACK).await["state"],
        "waitingForDownload"
    );
}

#[tokio::test]
async fn knows_no_list_that_is_not_in_the_catalog() {
    let h = harness().await;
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
    let (status, problem) = refresh(&h.router, false).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_eq!(problem["type"], "urn:spiderred:problem:needs-admin");

    // Reading is open to everyone.
    let (status, _) = get_json(&h.router, "/api/v1/block-lists").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_json(&h, STEVENBLACK).await["enabled"], false);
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

    let (status, problem) = refresh(&h.router, true).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    assert_eq!(problem["type"], "urn:spiderred:problem:needs-service");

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
async fn writes_a_change_for_each_switch_and_offers_to_undo_the_newest() {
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
    assert_eq!(items[0]["canUndo"], true);
    assert_eq!(items[1]["canUndo"], false, "only the newest one is offered");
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

#[tokio::test]
async fn downloads_only_the_lists_that_are_switched_on() {
    let mut h = harness().await;
    switch_on(&h, HAGEZI).await;
    serve(&h, STEVENBLACK, LIST);
    serve(&h, HAGEZI, LIST);

    h.app.fetch_lists_now(false).await;

    assert_eq!(h.fetch.requests(), [url_of(HAGEZI)]);
    assert_eq!(list_json(&h, HAGEZI).await["state"], "ready");
    assert_eq!(
        list_json(&h, STEVENBLACK).await["state"],
        "waitingForDownload"
    );
}

#[tokio::test]
async fn only_ever_calls_the_https_addresses_of_the_catalog() {
    let mut h = harness().await;
    for source in SOURCES {
        switch_on(&h, source.id).await;
        serve(&h, source.id, LIST);
    }

    h.app.fetch_lists_now(true).await;

    let mut asked = h.fetch.requests();
    asked.sort();
    let mut catalog: Vec<String> = SOURCES.iter().map(|source| source.url.to_owned()).collect();
    catalog.sort();
    assert_eq!(asked, catalog);
    assert!(
        asked.iter().all(|url| url.starts_with("https://")),
        "{asked:?}"
    );
}

#[tokio::test]
async fn leaves_a_copy_alone_until_it_is_a_week_old() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;
    assert_eq!(h.fetch.requests().len(), 1);

    h.move_clock_seconds(6 * 86_400);
    h.app.fetch_lists_now(false).await;
    assert_eq!(h.fetch.requests().len(), 1, "a copy of six days is fresh");

    h.move_clock_seconds(2 * 86_400);
    h.app.fetch_lists_now(false).await;
    assert_eq!(h.fetch.requests().len(), 2, "a copy of eight days is due");
}

#[tokio::test]
async fn downloads_a_fresh_copy_again_when_asked_to_force_it() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;

    h.app.fetch_lists_now(true).await;

    assert_eq!(h.fetch.requests().len(), 2);
}

#[tokio::test]
async fn says_what_went_wrong_for_each_list_and_goes_on_with_the_others() {
    let mut h = harness().await;
    switch_on(&h, STEVENBLACK).await;
    switch_on(&h, HAGEZI).await;
    switch_on(&h, "adguard-dns").await;
    // No answer for the first, an error page for the second, a good list for the third.
    h.fetch
        .set_answer(url_of(STEVENBLACK), Err(FetchError::Unreachable));
    h.fetch
        .set_answer(url_of(HAGEZI), Err(FetchError::Status(404)));
    serve(&h, "adguard-dns", LIST);

    h.app.fetch_lists_now(false).await;

    let refresh = refresh_json(&h).await;
    assert_eq!(refresh["working"], false);
    assert!(refresh["lastLookedAt"].is_string());
    let problems = refresh["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 2, "{refresh}");
    assert_eq!(problems[0]["id"], STEVENBLACK);
    assert!(
        problems[0]["message"]
            .as_str()
            .unwrap()
            .contains("Your internet may be down")
    );
    assert_eq!(problems[1]["id"], HAGEZI);
    assert!(
        problems[1]["message"]
            .as_str()
            .unwrap()
            .contains("did not give us the list")
    );
    assert_eq!(list_json(&h, "adguard-dns").await["state"], "ready");
}

#[tokio::test]
async fn clears_the_problems_when_the_next_look_goes_well() {
    let mut h = harness().await;
    switch_on(&h, STEVENBLACK).await;
    h.app.fetch_lists_now(false).await;
    assert_eq!(
        refresh_json(&h).await["problems"].as_array().unwrap().len(),
        1
    );

    serve(&h, STEVENBLACK, LIST);
    h.app.fetch_lists_now(false).await;

    assert!(
        refresh_json(&h).await["problems"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn starts_a_download_when_a_list_is_switched_on_and_says_it_is_working() {
    let mut h = harness().await;
    assert_eq!(refresh_json(&h).await["working"], false);

    switch_on(&h, STEVENBLACK).await;
    assert_eq!(refresh_json(&h).await["working"], true);

    serve(&h, STEVENBLACK, LIST);
    h.app.fetch_lists_now(false).await;
    assert_eq!(refresh_json(&h).await["working"], false);
}

#[tokio::test]
async fn does_not_start_a_download_when_a_list_is_switched_off_or_only_changes_mode() {
    let h = harness().await;
    patch_list(&h, STEVENBLACK, &json!({ "watchOnly": true })).await;
    assert_eq!(refresh_json(&h).await["working"], false);
}

#[tokio::test]
async fn downloads_again_when_an_administrator_asks_for_it() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, false).await;

    let (status, lists) = refresh(&h.router, true).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{lists}");
    assert_eq!(lists["refresh"]["working"], true);
    assert_eq!(lists["items"].as_array().unwrap().len(), 3);

    h.app.fetch_lists_now(true).await;
    assert_eq!(h.fetch.requests().len(), 2);
}

#[tokio::test]
async fn takes_a_refresh_without_a_body_field() {
    let h = harness().await;
    let (status, lists) =
        send_json(&h.router, "POST", "/api/v1/block-lists/refresh", &json!({})).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{lists}");
}

#[tokio::test]
async fn has_no_way_left_to_send_a_copy_of_a_list() {
    let h = harness().await;
    let (status, _) = send_json(
        &h.router,
        "POST",
        &format!("/api/v1/block-lists/{STEVENBLACK}/upload"),
        &json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn stops_a_download_when_the_service_stops() {
    let mut h = harness().await;
    switch_on(&h, STEVENBLACK).await;
    serve(&h, STEVENBLACK, LIST);
    h.fetch.hold(true);
    let shutdown = h.shutdown.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        shutdown.cancel();
    });
    // Frees the held download even when this test fails, so that it ends instead of hanging.
    // A thread of its own, because the runtime is gone by then.
    let fetch = Arc::clone(&h.fetch);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        fetch.hold(false);
    });

    let ended = tokio::time::timeout(Duration::from_secs(2), h.app.fetch_lists_now(false)).await;

    assert!(
        ended.is_ok(),
        "the look must end when the service stops, whatever the download does"
    );
    assert_eq!(refresh_json(&h).await["working"], false);
    h.fetch.hold(false);
}
