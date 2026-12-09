//! Putting program rules to work (ADR-030, ADR-031): which files are asked of Windows, and when,
//! with a fake operating system and a clock that a test moves by hand.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::sync::Arc;
use std::sync::atomic::AtomicI64;

use axum::http::StatusCode;
use serde_json::{Value, json};
use spiderred_core::api::BackendMode;
use spiderred_core::net_source::{ProgramBlockStatus, ProgramPath};
use spiderred_store::Store;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

#[path = "support/harness.rs"]
mod harness_support;

use harness_support::{
    Harness, START_MS, app_with, get_json, harness, harness_with, send_empty, send_json,
};

const CHROME: &str = r"C:\Program Files\Google\Chrome\chrome.exe";
const CHROME_PORTABLE: &str = r"D:\portable\chrome.exe";
const FIREFOX: &str = r"C:\Program Files\Mozilla Firefox\firefox.exe";

fn seen(name: &str, path: &str) -> ProgramPath {
    ProgramPath {
        name: name.to_owned(),
        path: path.to_owned(),
    }
}

fn program_rule(program: &str) -> Value {
    json!({
        "subject": { "kind": "program", "program": program },
        "action": "block",
        "mode": "enforce",
        "timing": { "kind": "always" },
    })
}

async fn block(h: &Harness, program: &str) -> i64 {
    let (status, rule) =
        send_json(&h.router, "POST", "/api/v1/rules", &program_rule(program)).await;
    assert_eq!(status, StatusCode::CREATED);
    rule["id"].as_i64().unwrap()
}

async fn patch_rule(h: &Harness, id: i64, body: &Value) {
    let (status, _) = send_json(&h.router, "PATCH", &format!("/api/v1/rules/{id}"), body).await;
    assert_eq!(status, StatusCode::OK);
}

async fn pause(h: &Harness, choice: &str) {
    let (status, _) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/blocking",
        &json!({ "pause": choice }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

async fn status_of(h: &Harness) -> Value {
    get_json(&h.router, "/api/v1/blocking").await.1
}

/// What Windows is asked to block now, in a fixed order.
fn blocked(h: &Harness) -> Vec<String> {
    let mut paths = h.source.blocked_paths();
    paths.sort();
    paths
}

#[tokio::test]
async fn asks_windows_for_nothing_while_there_are_no_rules() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    h.app.blocking_now().await;
    h.app.blocking_now().await;
    assert!(h.source.program_block_calls().is_empty());
    let status = status_of(&h).await;
    assert_eq!(status["state"], "on");
    assert_eq!(status["blockedPrograms"], 0);
    // The file is remembered, for the day a rule is made.
    assert_eq!(
        h.store.program_paths().unwrap(),
        [("chrome".to_owned(), CHROME.to_owned())]
    );
}

#[tokio::test]
async fn blocks_every_file_seen_under_the_name_of_the_program() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![
        seen("chrome", CHROME),
        seen("Chrome", CHROME_PORTABLE),
        seen("firefox", FIREFOX),
    ]);
    block(&h, "chrome").await;
    h.app.blocking_now().await;

    assert_eq!(blocked(&h), [CHROME, CHROME_PORTABLE]);
    let status = status_of(&h).await;
    assert_eq!(status["state"], "on");
    assert_eq!(status["blockedPrograms"], 1);
}

#[tokio::test]
async fn blocks_a_copy_that_shows_up_after_the_rule() {
    let mut h = harness(BackendMode::Service).await;
    block(&h, "chrome").await;
    h.app.blocking_now().await;
    assert!(
        h.source.program_block_calls().is_empty(),
        "no file is known"
    );
    assert_eq!(status_of(&h).await["blockedPrograms"], 0);

    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);
    assert_eq!(status_of(&h).await["blockedPrograms"], 1);

    h.source
        .set_program_paths(vec![seen("chrome", CHROME_PORTABLE)]);
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME, CHROME_PORTABLE]);
    assert_eq!(
        status_of(&h).await["blockedPrograms"],
        1,
        "still one program"
    );
}

