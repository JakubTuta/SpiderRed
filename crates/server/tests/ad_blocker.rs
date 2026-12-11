//! What the ad blocker adds to the name server (ADR-045): counts of blocked lookups, the answer
//! to "why is this blocked?", the canary names that keep browsers from using encrypted lookups,
//! the check of aliases (CNAME), and an undo for the switches of the block lists. With a fake
//! operating system, a fake name server on loopback and a clock that a test moves by hand.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::Ipv4Addr;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use spiderred_core::api::HistoryResolution;
use spiderred_core::blocklists;
use spiderred_core::etw::dns_client::DnsAnswer;
use spiderred_core::history::{HistoryBatch, NameKind, NameRow};
use spiderred_core::lan::dns::parse_header;
use spiderred_core::net_source::{ProcessLabel, RawConnection, TcpState};

#[path = "support/harness.rs"]
mod harness_support;
#[path = "support/name_server.rs"]
mod name_server_support;

use harness_support::{get_json, send, send_empty, send_json};
use name_server_support::{CLOAKED, CLOAKED_TARGET, Harness, address_of, ask, harness, ip, lookup};

const STEVENBLACK: &str = "stevenblack";

/// What the name server says for a name that nothing blocks.
const PASSED: Option<Ipv4Addr> = Some(Ipv4Addr::new(93, 184, 216, 34));
/// What it says for a blocked name.
const BLOCKED: Option<Ipv4Addr> = Some(Ipv4Addr::UNSPECIFIED);

const CANARIES: [&str; 3] = [
    "use-application-dns.net",
    "mask.icloud.com",
    "mask-h2.icloud.com",
];

/// A small list: a name on its own line, and a name that SpiderRed never blocks.
const LIST: &str = "0.0.0.0 ads.example.com\n||github.com^\n";

async fn answer(h: &Harness, id: u16, name: &str) -> Option<Ipv4Addr> {
    address_of(&ask(h.sensor_port(), &lookup(id, name, 1)).await)
}

async fn rcode(h: &Harness, name: &str) -> u8 {
    parse_header(&ask(h.sensor_port(), &lookup(5, name, 1)).await)
        .unwrap()
        .rcode
}

fn websites_rule(names: &[&str], device_id: Option<i64>, action: &str, mode: &str) -> Value {
    json!({
        "subject": { "kind": "websites", "names": names, "deviceId": device_id },
        "action": action,
        "mode": mode,
        "timing": { "kind": "always" },
    })
}

async fn make_rule(h: &mut Harness, body: &Value) -> i64 {
    let (status, rule) = send_json(&h.router, "POST", "/api/v1/rules", body).await;
    assert_eq!(status, StatusCode::CREATED, "{rule}");
    h.settle().await;
    rule["id"].as_i64().unwrap()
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

async fn patch_list(h: &Harness, id: &str, body: &Value) -> StatusCode {
    send_json(
        &h.router,
        "PATCH",
        &format!("/api/v1/block-lists/{id}"),
        body,
    )
    .await
    .0
}

/// Switches a list on, lets the service download `text` for it and lets the Blocker take it.
async fn use_list(h: &mut Harness, id: &str, text: &str, watch_only: bool) {
    let status = patch_list(h, id, &json!({ "enabled": true, "watchOnly": watch_only })).await;
    assert_eq!(status, StatusCode::OK);
    let url = blocklists::source(id).unwrap().url;
    h.fetch.set_answer(url, Ok(text.as_bytes().to_vec()));
    h.app.fetch_lists_now(false).await;
    h.settle().await;
}

async fn check(h: &Harness, query: &str) -> (StatusCode, Value) {
    get_json(&h.router, &format!("/api/v1/rules/check?{query}")).await
}

// --- the canary names -------------------------------------------------------------------

#[tokio::test]
async fn tells_programs_to_keep_encrypted_lookups_off_only_while_something_blocks() {
    let mut h = harness().await;
    for name in CANARIES {
        assert_eq!(answer(&h, 1, name).await, PASSED, "{name}: nothing blocks");
    }

    use_list(&mut h, STEVENBLACK, LIST, true).await;
    for name in CANARIES {
        assert_eq!(answer(&h, 2, name).await, PASSED, "{name}: only watching");
    }

    assert_eq!(
        patch_list(&h, STEVENBLACK, &json!({ "watchOnly": false })).await,
        StatusCode::OK
    );
    h.settle().await;
    let asked = h.upstream.asked();
    for name in CANARIES {
        assert_eq!(rcode(&h, name).await, 3, "{name}: no such name");
        assert_eq!(rcode(&h, &name.to_uppercase()).await, 3, "{name}: any case");
    }
    assert_eq!(h.upstream.asked(), asked, "nobody was asked");
    assert_eq!(answer(&h, 3, "www.icloud.com").await, PASSED);
    assert_eq!(answer(&h, 4, "ads.example.com").await, BLOCKED);
}

#[tokio::test]
async fn leaves_the_canary_names_alone_when_blocking_is_paused() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, LIST, false).await;
    assert_eq!(rcode(&h, CANARIES[0]).await, 3);

    let (status, _) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "oneHour" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    h.settle().await;

    assert_eq!(answer(&h, 1, CANARIES[0]).await, PASSED);
}

