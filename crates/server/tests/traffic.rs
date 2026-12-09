//! `GET /api/v1/traffic`: how fast each program uses the network (ADR-021).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spiderred_core::etw::dns_client::DnsAnswer;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::net_source::{ProcessLabel, ProgramBytes, RawConnection, TcpState};
use spiderred_server::{ApiToken, App, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
/// The token the test servers accept (ADR-019).
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
}

async fn harness() -> Harness {
    let source = Arc::new(FakeNetSource::new());
    let app = App::new(
        ADDR.parse().unwrap(),
        ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap()),
        Host::in_process(Arc::clone(&source)),
        Arc::new(Store::open_in_memory().unwrap()),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app.router();
    Harness {
        app,
        router,
        source,
    }
}

fn program(name: &str, pid: u32, sent: u64, received: u64) -> ProgramBytes {
    ProgramBytes {
        pid,
        process: ProcessLabel::Named(name.to_owned()),
        sent,
        received,
        remote: "0.0.0.0".parse().unwrap(),
    }
}

async fn traffic(h: &Harness) -> Value {
    let request = Request::builder()
        .uri("/api/v1/traffic")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn says_traffic_is_unavailable_when_the_source_cannot_measure_it() {
    let mut h = harness().await;
    h.app.poll_now().await;
    assert_eq!(
        traffic(&h).await,
        json!({ "available": false, "items": [] })
    );
}

#[tokio::test]
async fn lists_the_programs_that_moved_data_between_two_readings() {
    let mut h = harness().await;
    // The first reading only starts the clock: bytes counted before it have no time to divide by.
    h.source
        .set_program_traffic(Some(vec![program("early", 9, 5, 5)]));
    h.app.poll_now().await;
    assert_eq!(traffic(&h).await, json!({ "available": true, "items": [] }));

    h.source.set_program_traffic(Some(vec![
        program("chrome", 1, 1_000, 50_000),
        program("chrome", 2, 0, 50_000),
        program("steam", 3, 0, 1_000),
    ]));
    // Real time passes between the readings, so only the shape of the answer is fixed.
    tokio::time::sleep(Duration::from_millis(20)).await;
    h.app.poll_now().await;

    let body = traffic(&h).await;
    assert_eq!(body["available"], true);
    let items = body["items"].as_array().unwrap();
    let names: Vec<&str> = items
        .iter()
        .map(|item| item["program"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["chrome", "steam"]);
    assert!(items[0]["downloadBytesPerSec"].as_u64().unwrap() > 0);
    assert!(items[0]["uploadBytesPerSec"].as_u64().unwrap() > 0);
    assert_eq!(items[1]["uploadBytesPerSec"], 0);
}

#[tokio::test]
async fn needs_the_token() {
    let h = harness().await;
    let request = Request::builder()
        .uri("/api/v1/traffic")
        .header(header::HOST, ADDR)
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

fn connection(remote: &str) -> RawConnection {
    RawConnection {
        local_ip: "192.168.1.57".parse().unwrap(),
        local_port: 50_000,
        remote_ip: remote.parse().unwrap(),
        remote_port: 443,
        state: TcpState::Established,
        pid: 100,
        process: ProcessLabel::Named("chrome".to_owned()),
    }
}

async fn connections(h: &Harness) -> Value {
    let request = Request::builder()
        .uri("/api/v1/connections")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn shows_a_website_name_for_an_address_a_program_looked_up() {
    let mut h = harness().await;
    h.source.set_connections(vec![
        connection("142.250.74.46"),
        connection("93.184.216.34"),
    ]);
    h.app.poll_now().await;
    let before = connections(&h).await;
    assert_eq!(before["items"][0]["remoteKind"], "internet");

    h.source.set_dns_answers(vec![DnsAnswer {
        pid: 100,
        name: "www.youtube.com".to_owned(),
        addresses: vec!["142.250.74.46".parse().unwrap()],
    }]);
    h.app.poll_now().await;

    let after = connections(&h).await;
    let items = after["items"].as_array().unwrap();
    assert_eq!(items[0]["remoteKind"], "website");
    assert_eq!(items[0]["remoteName"], "www.youtube.com");
    // An address nobody looked up stays "Internet".
    assert_eq!(items[1]["remoteKind"], "internet");
    assert_eq!(items[1]["remoteName"], "Internet");

    // The name is remembered while the lookup is not repeated.
    h.app.poll_now().await;
    assert_eq!(
        connections(&h).await["items"][0]["remoteName"],
        "www.youtube.com"
    );
}