#[tokio::test]
async fn asks_again_only_when_what_is_blocked_changes() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    block(&h, "chrome").await;
    for _ in 0..3 {
        h.app.blocking_now().await;
    }
    assert_eq!(h.source.program_block_calls().len(), 1);
}

#[tokio::test]
async fn blocks_nothing_for_a_rule_that_only_watches() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    let (status, rule) = send_json(
        &h.router,
        "POST",
        "/api/v1/rules",
        &json!({
            "subject": { "kind": "program", "program": "chrome" },
            "action": "block",
            "mode": "watchOnly",
            "timing": { "kind": "always" },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    h.app.blocking_now().await;
    assert!(blocked(&h).is_empty());
    assert_eq!(status_of(&h).await["blockedPrograms"], 0);

    // Turned on for real, the same rule blocks.
    patch_rule(
        &h,
        rule["id"].as_i64().unwrap(),
        &json!({ "mode": "enforce" }),
    )
    .await;
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);
}

#[tokio::test]
async fn lets_go_while_paused_and_blocks_again_when_blocking_is_on() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    block(&h, "chrome").await;
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);

    pause(&h, "oneHour").await;
    h.app.blocking_now().await;
    assert!(blocked(&h).is_empty());
    let status = status_of(&h).await;
    assert_eq!(status["state"], "paused");
    assert_eq!(status["blockedPrograms"], 0);

    pause(&h, "resume").await;
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);
    assert_eq!(status_of(&h).await["blockedPrograms"], 1);
}

#[tokio::test]
async fn blocks_again_when_a_pause_runs_out() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    block(&h, "chrome").await;
    pause(&h, "fifteenMinutes").await;
    h.app.blocking_now().await;
    assert!(blocked(&h).is_empty());

    h.move_clock_minutes(16);
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);
    assert_eq!(status_of(&h).await["state"], "on");
}

#[tokio::test]
async fn follows_a_weekly_schedule_as_the_clock_moves() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    // 2026-12-03 is a Thursday. Every day from 11:00 to 12:00, and the clock says 10:00.
    let (status, _) = send_json(
        &h.router,
        "POST",
        "/api/v1/rules",
        &json!({
            "subject": { "kind": "program", "program": "chrome" },
            "action": "block",
            "mode": "enforce",
            "timing": { "kind": "weekly", "days": 127, "startMinute": 660, "endMinute": 720 },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    h.app.blocking_now().await;
    assert!(blocked(&h).is_empty(), "not yet");

    h.move_clock_minutes(65);
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME], "11:05");

    h.move_clock_minutes(60);
    h.app.blocking_now().await;
    assert!(blocked(&h).is_empty(), "12:05");
}

#[tokio::test]
async fn follows_a_timer() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    let (status, _) = send_json(
        &h.router,
        "POST",
        "/api/v1/rules",
        &json!({
            "subject": { "kind": "program", "program": "chrome" },
            "action": "block",
            "mode": "enforce",
            "timing": { "kind": "until", "until": "2026-12-03T11:00:00Z" },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);

    h.move_clock_minutes(61);
    h.app.blocking_now().await;
    assert!(blocked(&h).is_empty());
    // The rule stays in the list, and does nothing.
    let (_, rules) = get_json(&h.router, "/api/v1/rules").await;
    assert_eq!(rules["items"][0]["enabled"], true);
    assert_eq!(rules["items"][0]["inEffect"], false);
}

#[tokio::test]
async fn keeps_following_the_clock_while_the_database_cannot_be_read() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    let (status, _) = send_json(
        &h.router,
        "POST",
        "/api/v1/rules",
        &json!({
            "subject": { "kind": "program", "program": "chrome" },
            "action": "block",
            "mode": "enforce",
            "timing": { "kind": "until", "until": "2026-12-03T11:00:00Z" },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);

    h.store.hide_rules(true).unwrap();
    h.move_clock_minutes(30);
    h.app.blocking_now().await;
    assert_eq!(
        blocked(&h),
        [CHROME],
        "10:30: what was read last still holds"
    );

    h.move_clock_minutes(31);
    h.app.blocking_now().await;
    assert!(
        blocked(&h).is_empty(),
        "11:01: the timer ends although the rules cannot be read"
    );

    h.store.hide_rules(false).unwrap();
    h.app.blocking_now().await;
    assert!(
        blocked(&h).is_empty(),
        "the database is back and says the same"
    );
}

#[tokio::test]
async fn lets_go_when_a_rule_is_switched_off_or_removed_and_takes_hold_again_on_undo() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    let id = block(&h, "chrome").await;
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);

    patch_rule(&h, id, &json!({ "enabled": false })).await;
    h.app.blocking_now().await;
    assert!(blocked(&h).is_empty());

    patch_rule(&h, id, &json!({ "enabled": true })).await;
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);

    let (status, _) = send_empty(&h.router, "DELETE", &format!("/api/v1/rules/{id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    h.app.blocking_now().await;
    assert!(blocked(&h).is_empty());

    let (_, changes) = get_json(&h.router, "/api/v1/changes").await;
    let change = changes["items"][0]["id"].as_i64().unwrap();
    let (status, _) =
        send_empty(&h.router, "POST", &format!("/api/v1/changes/{change}/undo")).await;
    assert_eq!(status, StatusCode::OK);
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);
}

