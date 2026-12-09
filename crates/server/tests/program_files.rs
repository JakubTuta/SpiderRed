//! What program files say about themselves: read once, saved with the history, deleted with it
//! (ADR-025).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use spiderred_core::api::AdapterKind;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{ProcessLabel, ProgramBytes, ProgramFile, RawNetwork};
use spiderred_core::program_files::ProgramFileRow;
use spiderred_server::{ApiToken, App, Clock, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
/// The token the test servers accept (ADR-019).
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);

/// The history clock starts here and only moves when a test moves it.
const START: &str = "2026-12-02T10:00:00Z";

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
    store: Arc<Store>,
    clock_ms: Arc<AtomicI64>,
}

impl Harness {
    /// Moves the history clock on.
    fn advance(&self, seconds: i64) {
        self.clock_ms.fetch_add(seconds * 1000, Ordering::SeqCst);
    }

    /// What the store has saved about program files, by program.
    fn saved(&self) -> Vec<ProgramFileRow> {
        self.store.program_files().unwrap()
    }
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn network() -> RawNetwork {
    RawNetwork {
        interface_index: 16,
        adapter_name: "Ethernet".into(),
        adapter_description: "Test adapter".into(),
        kind: AdapterKind::Ethernet,
        mac: PC,
        local_ips: vec![ip("192.168.1.57")],
        ipv4_prefix_len: Some(24),
        gateways: vec![ip("192.168.1.1")],
        dns_servers: vec![ip("192.168.1.1")],
        ipv6_prefixes: Vec::new(),
    }
}

/// An app on a new in-memory store.
async fn harness() -> Harness {
    harness_on(Arc::new(Store::open_in_memory().unwrap())).await
}

/// An app on a store that may already have history, like after a restart.
async fn harness_on(store: Arc<Store>) -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    let clock_ms = Arc::new(AtomicI64::new(
        START.parse::<Timestamp>().unwrap().as_millisecond(),
    ));
    let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
    config.time_zone = TimeZone::UTC.into();
    config.clock = {
        let clock_ms = Arc::clone(&clock_ms);
        Clock::from_fn(move || {
            Timestamp::from_millisecond(clock_ms.load(Ordering::SeqCst)).unwrap()
        })
    };
    let app = App::new(
        ADDR.parse().unwrap(),
        config,
        Host::in_process(Arc::clone(&source)),
        Arc::clone(&store),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app.router();
    Harness {
        app,
        router,
        source,
        store,
        clock_ms,
    }
}

fn program(name: &str, sent: u64, received: u64) -> ProgramBytes {
    ProgramBytes {
        pid: 100,
        process: ProcessLabel::Named(name.to_owned()),
        sent,
        received,
        remote: ip("93.184.216.34"),
    }
}

fn file(program: &str, description: &str, company: &str) -> ProgramFile {
    ProgramFile {
        program: program.to_owned(),
        description: Some(description.to_owned()),
        company: Some(company.to_owned()),
    }
}

/// One minute of use by the given programs, saved. The first reading only starts the clock.
async fn use_programs(h: &mut Harness, programs: &[&str]) {
    h.source.set_program_traffic(Some(
        programs.iter().map(|name| program(name, 1, 1)).collect(),
    ));
    h.app.poll_now().await;
    h.advance(2);
    h.source.set_program_traffic(Some(
        programs
            .iter()
            .map(|name| program(name, 100, 1_000))
            .collect(),
    ));
    h.app.poll_now().await;
    h.app.flush_history_now().await;
}

async fn delete_history(h: &Harness) {
    let request = Request::builder()
        .method("DELETE")
        .uri("/api/v1/history")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn saves_what_a_program_file_says_with_the_history() {
    let mut h = harness().await;
    h.source
        .set_program_files(vec![file("hellotool", "Hello Greeter", "Example Ltd")]);
    use_programs(&mut h, &["hellotool"]).await;

    assert_eq!(
        h.saved(),
        [ProgramFileRow {
            program: "hellotool".to_owned(),
            description: Some("Hello Greeter".to_owned()),
            company: Some("Example Ltd".to_owned()),
            mixed: false,
        }]
    );
}

#[tokio::test]
async fn saves_nothing_for_a_program_that_used_no_network() {
    let mut h = harness().await;
    h.source
        .set_program_files(vec![file("quiettool", "Quiet Tool", "Example Ltd")]);
    use_programs(&mut h, &["hellotool"]).await;

    assert!(h.saved().is_empty(), "{:?}", h.saved());
}

#[tokio::test]
async fn does_not_save_a_program_the_directory_knows() {
    let mut h = harness().await;
    h.source.set_program_files(vec![
        file("chrome", "Not really a browser", "Somebody"),
        file("hellotool", "Hello Greeter", "Example Ltd"),
    ]);
    use_programs(&mut h, &["chrome", "hellotool"]).await;

    let saved: Vec<String> = h.saved().into_iter().map(|row| row.program).collect();
    assert_eq!(saved, ["hellotool"]);
}

#[tokio::test]
async fn saves_a_program_with_two_different_descriptions_as_mixed() {
    let mut h = harness().await;
    h.source.set_program_files(vec![
        file("setupx", "Setup for One", "One Ltd"),
        file("setupx", "Setup for Two", "Two Ltd"),
    ]);
    use_programs(&mut h, &["setupx"]).await;

    assert_eq!(
        h.saved(),
        [ProgramFileRow {
            program: "setupx".to_owned(),
            description: None,
            company: None,
            mixed: true,
        }]
    );
}

#[tokio::test]
async fn deletes_what_program_files_say_with_the_history() {
    let mut h = harness().await;
    h.source
        .set_program_files(vec![file("hellotool", "Hello Greeter", "Example Ltd")]);
    use_programs(&mut h, &["hellotool"]).await;
    assert_eq!(h.saved().len(), 1);

    delete_history(&h).await;
    assert!(h.saved().is_empty());

    // The minute still waiting in memory is forgotten too.
    h.app.flush_history_now().await;
    assert!(h.saved().is_empty());
}

#[tokio::test]
async fn keeps_what_program_files_say_after_a_restart() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    {
        let mut first = harness_on(Arc::clone(&store)).await;
        first
            .source
            .set_program_files(vec![file("hellotool", "Hello Greeter", "Example Ltd")]);
        use_programs(&mut first, &["hellotool"]).await;
    }

    // A new app on the same store starts with the saved row and does not read the file again.
    let mut second = harness_on(Arc::clone(&store)).await;
    assert_eq!(second.saved().len(), 1);
    use_programs(&mut second, &["hellotool"]).await;
    assert_eq!(second.saved().len(), 1, "the same row, not a second one");
    assert_eq!(
        second
            .saved()
            .first()
            .and_then(|row| row.description.as_deref()),
        Some("Hello Greeter")
    );
}

#[tokio::test]
async fn calls_a_description_mixed_when_a_file_says_something_else_than_the_saved_one() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    {
        let mut first = harness_on(Arc::clone(&store)).await;
        first
            .source
            .set_program_files(vec![file("hellotool", "Hello Greeter", "Example Ltd")]);
        use_programs(&mut first, &["hellotool"]).await;
    }

    // Only a monitor that loaded the saved row can see the conflict.
    let mut second = harness_on(Arc::clone(&store)).await;
    second
        .source
        .set_program_files(vec![file("hellotool", "Hello Greeter Pro", "Example Ltd")]);
    use_programs(&mut second, &["hellotool"]).await;
    let saved = second.saved();
    assert_eq!(saved.len(), 1);
    assert!(saved.first().is_some_and(|row| row.mixed));
    assert_eq!(
        saved.first().and_then(|row| row.description.as_deref()),
        None
    );
}
