//! Plain words for programs and websites: in the live connections and in the history lists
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
use http_body_util::BodyExt;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use spiderred_core::api::{
    AboutSource, AdapterKind, ConnectionList, NamedUsageList, ServiceCategory,
};
use spiderred_core::etw::dns_client::DnsAnswer;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{
    ProcessLabel, ProgramBytes, ProgramFile, RawConnection, RawNetwork, TcpState,
};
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
    clock_ms: Arc<AtomicI64>,
}

impl Harness {
    /// Moves the history clock on.
    fn advance(&self, seconds: i64) {
        self.clock_ms.fetch_add(seconds * 1000, Ordering::SeqCst);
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
        store,
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let router = app.router();
    Harness {
        app,
        router,
        source,
        clock_ms,
    }
}

fn connection(program: &str, remote: &str) -> RawConnection {
    RawConnection {
        local_ip: ip("192.168.1.57"),
        local_port: 50_000,
        remote_ip: ip(remote),
        remote_port: 443,
        state: TcpState::Established,
        pid: 100,
        process: ProcessLabel::Named(program.to_owned()),
    }
}

fn program(name: &str, remote: &str, sent: u64, received: u64) -> ProgramBytes {
    ProgramBytes {
        pid: 100,
        process: ProcessLabel::Named(name.to_owned()),
        sent,
        received,
        remote: ip(remote),
    }
}

fn lookup(name: &str, address: &str) -> DnsAnswer {
    DnsAnswer {
        pid: 100,
        name: name.to_owned(),
        addresses: vec![ip(address)],
    }
}

fn file(program: &str, description: &str, company: &str) -> ProgramFile {
    ProgramFile {
        program: program.to_owned(),
        description: Some(description.to_owned()),
        company: Some(company.to_owned()),
    }
}

async fn get_body(h: &Harness, uri: &str) -> Vec<u8> {
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    bytes.to_vec()
}

/// Asks for `uri` and reads the answer as whatever type the `let` names.
macro_rules! get {
    ($harness:expr, $uri:expr) => {
        serde_json::from_slice(&get_body(&$harness, $uri).await).unwrap()
    };
}

/// One minute of traffic, saved. The first reading only starts the clock.
async fn use_network(h: &mut Harness, readings: Vec<ProgramBytes>) {
    h.source
        .set_program_traffic(Some(vec![program("early", "93.184.216.34", 1, 1)]));
    h.app.poll_now().await;
    h.advance(2);
    h.source.set_program_traffic(Some(readings));
    h.app.poll_now().await;
    h.app.flush_history_now().await;
}

#[tokio::test]
async fn explains_the_programs_and_websites_of_the_connections_once() {
    let mut h = harness().await;
    h.source
        .set_dns_answers(vec![lookup("www.youtube.com", "142.250.74.46")]);
    h.source.set_connections(vec![
        connection("msedge", "142.250.74.46"),
        connection("msedge", "142.250.74.46"),
        connection("hellotool", "93.184.216.34"),
    ]);
    h.app.poll_now().await;

    let list: ConnectionList = get!(h, "/api/v1/connections");
    assert_eq!(list.items.len(), 3);
    let edge = list.about.programs.get("msedge").unwrap();
    assert_eq!(edge.title, "Microsoft Edge");
    assert_eq!(edge.source, AboutSource::Directory);
    assert_eq!(edge.category, Some(ServiceCategory::Browser));
    let youtube = list.about.websites.get("www.youtube.com").unwrap();
    assert_eq!(youtube.title, "YouTube");
    assert!(
        !list.about.programs.contains_key("hellotool"),
        "nothing is known about it: {:?}",
        list.about
    );
    assert!(list.about.websites.len() == 1, "{:?}", list.about.websites);
}

#[tokio::test]
async fn says_what_a_program_file_says_for_a_program_the_directory_does_not_know() {
    let mut h = harness().await;
    h.source
        .set_program_files(vec![file("hellotool", "Hello Greeter", "Example Ltd")]);
    h.source
        .set_connections(vec![connection("hellotool", "93.184.216.34")]);
    h.app.poll_now().await;

    let list: ConnectionList = get!(h, "/api/v1/connections");
    let about = list.about.programs.get("hellotool").unwrap();
    assert_eq!(about.title, "Hello Greeter");
    assert_eq!(about.made_by.as_deref(), Some("Example Ltd"));
    assert_eq!(about.source, AboutSource::ProgramFile);
    assert_eq!(about.category, None);
    assert_eq!(
        about.explanation, None,
        "SpiderRed did not write these words"
    );
}

#[tokio::test]
async fn explains_programs_in_the_history_lists() {
    let mut h = harness().await;
    h.source
        .set_program_files(vec![file("hellotool", "Hello Greeter", "Example Ltd")]);
    use_network(
        &mut h,
        vec![
            program("msedge", "93.184.216.34", 100, 5_000),
            program("hellotool", "93.184.216.34", 100, 3_000),
            program("mystery", "93.184.216.34", 100, 1_000),
        ],
    )
    .await;

    let list: NamedUsageList = get!(h, "/api/v1/history/programs?range=day");
    let title = |name: &str| {
        list.items
            .iter()
            .find(|item| item.name == name)
            .unwrap_or_else(|| panic!("{name} is listed: {:?}", list.items))
            .about
            .as_ref()
            .map(|about| about.title.clone())
    };
    assert_eq!(title("msedge").as_deref(), Some("Microsoft Edge"));
    assert_eq!(title("hellotool").as_deref(), Some("Hello Greeter"));
    assert_eq!(title("mystery"), None);
    assert!(list.items.iter().all(|item| item.includes.is_empty()));
    let kinds: Vec<(ServiceCategory, u64)> = list
        .kinds
        .iter()
        .map(|kind| (kind.category, kind.received_bytes))
        .collect();
    assert_eq!(
        kinds,
        [(ServiceCategory::Browser, 5_000)],
        "a program that only describes itself has no kind"
    );
}

#[tokio::test]
async fn puts_the_websites_of_one_service_together_in_the_history() {
    let mut h = harness().await;
    h.source.set_dns_answers(vec![
        lookup("www.youtube.com", "142.250.74.46"),
        lookup("rr3---sn-abc.googlevideo.com", "142.250.74.47"),
        lookup("example.org", "93.184.216.34"),
    ]);
    use_network(
        &mut h,
        vec![
            program("msedge", "142.250.74.46", 10, 1_000),
            program("msedge", "142.250.74.47", 20, 9_000),
            program("msedge", "93.184.216.34", 30, 4_000),
            // An address nobody looked up has no website.
            program("msedge", "203.0.113.9", 40, 500),
        ],
    )
    .await;

    let list: NamedUsageList = get!(h, "/api/v1/history/websites?range=day");
    let names: Vec<&str> = list.items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["YouTube", "example.org"]);
    let youtube = list.items.first().unwrap();
    assert_eq!((youtube.received_bytes, youtube.sent_bytes), (10_000, 30));
    assert_eq!(
        youtube.includes,
        ["rr3---sn-abc.googlevideo.com", "www.youtube.com"]
    );
    assert_eq!(
        youtube.about.as_ref().map(|about| about.title.as_str()),
        Some("YouTube")
    );
    let other = list.items.get(1).unwrap();
    assert_eq!(other.about, None);
    assert!(other.includes.is_empty());
    assert_eq!(
        (list.other_received_bytes, list.other_sent_bytes),
        (500, 40),
        "everything else is what the total has beyond the listed groups"
    );
    assert_eq!(
        list.kinds.len(),
        1,
        "example.org has no kind: {:?}",
        list.kinds
    );
    let video = list.kinds.first().unwrap();
    assert_eq!(video.category, ServiceCategory::Streaming);
    assert_eq!((video.received_bytes, video.sent_bytes), (10_000, 30));
}

