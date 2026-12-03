//! Blocking (ADR-030): who may change it, the pause, and the crash-loop guard, with a fake
//! operating system.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, Response, StatusCode, header};
use http_body_util::BodyExt;
use jiff::Timestamp;
use serde_json::{Value, json};
use spiderred_core::api::{
    BackendMode, CreateRuleRequest, RuleAction, RuleMode, RuleSubject, RuleTiming,
};
use spiderred_core::fake::FakeNetSource;
use spiderred_core::net_source::CallerRights;
use spiderred_server::{ApiToken, App, Clock, ServerConfig};
use spiderred_store::Store;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const START_MS: i64 = 1_796_292_000_000; // 2026-12-03T10:00:00Z

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
    store: Arc<Store>,
    now_ms: Arc<AtomicI64>,
}

impl Harness {
    fn move_clock_minutes(&self, minutes: i64) {
        self.now_ms.fetch_add(minutes * 60_000, Ordering::SeqCst);
    }
}

async fn app_with(
    mode: BackendMode,
    store: Arc<Store>,
    now_ms: Arc<AtomicI64>,
    shutdown: CancellationToken,
) -> (App, Arc<FakeNetSource>) {
    let source = Arc::new(FakeNetSource::new());
    let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
    config.mode = mode;
    let clock_ms = Arc::clone(&now_ms);
    config.clock = Clock::from_fn(move || {
        Timestamp::from_millisecond(clock_ms.load(Ordering::SeqCst)).unwrap()
    });
    let app = App::new(
        ADDR.parse().unwrap(),
        config,
        Arc::clone(&source) as _,
        store,
        shutdown,
    )
    .await
    .unwrap();
    (app, source)
}

async fn harness_with(mode: BackendMode, store: Arc<Store>, now_ms: Arc<AtomicI64>) -> Harness {
    let (app, source) = app_with(
        mode,
        Arc::clone(&store),
        Arc::clone(&now_ms),
        CancellationToken::new(),
    )
    .await;
    // The address a request came from is how the service finds out who sent it.
    let router = app
        .router()
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    Harness {
        app,
        router,
        source,
        store,
        now_ms,
    }
}

async fn harness(mode: BackendMode) -> Harness {
    harness_with(
        mode,
        Arc::new(Store::open_in_memory().unwrap()),
        Arc::new(AtomicI64::new(START_MS)),
    )
    .await
}

fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
}

async fn send(router: &Router, request: Request<Body>) -> Response<Body> {
    router.clone().oneshot(request).await.unwrap()
}