#[tokio::test]
async fn says_it_is_not_working_when_windows_takes_nothing_and_tries_again_later() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    h.source.set_program_blocks_failing(true);
    block(&h, "chrome").await;
    h.app.blocking_now().await;
    let status = status_of(&h).await;
    assert_eq!(status["state"], "notWorking");
    assert_eq!(status["blockedPrograms"], 0);
    assert!(h.source.program_block_calls().is_empty());

    // Windows works again, but the retry waits a minute.
    h.source.set_program_blocks_failing(false);
    h.app.blocking_now().await;
    assert_eq!(status_of(&h).await["state"], "notWorking");
    assert!(h.source.program_block_calls().is_empty());

    h.now_ms
        .fetch_add(61_000, std::sync::atomic::Ordering::SeqCst);
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);
    let status = status_of(&h).await;
    assert_eq!(status["state"], "on");
    assert_eq!(status["blockedPrograms"], 1);
}

#[tokio::test]
async fn says_it_is_not_working_when_one_file_cannot_be_blocked() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![
        seen("chrome", CHROME),
        seen("chrome", CHROME_PORTABLE),
    ]);
    h.source
        .set_program_block_status(CHROME_PORTABLE, ProgramBlockStatus::Failed);
    block(&h, "chrome").await;
    h.app.blocking_now().await;

    let status = status_of(&h).await;
    assert_eq!(status["state"], "notWorking");
    assert_eq!(status["blockedPrograms"], 1, "the other copy is blocked");
}

#[tokio::test]
async fn is_not_worried_by_a_file_that_is_gone_or_protected() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    h.source
        .set_program_block_status(CHROME, ProgramBlockStatus::Missing);
    block(&h, "chrome").await;
    h.app.blocking_now().await;
    let status = status_of(&h).await;
    assert_eq!(status["state"], "on");
    assert_eq!(status["blockedPrograms"], 0, "nothing could be blocked");

    h.source
        .set_program_block_status(CHROME, ProgramBlockStatus::Protected);
    h.source.set_program_paths(vec![seen("chrome", FIREFOX)]);
    h.app.blocking_now().await;
    assert_eq!(status_of(&h).await["state"], "on");
}

#[tokio::test]
async fn blocks_a_file_that_was_gone_when_it_comes_back() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    h.source
        .set_program_block_status(CHROME, ProgramBlockStatus::Missing);
    block(&h, "chrome").await;
    h.app.blocking_now().await;
    assert_eq!(status_of(&h).await["blockedPrograms"], 0);
    let calls = h.source.program_block_calls().len();

    // The program is installed again. Windows is not asked before a minute has passed.
    h.source
        .set_program_block_status(CHROME, ProgramBlockStatus::Applied);
    h.app.blocking_now().await;
    assert_eq!(h.source.program_block_calls().len(), calls);

    h.now_ms
        .fetch_add(61_000, std::sync::atomic::Ordering::SeqCst);
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);
    assert_eq!(status_of(&h).await["blockedPrograms"], 1);

    // Once everything is blocked, Windows is left alone again.
    let calls = h.source.program_block_calls().len();
    h.now_ms
        .fetch_add(61_000, std::sync::atomic::Ordering::SeqCst);
    h.app.blocking_now().await;
    assert_eq!(h.source.program_block_calls().len(), calls);
}