#[tokio::test]
async fn puts_unknown_websites_of_one_owner_together_in_the_history() {
    let mut h = harness().await;
    h.source.set_dns_answers(vec![
        lookup("a.cdn.sample.test", "198.51.100.1"),
        lookup("b.cdn.sample.test", "198.51.100.2"),
        lookup("www.sample.test", "198.51.100.3"),
        lookup("lonely.example.org", "198.51.100.4"),
    ]);
    use_network(
        &mut h,
        vec![
            program("msedge", "198.51.100.1", 1, 3_000),
            program("msedge", "198.51.100.2", 2, 2_000),
            program("msedge", "198.51.100.3", 3, 1_000),
            program("msedge", "198.51.100.4", 4, 500),
        ],
    )
    .await;

    let list: NamedUsageList = get!(h, "/api/v1/history/websites?range=day");
    let names: Vec<&str> = list.items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["sample.test", "lonely.example.org"]);
    let owner = list.items.first().unwrap();
    assert_eq!((owner.received_bytes, owner.sent_bytes), (6_000, 6));
    assert_eq!(
        owner.includes,
        ["a.cdn.sample.test", "b.cdn.sample.test", "www.sample.test"]
    );
    assert_eq!(owner.about, None);
    assert!(list.items.get(1).unwrap().includes.is_empty());
    assert!(list.kinds.is_empty(), "nothing here has a kind");
}

#[tokio::test]
async fn explains_a_program_by_its_file_after_a_restart() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    {
        let mut first = harness_on(Arc::clone(&store)).await;
        first
            .source
            .set_program_files(vec![file("hellotool", "Hello Greeter", "Example Ltd")]);
        use_network(
            &mut first,
            vec![program("hellotool", "93.184.216.34", 100, 3_000)],
        )
        .await;
    }

    // The new app never reads the file, yet it knows what the file said.
    let mut second = harness_on(Arc::clone(&store)).await;
    second
        .source
        .set_connections(vec![connection("hellotool", "93.184.216.34")]);
    second.app.poll_now().await;

    let list: ConnectionList = get!(second, "/api/v1/connections");
    let about = list.about.programs.get("hellotool").unwrap();
    assert_eq!(about.title, "Hello Greeter");
    let history: NamedUsageList = get!(second, "/api/v1/history/programs?range=day");
    assert_eq!(
        history
            .items
            .first()
            .and_then(|item| item.about.as_ref())
            .map(|about| about.title.as_str()),
        Some("Hello Greeter")
    );
}