// --- aliases that lead to a blocked name ------------------------------------------------

#[tokio::test]
async fn blocks_an_answer_whose_alias_leads_to_a_blocked_name() {
    let mut h = harness().await;
    assert_eq!(answer(&h, 1, CLOAKED).await, PASSED, "nothing blocks yet");

    let rule = make_rule(
        &mut h,
        &websites_rule(&["adnet.example"], None, "block", "enforce"),
    )
    .await;
    let asked = h.upstream.asked();
    assert_eq!(answer(&h, 2, CLOAKED).await, BLOCKED);
    assert_eq!(
        h.upstream.asked(),
        asked + 1,
        "the answer had to come first"
    );
    assert_eq!(answer(&h, 3, "www.shop.example").await, PASSED);

    h.move_clock_seconds(61);
    h.settle().await;
    assert_eq!(rule_json(&h, rule).await["blockedLookups"], 1);
}

#[tokio::test]
async fn blocks_the_alias_over_tcp_too() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut h = harness().await;
    make_rule(
        &mut h,
        &websites_rule(&[CLOAKED_TARGET], None, "block", "enforce"),
    )
    .await;

    let mut stream = tokio::net::TcpStream::connect(h.sensor_port())
        .await
        .unwrap();
    let query = lookup(9, CLOAKED, 1);
    stream
        .write_all(&u16::try_from(query.len()).unwrap().to_be_bytes())
        .await
        .unwrap();
    stream.write_all(&query).await.unwrap();
    let mut length = [0_u8; 2];
    stream.read_exact(&mut length).await.unwrap();
    let mut reply = vec![0_u8; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut reply).await.unwrap();
    assert_eq!(address_of(&reply), BLOCKED);
}

#[tokio::test]
async fn trusts_a_name_the_person_allowed_even_when_its_alias_is_blocked() {
    let mut h = harness().await;
    make_rule(
        &mut h,
        &websites_rule(&["adnet.example"], None, "block", "enforce"),
    )
    .await;
    make_rule(&mut h, &websites_rule(&[CLOAKED], None, "allow", "enforce")).await;
    assert_eq!(answer(&h, 1, CLOAKED).await, PASSED);
}

#[tokio::test]
async fn only_counts_an_alias_that_a_watched_rule_would_have_blocked() {
    let mut h = harness().await;
    let rule = make_rule(
        &mut h,
        &websites_rule(&["adnet.example"], None, "block", "watchOnly"),
    )
    .await;
    assert_eq!(answer(&h, 1, CLOAKED).await, PASSED);
    h.move_clock_seconds(61);
    h.settle().await;
    let rule = rule_json(&h, rule).await;
    assert_eq!(rule["wouldBlockLookups"], 1);
    assert_eq!(rule["blockedLookups"], 0);
}

// --- counts of blocked lookups -----------------------------------------------------------