async fn json_of(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn get_json(router: &Router, path: &str) -> (StatusCode, Value) {
    let response = send(router, request("GET", path).body(Body::empty()).unwrap()).await;
    let status = response.status();
    (status, json_of(response).await)
}

async fn patch_blocking(router: &Router, body: &Value) -> (StatusCode, Value) {
    let response = send(
        router,
        request("PATCH", "/api/v1/blocking")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    let status = response.status();
    (status, json_of(response).await)
}

fn a_rule() -> CreateRuleRequest {
    CreateRuleRequest {
        subject: RuleSubject::Program {
            program: "chrome".to_owned(),
        },
        action: RuleAction::Block,
        mode: RuleMode::Enforce,
        timing: RuleTiming::Always,
    }
}

#[tokio::test]
async fn says_blocking_needs_the_helper_when_the_backend_is_in_the_app() {
    let h = harness(BackendMode::InProcess).await;
    let (status, body) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["state"], "needsService");
    assert_eq!(body["canChange"], false);

    let (status, problem) = patch_blocking(&h.router, &json!({ "pause": "oneHour" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem["type"], "urn:spiderred:problem:needs-service");
}

#[tokio::test]
async fn starts_on_and_lets_an_administrator_change_it() {
    let h = harness(BackendMode::Service).await;
    let (status, body) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["state"], "on");
    assert_eq!(body["canChange"], true);
    assert_eq!(body["blockedPrograms"], 0);
    assert!(body["pausedUntil"].is_null());
    assert!(body["lastChangeId"].is_null());
}

#[tokio::test]
async fn pauses_for_a_while_and_ends_the_pause_when_asked() {
    let h = harness(BackendMode::Service).await;
    let (status, body) = patch_blocking(&h.router, &json!({ "pause": "oneHour" })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["state"], "paused");
    assert_eq!(body["pauseReason"], "user");
    assert_eq!(body["pausedUntil"], "2026-12-03T11:00:00Z");

    let (_, body) = patch_blocking(&h.router, &json!({ "pause": "resume" })).await;
    assert_eq!(body["state"], "on");
    assert!(body["pausedUntil"].is_null());
    assert!(body["pauseReason"].is_null());
}

#[tokio::test]
async fn offers_fifteen_minutes_and_until_switched_on() {
    let h = harness(BackendMode::Service).await;
    let (_, body) = patch_blocking(&h.router, &json!({ "pause": "fifteenMinutes" })).await;
    assert_eq!(body["pausedUntil"], "2026-12-03T10:15:00Z");
    let (_, body) = patch_blocking(&h.router, &json!({ "pause": "untilResumed" })).await;
    assert_eq!(body["state"], "paused");
    assert!(body["pausedUntil"].is_null());
}

#[tokio::test]
async fn ends_a_pause_when_its_time_has_run_out() {
    let mut h = harness(BackendMode::Service).await;
    patch_blocking(&h.router, &json!({ "pause": "fifteenMinutes" })).await;
    h.move_clock_minutes(14);
    h.app.blocking_now().await;
    assert_eq!(
        get_json(&h.router, "/api/v1/blocking").await.1["state"],
        "paused"
    );
    h.move_clock_minutes(2);
    // Even before the Blocker looks, the status does not call it paused any more.
    assert_eq!(
        get_json(&h.router, "/api/v1/blocking").await.1["state"],
        "on"
    );
    h.app.blocking_now().await;
    assert!(h.store.pause_state().unwrap().is_none());
    let changes = h.store.list_changes().unwrap();
    assert_eq!(changes[0].text, "Switched blocking on again.");
    assert_eq!(changes[1].text, "Paused blocking for 15 minutes.");
}

#[tokio::test]
async fn writes_the_pause_to_the_list_of_changes_without_an_undo() {
    let h = harness(BackendMode::Service).await;
    patch_blocking(&h.router, &json!({ "pause": "oneHour" })).await;
    let changes = h.store.list_changes().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].text, "Paused blocking for 1 hour.");
    assert!(!changes[0].can_undo);
    // Ending a pause that is not there changes nothing and writes nothing.
    patch_blocking(&h.router, &json!({ "pause": "resume" })).await;
    patch_blocking(&h.router, &json!({ "pause": "resume" })).await;
    assert_eq!(h.store.list_changes().unwrap().len(), 2);
}