#[tokio::test]
async fn does_not_make_a_new_rule_wait_for_a_file_that_is_gone() {
    let mut h = harness(BackendMode::Service).await;
    h.source
        .set_program_paths(vec![seen("chrome", CHROME), seen("firefox", FIREFOX)]);
    h.source
        .set_program_block_status(CHROME, ProgramBlockStatus::Missing);
    block(&h, "chrome").await;
    h.app.blocking_now().await;

    block(&h, "firefox").await;
    h.app.blocking_now().await;

    assert_eq!(
        blocked(&h),
        [CHROME, FIREFOX],
        "the new rule is asked for at once"
    );
    assert_eq!(
        status_of(&h).await["blockedPrograms"],
        1,
        "Firefox is blocked"
    );
}

#[tokio::test]
async fn does_not_touch_windows_when_the_backend_is_in_the_app() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now = Arc::new(AtomicI64::new(START_MS));
    store
        .create_rule(
            &serde_json::from_value(program_rule("chrome")).unwrap(),
            jiff::Timestamp::from_millisecond(START_MS).unwrap(),
            "Blocked chrome.",
        )
        .unwrap();
    let mut h = harness_with(BackendMode::InProcess, store, now).await;
    h.source.set_program_paths(vec![seen("chrome", CHROME)]);
    h.app.blocking_now().await;
    assert!(h.source.program_block_calls().is_empty());
    assert_eq!(status_of(&h).await["state"], "needsService");
    assert_eq!(status_of(&h).await["blockedPrograms"], 0);
}

#[tokio::test]
async fn remembers_program_files_after_a_restart() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now = Arc::new(AtomicI64::new(START_MS));
    {
        let mut first =
            harness_with(BackendMode::Service, Arc::clone(&store), Arc::clone(&now)).await;
        first.source.set_program_paths(vec![seen("chrome", CHROME)]);
        first.app.blocking_now().await;
    }
    let mut second = harness_with(BackendMode::Service, store, now).await;
    block(&second, "chrome").await;
    // This run has not seen the file yet, but the last one did.
    second.app.blocking_now().await;
    assert_eq!(blocked(&second), [CHROME]);
}

#[tokio::test]
async fn lets_go_of_every_block_when_the_service_stops() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now = Arc::new(AtomicI64::new(START_MS));
    let shutdown = CancellationToken::new();
    let (mut app, source) = app_with(
        BackendMode::Service,
        Arc::clone(&store),
        Arc::clone(&now),
        shutdown.clone(),
    )
    .await;
    source.set_program_paths(vec![seen("chrome", CHROME)]);
    store
        .create_rule(
            &serde_json::from_value(program_rule("chrome")).unwrap(),
            jiff::Timestamp::from_millisecond(START_MS).unwrap(),
            "Blocked chrome.",
        )
        .unwrap();
    app.blocking_now().await;
    assert_eq!(source.blocked_paths(), [CHROME]);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let serving = tokio::spawn(app.serve(listener));
    shutdown.cancel();
    serving.await.unwrap().unwrap();
    assert!(source.blocked_paths().is_empty(), "nothing stays blocked");
}

#[tokio::test]
async fn blocks_a_program_whose_name_has_other_capitals_than_the_rule() {
    let mut h = harness(BackendMode::Service).await;
    h.source.set_program_paths(vec![seen("Chrome", CHROME)]);
    block(&h, "CHROME").await;
    h.app.blocking_now().await;
    assert_eq!(blocked(&h), [CHROME]);
}