#[tokio::test]
async fn counts_blocked_lookups_in_the_history_and_names_the_ones_blocked_most() {
    let mut h = harness().await;
    let (_, phone) = h.device_ids();
    let client = ip("192.168.1.20");
    for _ in 0..3 {
        h.app.count_blocked_lookup_now(client, "ads.example.com");
    }
    h.app.count_blocked_lookup_now(client, "x.tracker.example");
    for _ in 0..2 {
        h.app.count_lookup_now(client, "news.sample.org");
    }
    h.app.count_lookup_now(client, "ads.example.com");
    h.app.flush_history_now().await;

    let (status, totals) = get_json(&h.router, "/api/v1/history/blocked?range=day").await;
    assert_eq!(status, StatusCode::OK, "{totals}");
    assert_eq!(totals["range"], "day");
    assert_eq!(totals["blockedLookups"], 4);
    assert_eq!(totals["totalLookups"], 7);
    // One bucket per hour of the day, oldest first. What was counted is in the newest ones.
    let buckets = totals["buckets"].as_array().unwrap();
    assert_eq!(buckets.len(), 24);
    let sum = |field: &str| {
        buckets
            .iter()
            .map(|b| b[field].as_u64().unwrap())
            .sum::<u64>()
    };
    assert_eq!(sum("blocked"), 4);
    assert_eq!(sum("lookups"), 7);
    let items = totals["items"].as_array().unwrap();
    assert_eq!(
        items.len(),
        2,
        "news.sample.org was never blocked: {totals}"
    );
    assert_eq!(items[0]["name"], "ads.example.com");
    assert_eq!(items[0]["lookups"], 4);
    assert_eq!(items[0]["blocked"], 3);
    assert_eq!(items[1]["name"], "x.tracker.example");

    let (phone_status, of_phone) = get_json(
        &h.router,
        &format!("/api/v1/history/lookups?range=day&device={phone}"),
    )
    .await;
    assert_eq!(phone_status, StatusCode::OK, "{of_phone}");
    let names = of_phone["items"].as_array().unwrap();
    let ads = names.iter().find(|item| item["name"] == "ads.example.com");
    assert_eq!(ads.unwrap()["blocked"], 3);
    let news = names.iter().find(|item| item["name"] == "news.sample.org");
    assert_eq!(news.unwrap()["blocked"], 0);
}

#[tokio::test]
async fn calls_blocked_names_ads_once_a_list_holds_them_and_puts_one_owner_together() {
    let mut h = harness().await;
    let client = ip("192.168.1.20");
    for _ in 0..2 {
        h.app.count_blocked_lookup_now(client, "a.tracker.test");
    }
    h.app.count_blocked_lookup_now(client, "b.tracker.test");
    h.app.count_blocked_lookup_now(client, "ads.example.com");
    h.app.flush_history_now().await;

    let (status, before) = get_json(&h.router, "/api/v1/history/blocked?range=day").await;
    assert_eq!(status, StatusCode::OK, "{before}");
    assert_eq!(before["items"][0]["name"], "tracker.test");
    assert_eq!(before["items"][0]["blocked"], 3);
    assert_eq!(
        before["items"][0]["includes"],
        json!(["a.tracker.test", "b.tracker.test"])
    );
    assert_eq!(
        before["items"][0]["about"],
        Value::Null,
        "no list is on yet"
    );

    let list = "0.0.0.0 a.tracker.test\n0.0.0.0 b.tracker.test\n0.0.0.0 ads.example.com\n";
    use_list(&mut h, STEVENBLACK, list, false).await;
    let (_, after) = get_json(&h.router, "/api/v1/history/blocked?range=day").await;
    let group = &after["items"][0];
    assert_eq!(group["name"], "tracker.test");
    assert_eq!(group["about"]["source"], "blockList");
    assert_eq!(group["about"]["category"], "ads");
    let single = &after["items"][1];
    assert_eq!(single["name"], "ads.example.com");
    assert_eq!(single["about"]["source"], "blockList");
    assert_eq!(single["about"]["title"], "ads.example.com");
}

#[tokio::test]
async fn marks_listed_websites_in_the_connections_and_the_feed_and_leaves_the_known_ones_alone() {
    let mut h = harness().await;
    let list = "0.0.0.0 pixel.sample.test\n0.0.0.0 youtube.com\n";
    use_list(&mut h, STEVENBLACK, list, false).await;
    let answers = [
        ("pixel.sample.test", "203.0.113.7"),
        ("www.youtube.com", "142.250.74.46"),
        ("plain.sample.test", "203.0.113.8"),
    ];
    h.source.set_dns_answers(
        answers
            .iter()
            .map(|(name, address)| DnsAnswer {
                pid: 100,
                name: (*name).to_owned(),
                addresses: vec![ip(address)],
            })
            .collect(),
    );
    h.source.set_connections(
        answers
            .iter()
            .map(|(_, address)| RawConnection {
                local_ip: ip("192.168.1.57"),
                local_port: 50_000,
                remote_ip: ip(address),
                remote_port: 443,
                state: TcpState::Established,
                pid: 100,
                process: ProcessLabel::Named("msedge".to_owned()),
            })
            .collect(),
    );
    h.app.poll_now().await;

    let (status, body) = get_json(&h.router, "/api/v1/connections").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let websites = &body["about"]["websites"];
    assert_eq!(websites["pixel.sample.test"]["source"], "blockList");
    assert_eq!(websites["pixel.sample.test"]["category"], "ads");
    assert_eq!(
        websites["www.youtube.com"]["source"], "directory",
        "the directory knows YouTube, even if a list holds it"
    );
    assert_eq!(websites["plain.sample.test"], Value::Null);

    let (status, feed) = get_json(&h.router, "/api/v1/feed").await;
    assert_eq!(status, StatusCode::OK, "{feed}");
    let lines = feed["items"].as_array().unwrap();
    assert!(
        lines
            .iter()
            .any(|line| line["website"] == "pixel.sample.test"),
        "the feed has a line about the listed website: {feed}"
    );
    assert_eq!(
        feed["about"]["websites"]["pixel.sample.test"]["source"],
        "blockList"
    );
    assert_eq!(
        feed["about"]["websites"]["www.youtube.com"]["source"],
        "directory"
    );
}