#[tokio::test]
async fn refuses_a_change_from_an_account_that_is_not_an_administrator() {
    let h = harness(BackendMode::Service).await;
    h.source.set_caller_rights(CallerRights::Standard);
    let (_, body) = get_json(&h.router, "/api/v1/blocking").await;
    assert_eq!(body["canChange"], false);
    assert_eq!(body["state"], "on", "reading is open");

    let (status, problem) = patch_blocking(&h.router, &json!({ "pause": "oneHour" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(problem["type"], "urn:spiderred:problem:needs-admin");
    assert!(h.store.pause_state().unwrap().is_none());
}

#[tokio::test]
async fn refuses_a_change_when_it_cannot_tell_who_asked() {
    let h = harness(BackendMode::Service).await;
    h.source.set_caller_rights(CallerRights::Unknown);
    let (status, _) = patch_blocking(&h.router, &json!({ "pause": "oneHour" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The same when the address a request came from is not known at all.
    h.source.set_caller_rights(CallerRights::Administrator);
    let bare = h.app.router();
    let response = send(
        &bare,
        request("PATCH", "/api/v1/blocking")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "pause": "oneHour" }).to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let (_, body) = get_json(&bare, "/api/v1/blocking").await;
    assert_eq!(body["canChange"], false);
}

#[tokio::test]
async fn refuses_a_change_when_the_system_fails_to_answer() {
    let h = harness(BackendMode::Service).await;
    h.source.set_failing(true);
    let (status, _) = patch_blocking(&h.router, &json!({ "pause": "oneHour" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn rejects_unknown_fields_and_values() {
    let h = harness(BackendMode::Service).await;
    let (status, _) = patch_blocking(&h.router, &json!({ "pause": "forever" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = patch_blocking(&h.router, &json!({ "other": 1 })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // An empty body changes nothing.
    let (status, body) = patch_blocking(&h.router, &json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["state"], "on");
}

#[tokio::test]
async fn keeps_a_pause_after_a_restart() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now = Arc::new(AtomicI64::new(START_MS));
    let first = harness_with(BackendMode::Service, Arc::clone(&store), Arc::clone(&now)).await;
    patch_blocking(&first.router, &json!({ "pause": "untilResumed" })).await;
    drop(first);
    let second = harness_with(BackendMode::Service, store, now).await;
    assert_eq!(
        get_json(&second.router, "/api/v1/blocking").await.1["state"],
        "paused"
    );
}

/// Starts the server over `store` and stops it without a clean stop.
async fn start_and_crash(store: &Arc<Store>, now: &Arc<AtomicI64>) -> Harness {
    harness_with(BackendMode::Service, Arc::clone(store), Arc::clone(now)).await
}

#[tokio::test]
async fn starts_paused_after_two_stops_without_warning_when_there_are_rules() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now = Arc::new(AtomicI64::new(START_MS));
    store
        .create_rule(
            &a_rule(),
            Timestamp::from_millisecond(START_MS).unwrap(),
            "Blocked chrome.",
        )
        .unwrap();

    drop(start_and_crash(&store, &now).await); // the first start
    now.fetch_add(60_000, Ordering::SeqCst);
    let second = start_and_crash(&store, &now).await; // the last run did not end: 1
    assert_eq!(
        get_json(&second.router, "/api/v1/blocking").await.1["state"],
        "on"
    );
    drop(second);
    now.fetch_add(60_000, Ordering::SeqCst);
    let third = start_and_crash(&store, &now).await; // and again: 2

    let (_, body) = get_json(&third.router, "/api/v1/blocking").await;
    assert_eq!(body["state"], "paused");
    assert_eq!(body["pauseReason"], "crashes");
    assert!(body["pausedUntil"].is_null());
    assert_eq!(
        store.list_changes().unwrap()[0].text,
        "Blocking started paused, because SpiderRed stopped without warning twice in a short time. Switch it on when you are ready."
    );
    let (_, alerts) = get_json(&third.router, "/api/v1/alerts").await;
    assert_eq!(alerts["items"][0]["title"], "Blocking is paused");
}

#[tokio::test]
async fn does_not_pause_after_crashes_when_there_are_no_rules() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now = Arc::new(AtomicI64::new(START_MS));
    for _ in 0..4 {
        drop(start_and_crash(&store, &now).await);
        now.fetch_add(30_000, Ordering::SeqCst);
    }
    let last = start_and_crash(&store, &now).await;
    assert_eq!(
        get_json(&last.router, "/api/v1/blocking").await.1["state"],
        "on"
    );
}

#[tokio::test]
async fn forgets_stops_without_warning_after_ten_minutes() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now = Arc::new(AtomicI64::new(START_MS));
    store
        .create_rule(
            &a_rule(),
            Timestamp::from_millisecond(START_MS).unwrap(),
            "Blocked chrome.",
        )
        .unwrap();
    drop(start_and_crash(&store, &now).await);
    now.fetch_add(60_000, Ordering::SeqCst);
    drop(start_and_crash(&store, &now).await);
    now.fetch_add(11 * 60_000, Ordering::SeqCst);
    let late = start_and_crash(&store, &now).await;
    assert_eq!(
        get_json(&late.router, "/api/v1/blocking").await.1["state"],
        "on"
    );
}

#[tokio::test]
async fn counts_a_clean_stop_as_clean() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now = Arc::new(AtomicI64::new(START_MS));
    store
        .create_rule(
            &a_rule(),
            Timestamp::from_millisecond(START_MS).unwrap(),
            "Blocked chrome.",
        )
        .unwrap();
    for _ in 0..3 {
        let shutdown = CancellationToken::new();
        let (app, _) = app_with(
            BackendMode::Service,
            Arc::clone(&store),
            Arc::clone(&now),
            shutdown.clone(),
        )
        .await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let serving = tokio::spawn(app.serve(listener));
        shutdown.cancel();
        serving.await.unwrap().unwrap();
        now.fetch_add(60_000, Ordering::SeqCst);
    }
    // Three runs that ended on purpose are no reason to start paused.
    let next = harness_with(BackendMode::Service, store, now).await;
    assert_eq!(
        get_json(&next.router, "/api/v1/blocking").await.1["state"],
        "on"
    );
}