#[tokio::test]
async fn names_the_websites_of_the_week_that_a_list_holds_as_ads() {
    let mut h = harness().await;
    // The clock is on Thursday 3 December: the week is 26 November to 2 December.
    let day = "2026-11-30T00:00:00Z".parse::<jiff::Timestamp>().unwrap();
    let row = |name: &str, received: u64| NameRow {
        resolution: HistoryResolution::Day,
        bucket_ms: day.as_millisecond(),
        kind: NameKind::Website,
        name: name.to_owned(),
        received,
        sent: 0,
    };
    h.store
        .record_history(&HistoryBatch {
            names: vec![
                row("a.tracker.test", 600_000_000),
                row("b.tracker.test", 300_000_000),
                row("www.youtube.com", 100_000_000),
            ],
            ..HistoryBatch::default()
        })
        .unwrap();

    let (_, before) = get_json(&h.router, "/api/v1/insights").await;
    let sites = before["week"]["topWebsites"].as_array().unwrap();
    assert_eq!(sites[0]["name"], "tracker.test");
    assert_eq!(sites[0]["about"], Value::Null, "no list is on yet");

    let list = "0.0.0.0 a.tracker.test\n0.0.0.0 b.tracker.test\n";
    use_list(&mut h, STEVENBLACK, list, false).await;
    let (_, after) = get_json(&h.router, "/api/v1/insights").await;
    let sites = after["week"]["topWebsites"].as_array().unwrap();
    assert_eq!(sites[0]["name"], "tracker.test");
    assert_eq!(sites[0]["about"]["source"], "blockList");
    assert_eq!(sites[0]["about"]["category"], "ads");
    assert_eq!(sites[1]["name"], "YouTube", "a known name keeps its words");
}

#[tokio::test]
async fn counts_the_lookups_the_name_server_blocked_even_for_a_device_it_does_not_know() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, LIST, false).await;
    for index in 0..3 {
        assert_eq!(answer(&h, index, "ads.example.com").await, BLOCKED);
    }
    assert_eq!(answer(&h, 9, "www.example.com").await, PASSED);
    h.app.flush_history_now().await;

    let (_, stats) = get_json(&h.router, "/api/v1/history/blocked?range=week").await;
    assert_eq!(stats["blockedLookups"], 3);
    assert_eq!(stats["totalLookups"], 4);
}

#[tokio::test]
async fn refuses_a_range_of_minutes_for_the_blocked_counts() {
    let h = harness().await;
    let (status, body) = get_json(&h.router, "/api/v1/history/blocked?range=hour").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, _) = get_json(&h.router, "/api/v1/history/blocked?range=forever").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn keeps_the_blocked_counts_out_of_reach_without_the_token() {
    let h = harness().await;
    let response = send(
        &h.router,
        Request::builder()
            .uri("/api/v1/history/blocked")
            .header(header::HOST, harness_support::ADDR)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

// --- why is this blocked? ------------------------------------------------------------------

#[tokio::test]
async fn says_that_nothing_blocks_a_name_nothing_names() {
    let h = harness().await;
    let (status, found) = check(&h, "name=www.example.com").await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found["name"], "www.example.com");
    assert_eq!(found["outcome"], "open");
    assert!(found["ruleId"].is_null() && found["listId"].is_null());
}

#[tokio::test]
async fn names_the_rule_that_blocks_and_cleans_up_what_was_pasted() {
    let mut h = harness().await;
    let rule = make_rule(
        &mut h,
        &websites_rule(&["ads.example.com"], None, "block", "enforce"),
    )
    .await;

    let (status, found) = check(
        &h,
        "name=https%3A%2F%2FWWW.Ads.Example.com%2Fbanner%3Fx%3D1",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found["name"], "www.ads.example.com");
    assert_eq!(found["outcome"], "blocked");
    assert_eq!(found["ruleId"], rule);
    assert!(found["listId"].is_null());
}

#[tokio::test]
async fn names_the_list_that_blocks() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, LIST, false).await;
    let (_, found) = check(&h, "name=ads.example.com").await;
    assert_eq!(found["outcome"], "blocked");
    assert_eq!(found["listId"], STEVENBLACK);
    assert!(found["ruleId"].is_null());
}

#[tokio::test]
async fn names_the_rule_that_allows_a_name_a_list_blocks() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, LIST, false).await;
    let rule = make_rule(
        &mut h,
        &websites_rule(&["ads.example.com"], None, "allow", "enforce"),
    )
    .await;
    let (_, found) = check(&h, "name=ads.example.com").await;
    assert_eq!(found["outcome"], "allowed");
    assert_eq!(found["ruleId"], rule);
}

#[tokio::test]
async fn says_what_a_list_that_only_watches_would_do() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, LIST, true).await;
    let (_, found) = check(&h, "name=ads.example.com").await;
    assert_eq!(found["outcome"], "watched");
    assert_eq!(found["listId"], STEVENBLACK);
}

#[tokio::test]
async fn says_that_a_name_windows_needs_is_never_blocked() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, LIST, false).await;
    let (_, found) = check(&h, "name=api.github.com").await;
    assert_eq!(found["outcome"], "spared");
    assert_eq!(found["listId"], STEVENBLACK);
    assert_eq!(answer(&h, 1, "api.github.com").await, PASSED);
}

#[tokio::test]
async fn checks_for_one_device_and_for_a_device_that_has_no_rule() {
    let mut h = harness().await;
    let (_, phone) = h.device_ids();
    let rule = make_rule(
        &mut h,
        &websites_rule(&["ads.example.com"], Some(phone), "block", "enforce"),
    )
    .await;

    let (_, for_phone) = check(&h, &format!("name=ads.example.com&deviceId={phone}")).await;
    assert_eq!(for_phone["outcome"], "blocked");
    assert_eq!(for_phone["ruleId"], rule);
    let (_, for_nobody) = check(&h, "name=ads.example.com").await;
    assert_eq!(for_nobody["outcome"], "open");
}

#[tokio::test]
async fn says_open_while_blocking_is_paused() {
    let mut h = harness().await;
    use_list(&mut h, STEVENBLACK, LIST, false).await;
    send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": "oneHour" }),
    )
    .await;
    h.settle().await;
    let (_, found) = check(&h, "name=ads.example.com").await;
    assert_eq!(found["outcome"], "open");
}

#[tokio::test]
async fn refuses_what_is_not_a_website_and_a_device_that_is_not_there() {
    let h = harness().await;
    for query in ["name=not%20a%20name", "name=", "name=localhost"] {
        let (status, body) = check(&h, query).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query}: {body}");
    }
    let (status, _) = check(&h, "").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = check(&h, "name=a.example.com&deviceId=999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = check(&h, "name=a.example.com&other=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn keeps_the_check_out_of_reach_without_the_token() {
    let h = harness().await;
    let response = send(
        &h.router,
        Request::builder()
            .uri("/api/v1/rules/check?name=a.example.com")
            .header(header::HOST, harness_support::ADDR)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

// --- the switches of the lists can be undone ---------------------------------------------

#[tokio::test]
async fn undoes_the_switch_of_a_list() {
    let mut h = harness().await;
    assert_eq!(
        patch_list(&h, STEVENBLACK, &json!({ "enabled": true })).await,
        StatusCode::OK
    );
    let (_, changes) = get_json(&h.router, "/api/v1/changes").await;
    let newest = &changes["items"][0];
    assert_eq!(newest["canUndo"], true, "{changes}");

    let (status, undone) = send_empty(
        &h.router,
        "POST",
        &format!("/api/v1/changes/{}/undo", newest["id"]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    h.settle().await;

    let (_, lists) = get_json(&h.router, "/api/v1/block-lists").await;
    let list = &lists["items"][0];
    assert_eq!(list["id"], STEVENBLACK);
    assert_eq!(list["enabled"], false);
}
