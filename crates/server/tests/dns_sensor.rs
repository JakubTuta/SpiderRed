//! The DNS sensor (ADR-027): the switch, the ports, the relay and the status, with a fake
//! operating system and a fake name server on loopback.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, Response, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spiderred_core::api::{AdapterKind, BackendMode};
use spiderred_core::dns_sensor::SELF_TEST_NAME;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::lan::dns::{QueryType, build_query, first_question, parse_header, set_id};
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{CallerRights, HostFacts, RawNetwork};
use spiderred_server::{ApiToken, App, ServerConfig};
use spiderred_store::Store;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream, UdpSocket};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);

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

/// A name server on loopback, over UDP and TCP on one port. It answers every lookup with an
/// address, and the self-test name with "no such name".
struct Upstream {
    port: u16,
    /// The lookups it received, as they were on the wire.
    received: Arc<Mutex<Vec<Vec<u8>>>>,
    /// The answers it sent, as they were on the wire.
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
    silent: Arc<AtomicBool>,
    /// Answers "server failure" to every lookup.
    failing: Arc<AtomicBool>,
    /// How long it waits before it answers, in milliseconds.
    delay_ms: Arc<AtomicU64>,
    /// Sends a forged answer just before the real one: one of the `FORGED_*` numbers, or 0.
    forging: Arc<AtomicU8>,
    /// Answers over UDP with "too big for UDP, ask again over TCP" (the TC bit).
    truncating: Arc<AtomicBool>,
}

/// What is wrong with a forged answer. The forged answer says 66.66.66.66.
const FORGED_ID: u8 = 1;
const FORGED_QUESTION: u8 = 2;
const FORGED_NOT_AN_ANSWER: u8 = 3;
const FORGED_SOURCE: u8 = 4;

impl Upstream {
    async fn start() -> Self {
        // The same port number for both; another test may have the TCP side, so try again.
        let mut sockets = None;
        for _ in 0..100 {
            let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let port = udp.local_addr().unwrap().port();
            if let Ok(tcp) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
                sockets = Some((udp, tcp, port));
                break;
            }
        }
        let (udp, tcp, port) = sockets.expect("a port that is free for UDP and TCP");
        let upstream = Self {
            port,
            received: Arc::default(),
            sent: Arc::default(),
            silent: Arc::default(),
            failing: Arc::default(),
            delay_ms: Arc::default(),
            forging: Arc::default(),
            truncating: Arc::default(),
        };
        let (received, sent, silent, failing, delay_ms, forging, truncating) = (
            Arc::clone(&upstream.received),
            Arc::clone(&upstream.sent),
            Arc::clone(&upstream.silent),
            Arc::clone(&upstream.failing),
            Arc::clone(&upstream.delay_ms),
            Arc::clone(&upstream.forging),
            Arc::clone(&upstream.truncating),
        );
        let udp = Arc::new(udp);
        tokio::spawn(async move {
            let mut buffer = vec![0_u8; 4096];
            loop {
                let Ok((length, from)) = udp.recv_from(&mut buffer).await else {
                    continue;
                };
                let query = buffer[..length].to_vec();
                received.lock().unwrap().push(query.clone());
                if silent.load(Ordering::Relaxed) {
                    continue;
                }
                let mut reply = answer_for(&query);
                if failing.load(Ordering::Relaxed) {
                    reply = server_failure_for(&query);
                }
                if truncating.load(Ordering::Relaxed) {
                    reply[2] |= 0x02;
                    // A truncated answer carries no records.
                    reply.truncate(query.len());
                    reply[6..8].copy_from_slice(&[0, 0]);
                }
                let wait = Duration::from_millis(delay_ms.load(Ordering::Relaxed));
                let forged = forging.load(Ordering::Relaxed);
                if forged != 0 {
                    let forgery = forged_answer(&query, forged);
                    if forged == FORGED_SOURCE {
                        // From a port the sensor never asked.
                        let stranger = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
                        let _ = stranger.send_to(&forgery, from).await;
                    } else {
                        let _ = udp.send_to(&forgery, from).await;
                    }
                }
                let (udp, sent) = (Arc::clone(&udp), Arc::clone(&sent));
                tokio::spawn(async move {
                    tokio::time::sleep(wait).await;
                    sent.lock().unwrap().push(reply.clone());
                    let _ = udp.send_to(&reply, from).await;
                });
            }
        });
        let (received, sent) = (Arc::clone(&upstream.received), Arc::clone(&upstream.sent));
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = tcp.accept().await else {
                    continue;
                };
                let (received, sent) = (Arc::clone(&received), Arc::clone(&sent));
                tokio::spawn(async move {
                    let mut length = [0_u8; 2];
                    if stream.read_exact(&mut length).await.is_err() {
                        return;
                    }
                    let mut query = vec![0_u8; usize::from(u16::from_be_bytes(length))];
                    if stream.read_exact(&mut query).await.is_err() {
                        return;
                    }
                    received.lock().unwrap().push(query.clone());
                    let reply = answer_for(&query);
                    sent.lock().unwrap().push(reply.clone());
                    let mut frame = u16::try_from(reply.len()).unwrap().to_be_bytes().to_vec();
                    frame.extend_from_slice(&reply);
                    let _ = stream.write_all(&frame).await;
                });
            }
        });
        upstream
    }

    fn received(&self) -> Vec<Vec<u8>> {
        self.received.lock().unwrap().clone()
    }

    fn sent(&self) -> Vec<Vec<u8>> {
        self.sent.lock().unwrap().clone()
    }
}

/// The answer a name server gives: one address, or "no such name" for the self-test name.
fn answer_for(query: &[u8]) -> Vec<u8> {
    let question = first_question(query).unwrap();
    let no_such_name = question
        .windows(SELF_TEST_NAME.len())
        .any(|window| window == SELF_TEST_NAME.as_bytes());
    let mut reply = query[..2].to_vec();
    reply.extend_from_slice(&[0x81, if no_such_name { 0x83 } else { 0x80 }]);
    reply.extend_from_slice(&[0, 1, 0, u8::from(!no_such_name), 0, 0, 0, 0]);
    reply.extend_from_slice(question);
    if !no_such_name {
        reply.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 93, 184, 216, 34]);
    }
    reply
}

/// An answer that says 66.66.66.66 and is wrong in the way `flaw` says. The wrong source is for
/// the caller to arrange: the answer itself is right.
fn forged_answer(query: &[u8], flaw: u8) -> Vec<u8> {
    let mut reply = answer_for(query);
    let end = reply.len();
    reply[end - 4..].copy_from_slice(&[66, 66, 66, 66]);
    match flaw {
        FORGED_ID => reply[0] ^= 0xFF,
        // The first letter of the name.
        FORGED_QUESTION => reply[13] ^= 0x01,
        FORGED_NOT_AN_ANSWER => reply[2] &= 0x7F,
        _ => {}
    }
    reply
}

/// "Server failure" for `query`, as a name server in trouble sends it.
fn server_failure_for(query: &[u8]) -> Vec<u8> {
    let question = first_question(query).unwrap();
    let mut reply = query[..2].to_vec();
    reply.extend_from_slice(&[0x81, 0x82, 0, 1, 0, 0, 0, 0, 0, 0]);
    reply.extend_from_slice(question);
    reply
}

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
    upstream: Upstream,
    /// The name servers after the first one, when a test asks for more than one.
    later: Vec<Upstream>,
}

/// How long a lookup may take in all, and how long the first name server is alone with it.
const BUDGET: Duration = Duration::from_millis(600);
const HEDGE: Duration = Duration::from_millis(100);

fn config(
    mode: BackendMode,
    upstreams: &[&Upstream],
    hedge: Duration,
    tcp_idle: Duration,
) -> ServerConfig {
    ServerConfig {
        mode,
        dns_upstream_addresses: upstreams
            .iter()
            .map(|upstream| SocketAddr::from((Ipv4Addr::LOCALHOST, upstream.port)))
            .collect(),
        dns_lookup_budget: BUDGET,
        dns_hedge_delay: hedge,
        dns_tcp_idle: tcp_idle,
        ..ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap())
    }
}

async fn harness_in(mode: BackendMode) -> Harness {
    harness_with(mode, 1, HEDGE).await
}

/// `count` name servers, each on a port of its own, and a hedge delay.
async fn harness_with(mode: BackendMode, count: usize, hedge: Duration) -> Harness {
    harness_idle(mode, count, hedge, Duration::from_secs(5)).await
}

/// Like [`harness_with`], and a TCP connection that sends nothing is closed after `tcp_idle`.
async fn harness_idle(
    mode: BackendMode,
    count: usize,
    hedge: Duration,
    tcp_idle: Duration,
) -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    let upstream = Upstream::start().await;
    let mut later = Vec::new();
    for _ in 1..count {
        later.push(Upstream::start().await);
    }
    let all: Vec<&Upstream> = std::iter::once(&upstream).chain(later.iter()).collect();
    let app = App::new(
        ADDR.parse().unwrap(),
        config(mode, &all, hedge, tcp_idle),
        Arc::clone(&source) as _,
        Arc::new(Store::open_in_memory().unwrap()),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    // The address a request came from is how the service finds out who sent it.
    let router = app
        .router()
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    Harness {
        app,
        router,
        source,
        upstream,
        later,
    }
}

async fn harness() -> Harness {
    harness_in(BackendMode::Service).await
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
    (response.status(), json_of(response).await)
}

async fn set_sensor(router: &Router, on: bool) -> Response<Body> {
    send(
        router,
        request("PATCH", "/api/v1/settings")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "dnsSensor": on }).to_string()))
            .unwrap(),
    )
    .await
}

async fn status(router: &Router) -> Value {
    get_json(router, "/api/v1/lookups").await.1
}

/// Switches the sensor on and lets it look at the network once.
async fn turn_on(h: &mut Harness) {
    assert_eq!(set_sensor(&h.router, true).await.status(), StatusCode::OK);
    h.app.dns_sensor_now().await;
}

/// A lookup for `name`, as a device sends it.
fn lookup(id: u16, name: &str) -> Vec<u8> {
    let mut packet = build_query(id, name, QueryType::A, false).unwrap();
    packet[2] |= 0x01; // recursion desired
    packet
}

/// Sends `query` over UDP to the sensor and waits for the answer.
async fn ask(target: SocketAddr, query: &[u8]) -> Option<Vec<u8>> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    socket.send_to(query, target).await.unwrap();
    let mut buffer = vec![0_u8; 4096];
    match timeout(Duration::from_secs(3), socket.recv_from(&mut buffer)).await {
        Ok(Ok((length, _))) => Some(buffer[..length].to_vec()),
        _ => None,
    }
}

fn sensor_port(h: &Harness) -> SocketAddr {
    *h.source.dns_listener_addrs().last().unwrap()
}

#[tokio::test]
async fn is_off_and_closed_until_it_is_switched_on() {
    let mut h = harness().await;
    h.app.dns_sensor_now().await;
    let status = status(&h.router).await;
    assert_eq!(status["state"], "off");
    assert!(h.source.dns_listener_requests().is_empty());
    assert!(
        !h.source.firewall_calls().contains(&true),
        "no rule is ever opened while it is off"
    );
}

#[tokio::test]
async fn refuses_to_turn_on_without_the_background_helper() {
    let h = harness_in(BackendMode::InProcess).await;
    let response = set_sensor(&h.router, true).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = json_of(response).await;
    assert_eq!(body["type"], "urn:spiderred:problem:needs-service");

    let (_, settings) = get_json(&h.router, "/api/v1/settings").await;
    assert_eq!(settings["dnsSensor"], false, "nothing was saved");
    // Turning it off is always allowed.
    assert_eq!(set_sensor(&h.router, false).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn needs_an_administrator_to_switch_the_sensor_on_or_off() {
    let mut h = harness().await;
    turn_on(&mut h).await;

    for rights in [CallerRights::Standard, CallerRights::Unknown] {
        h.source.set_caller_rights(rights);
        for on in [false, true] {
            let response = set_sensor(&h.router, on).await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{rights:?} {on}");
            let body = json_of(response).await;
            assert_eq!(body["type"], "urn:spiderred:problem:needs-admin");
        }
    }
    let (_, settings) = get_json(&h.router, "/api/v1/settings").await;
    assert_eq!(settings["dnsSensor"], true, "nothing was saved");

    // Other settings stay open to every user.
    let response = send(
        &h.router,
        request("PATCH", "/api/v1/settings")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "notifyNewDevices": false }).to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    h.source.set_caller_rights(CallerRights::Administrator);
    assert_eq!(set_sensor(&h.router, false).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn opens_the_firewall_and_the_ports_when_turned_on() {
    let mut h = harness().await;
    turn_on(&mut h).await;

    assert_eq!(
        h.source.dns_listener_requests(),
        vec![Ipv4Addr::new(192, 168, 1, 57)]
    );
    assert!(h.source.firewall_calls().ends_with(&[true]));

    let status = status(&h.router).await;
    assert_eq!(status["state"], "running");
    assert_eq!(status["answering"], true, "the self-test got an answer");
    assert_eq!(status["address"], "192.168.1.57");
    assert_eq!(status["backup"], "192.168.1.1");
    assert_eq!(status["upstreams"], json!(["192.168.1.1"]));
    assert!(status["problem"].is_null());
    assert!(status["checkedAt"].as_str().unwrap().ends_with('Z'));
}

#[tokio::test]
async fn passes_a_lookup_on_and_the_answer_back_unchanged_except_for_the_id() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    let before = h.upstream.sent().len();

    let answer = ask(sensor_port(&h), &lookup(0x1111, "www.example.com"))
        .await
        .expect("an answer");

    let header = parse_header(&answer).unwrap();
    assert_eq!(header.id, 0x1111, "the device gets its own id back");
    assert!(header.is_response);
    assert_eq!(header.rcode, 0);

    let received = h.upstream.received();
    let asked = received.last().unwrap();
    assert_ne!(
        parse_header(asked).unwrap().id,
        0x1111,
        "the name server saw a new id"
    );
    assert_eq!(
        &asked[2..],
        &lookup(0, "www.example.com")[2..],
        "the question is untouched"
    );

    let sent = h.upstream.sent();
    assert_eq!(sent.len(), before + 1);
    let mut original = sent.last().unwrap().clone();
    set_id(&mut original, 0x1111);
    assert_eq!(
        answer, original,
        "the answer is byte for byte the name server's"
    );
}

#[tokio::test]
async fn passes_a_lookup_on_over_tcp_too() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    let port = sensor_port(&h);

    let mut stream = TcpStream::connect(port).await.unwrap();
    let query = lookup(0x2222, "tcp.example.com");
    let mut frame = u16::try_from(query.len()).unwrap().to_be_bytes().to_vec();
    frame.extend_from_slice(&query);
    stream.write_all(&frame).await.unwrap();

    let mut length = [0_u8; 2];
    timeout(Duration::from_secs(3), stream.read_exact(&mut length))
        .await
        .expect("an answer in time")
        .unwrap();
    let mut answer = vec![0_u8; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut answer).await.unwrap();

    let header = parse_header(&answer).unwrap();
    assert_eq!(header.id, 0x2222);
    assert_eq!(header.rcode, 0);
    assert_eq!(&answer, h.upstream.sent().last().unwrap());

    // The same connection takes a second lookup.
    let query = lookup(0x3333, "again.example.com");
    let mut frame = u16::try_from(query.len()).unwrap().to_be_bytes().to_vec();
    frame.extend_from_slice(&query);
    stream.write_all(&frame).await.unwrap();
    stream.read_exact(&mut length).await.unwrap();
    let mut answer = vec![0_u8; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut answer).await.unwrap();
    assert_eq!(parse_header(&answer).unwrap().id, 0x3333);
}

#[tokio::test]
async fn answers_server_failure_when_no_name_server_answers() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    h.upstream.silent.store(true, Ordering::Relaxed);

    let started = std::time::Instant::now();
    let answer = ask(sensor_port(&h), &lookup(0x4444, "silent.example.com"))
        .await
        .expect("an answer, not silence");

    let header = parse_header(&answer).unwrap();
    assert_eq!(header.id, 0x4444);
    assert!(header.is_response);
    assert_eq!(header.rcode, 2, "server failure");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the device is not kept waiting"
    );
}

/// The address in an answer of `address_of`'s kind: the one the fake name servers give.
fn is_the_usual_answer(answer: &[u8]) -> bool {
    answer.ends_with(&[93, 184, 216, 34])
}

#[tokio::test]
async fn asks_the_next_name_server_when_the_first_stays_quiet() {
    let mut h = harness_with(BackendMode::Service, 2, HEDGE).await;
    turn_on(&mut h).await;
    h.upstream.silent.store(true, Ordering::Relaxed);
    let (first_before, later_before) = (h.upstream.received().len(), h.later[0].received().len());

    let started = std::time::Instant::now();
    let answer = ask(sensor_port(&h), &lookup(0x5001, "quiet.example.com"))
        .await
        .expect("an answer");

    assert!(
        is_the_usual_answer(&answer),
        "the second name server answered"
    );
    assert_eq!(parse_header(&answer).unwrap().id, 0x5001);
    assert!(
        started.elapsed() < BUDGET.mul_f32(0.6),
        "the second name server was asked after the hedge delay, not after the budget"
    );
    assert_eq!(h.upstream.received().len(), first_before + 1);
    assert_eq!(h.later[0].received().len(), later_before + 1);
}

#[tokio::test]
async fn keeps_the_answer_of_a_slow_name_server_that_comes_after_the_next_was_asked() {
    let mut h = harness_with(BackendMode::Service, 2, HEDGE).await;
    turn_on(&mut h).await;
    h.upstream.delay_ms.store(180, Ordering::Relaxed);
    h.later[0].silent.store(true, Ordering::Relaxed);
    let later_before = h.later[0].received().len();

    let answer = ask(sensor_port(&h), &lookup(0x5002, "slow.example.com"))
        .await
        .expect("an answer");

    assert!(is_the_usual_answer(&answer));
    assert_eq!(
        h.later[0].received().len(),
        later_before + 1,
        "it was asked as well"
    );
}

const FORGERIES: [(u8, &str); 4] = [
    (FORGED_ID, "an answer with another id"),
    (FORGED_QUESTION, "an answer to another question"),
    (FORGED_NOT_AN_ANSWER, "a packet that is not an answer"),
    (FORGED_SOURCE, "an answer from a port nobody asked"),
];

#[tokio::test]
async fn passes_the_too_big_flag_on_so_the_device_asks_again_over_tcp() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    h.upstream.truncating.store(true, Ordering::Relaxed);
    let query = lookup(0x5005, "big.example.com");

    let over_udp = ask(sensor_port(&h), &query).await.expect("an answer");
    let header = parse_header(&over_udp).unwrap();
    assert!(header.truncated, "the device is told to come back over TCP");
    assert_eq!(header.id, 0x5005);
    assert!(!is_the_usual_answer(&over_udp), "no answer is in it");

    let over_tcp = ask_over_tcp(Ipv4Addr::LOCALHOST, sensor_port(&h), &query)
        .await
        .expect("an answer over TCP");
    assert!(!parse_header(&over_tcp).unwrap().truncated);
    assert!(is_the_usual_answer(&over_tcp), "the whole answer");
}

#[tokio::test]
async fn waits_for_the_real_answer_after_a_forged_one() {
    for (flaw, what) in FORGERIES {
        let mut h = harness().await;
        turn_on(&mut h).await;
        h.upstream.forging.store(flaw, Ordering::Relaxed);
        // The forgery comes first, the real answer a little later.
        h.upstream.delay_ms.store(80, Ordering::Relaxed);

        let answer = ask(sensor_port(&h), &lookup(0x5003, "forged.example.com"))
            .await
            .expect("an answer");

        assert!(is_the_usual_answer(&answer), "{what} was taken");
        assert_eq!(parse_header(&answer).unwrap().id, 0x5003, "{what}");
    }
}

#[tokio::test]
async fn takes_no_forged_answer_when_the_real_one_does_not_come() {
    for (flaw, what) in FORGERIES {
        let mut h = harness().await;
        turn_on(&mut h).await;
        h.upstream.forging.store(flaw, Ordering::Relaxed);
        h.upstream.delay_ms.store(5_000, Ordering::Relaxed);

        let answer = ask(sensor_port(&h), &lookup(0x5004, "forged.example.com"))
            .await
            .expect("an answer");

        assert!(!answer.ends_with(&[66, 66, 66, 66]), "{what} was taken");
        assert_eq!(
            parse_header(&answer).unwrap().rcode,
            2,
            "{what}: the device is told the lookup failed"
        );
    }
}

#[tokio::test]
async fn asks_the_next_name_server_at_once_when_the_first_says_server_failure() {
    // The hedge delay is longer than the budget: only the failure can send it on.
    let mut h = harness_with(BackendMode::Service, 2, Duration::from_secs(10)).await;
    turn_on(&mut h).await;
    h.upstream.failing.store(true, Ordering::Relaxed);

    let answer = ask(sensor_port(&h), &lookup(0x5003, "failing.example.com"))
        .await
        .expect("an answer");

    assert!(
        is_the_usual_answer(&answer),
        "the second name server answered"
    );
    assert_eq!(parse_header(&answer).unwrap().rcode, 0);
}

#[tokio::test]
async fn tells_the_device_server_failure_when_every_name_server_fails() {
    let mut h = harness_with(BackendMode::Service, 2, HEDGE).await;
    turn_on(&mut h).await;
    h.upstream.failing.store(true, Ordering::Relaxed);
    h.later[0].failing.store(true, Ordering::Relaxed);

    let started = std::time::Instant::now();
    let answer = ask(sensor_port(&h), &lookup(0x5004, "failing.example.com"))
        .await
        .expect("an answer");

    let header = parse_header(&answer).unwrap();
    assert_eq!((header.id, header.rcode), (0x5004, 2));
    assert!(
        started.elapsed() < BUDGET.mul_f32(0.6),
        "no need to wait for the budget when everybody has answered"
    );
}

#[tokio::test]
async fn gives_up_at_the_budget_when_every_name_server_stays_quiet() {
    let mut h = harness_with(BackendMode::Service, 3, HEDGE).await;
    turn_on(&mut h).await;
    h.upstream.silent.store(true, Ordering::Relaxed);
    for later in &h.later {
        later.silent.store(true, Ordering::Relaxed);
    }

    let started = std::time::Instant::now();
    let answer = ask(sensor_port(&h), &lookup(0x5005, "nobody.example.com"))
        .await
        .expect("an answer, not silence");

    assert_eq!(parse_header(&answer).unwrap().rcode, 2);
    let took = started.elapsed();
    assert!(
        took >= BUDGET.mul_f32(0.9),
        "it tried until the budget: {took:?}"
    );
    assert!(took < BUDGET * 2, "and no longer: {took:?}");
}

#[tokio::test]
async fn asks_each_name_server_once_over_tcp_within_the_budget() {
    let mut h = harness_with(BackendMode::Service, 2, HEDGE).await;
    turn_on(&mut h).await;
    // A name server that takes the connection and never answers.
    h.upstream.silent.store(true, Ordering::Relaxed);

    let mut stream = TcpStream::connect(sensor_port(&h)).await.unwrap();
    let query = lookup(0x5006, "tcp.example.com");
    let mut frame = u16::try_from(query.len()).unwrap().to_be_bytes().to_vec();
    frame.extend_from_slice(&query);
    stream.write_all(&frame).await.unwrap();
    let mut length = [0_u8; 2];
    timeout(Duration::from_secs(3), stream.read_exact(&mut length))
        .await
        .expect("an answer in time")
        .unwrap();
    let mut answer = vec![0_u8; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut answer).await.unwrap();

    assert_eq!(parse_header(&answer).unwrap().id, 0x5006);
    assert_eq!(parse_header(&answer).unwrap().rcode, 0);
}

/// Sends `query` over TCP from `from` and reads the answer. `None` when the connection is
/// closed without one.
async fn ask_over_tcp(from: Ipv4Addr, target: SocketAddr, query: &[u8]) -> Option<Vec<u8>> {
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind(SocketAddr::from((from, 0))).unwrap();
    let mut stream = socket.connect(target).await.ok()?;
    let mut frame = u16::try_from(query.len()).unwrap().to_be_bytes().to_vec();
    frame.extend_from_slice(query);
    let _ = stream.write_all(&frame).await;
    let mut length = [0_u8; 2];
    timeout(Duration::from_secs(1), stream.read_exact(&mut length))
        .await
        .ok()?
        .ok()?;
    let mut answer = vec![0_u8; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut answer).await.ok()?;
    Some(answer)
}

#[tokio::test]
async fn closes_a_tcp_connection_that_sends_nothing_and_frees_its_place() {
    let mut h = harness_idle(BackendMode::Service, 1, HEDGE, Duration::from_millis(300)).await;
    turn_on(&mut h).await;
    let target = sensor_port(&h);
    let noisy = Ipv4Addr::new(127, 0, 0, 2);

    // Four connections that say nothing fill the places of this device.
    let mut idle = Vec::new();
    for _ in 0..4 {
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind(SocketAddr::from((noisy, 0))).unwrap();
        idle.push(socket.connect(target).await.unwrap());
    }

    for stream in &mut idle {
        let mut byte = [0_u8; 1];
        let read = timeout(Duration::from_secs(2), stream.read(&mut byte))
            .await
            .expect("the sensor closes the connection after a short while");
        assert_eq!(read.unwrap(), 0, "closed, nothing was sent back");
    }
    let answered = ask_over_tcp(noisy, target, &lookup(0x6004, "after.example.com")).await;
    assert!(answered.is_some(), "the places are free again");
}

#[tokio::test]
async fn lets_one_device_hold_four_tcp_connections_and_keeps_the_others_in() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    let target = sensor_port(&h);
    let noisy = Ipv4Addr::new(127, 0, 0, 2);

    // Four connections that say nothing, from one device.
    let mut idle = Vec::new();
    for _ in 0..4 {
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind(SocketAddr::from((noisy, 0))).unwrap();
        idle.push(socket.connect(target).await.unwrap());
    }

    let fifth = ask_over_tcp(noisy, target, &lookup(0x6001, "fifth.example.com")).await;
    assert!(
        fifth.is_none(),
        "a fifth connection of one device is closed"
    );
    let other = ask_over_tcp(
        Ipv4Addr::new(127, 0, 0, 3),
        target,
        &lookup(0x6002, "other.example.com"),
    )
    .await
    .expect("another device is answered");
    assert_eq!(parse_header(&other).unwrap().id, 0x6002);

    // A place comes free when a connection closes.
    drop(idle.pop());
    let mut answered = None;
    for _ in 0..20 {
        answered = ask_over_tcp(noisy, target, &lookup(0x6003, "again.example.com")).await;
        if answered.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(answered.is_some(), "the device may connect again");
}

#[tokio::test]
async fn keeps_answering_while_a_device_sends_datagrams_that_are_too_big() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    let target = sensor_port(&h);

    // On Windows a datagram bigger than the buffer makes the read fail. The sensor must go on
    // with the next datagram at once: the operating system keeps only a few in its buffer, and a
    // lookup that comes while the buffer is full is lost.
    let noisy = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    for _ in 0..40 {
        noisy.send_to(&[0_u8; 6000], target).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(150)).await;

    let started = std::time::Instant::now();
    let answer = ask(target, &lookup(0x2222, "www.example.com")).await;

    assert!(answer.is_some(), "the lookup is answered");
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "the answer took {:?}: a datagram that is too big must not cost the others time",
        started.elapsed()
    );
}

#[tokio::test]
async fn ignores_what_is_not_a_lookup() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    let before = h.upstream.received().len();

    let mut answer_packet = lookup(5, "example.com");
    answer_packet[2] |= 0x80; // an answer, not a question
    assert!(ask(sensor_port(&h), &answer_packet).await.is_none());
    assert!(ask(sensor_port(&h), &[1, 2, 3]).await.is_none());
    assert_eq!(h.upstream.received().len(), before, "nothing was passed on");
}

#[tokio::test]
async fn counts_lookups_but_not_its_own_self_test() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    assert_eq!(status(&h.router).await["lookupsLastHour"], 0);

    for id in 0..3 {
        ask(sensor_port(&h), &lookup(id, "counted.example.com"))
            .await
            .unwrap();
    }
    h.app.dns_sensor_now().await;
    let status = status(&h.router).await;
    assert_eq!(status["lookupsLastHour"], 3);
    assert!(
        status["lastLookupAt"].is_null(),
        "this PC asking is not another device"
    );
}

#[tokio::test]
async fn closes_the_ports_and_the_firewall_when_turned_off() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    let port = sensor_port(&h);
    assert!(ask(port, &lookup(1, "example.com")).await.is_some());

    assert_eq!(set_sensor(&h.router, false).await.status(), StatusCode::OK);
    h.app.dns_sensor_now().await;

    assert_eq!(status(&h.router).await["state"], "off");
    assert_eq!(h.source.firewall_calls().last(), Some(&false));
    assert!(
        ask(port, &lookup(2, "example.com")).await.is_none(),
        "closed"
    );
}

#[tokio::test]
async fn says_so_when_another_program_holds_the_port() {
    let mut h = harness().await;
    h.source.set_dns_listener_error(Some(10048));
    turn_on(&mut h).await;

    let status = status(&h.router).await;
    assert_eq!(status["state"], "stopped");
    assert_eq!(status["problem"], "portInUse");
    assert_eq!(
        h.source.firewall_calls().last(),
        Some(&false),
        "nothing is left open"
    );
}

#[tokio::test]
async fn says_so_when_the_firewall_refuses() {
    let mut h = harness().await;
    h.source.set_dns_firewall_failing(true);
    turn_on(&mut h).await;

    let status = status(&h.router).await;
    assert_eq!(status["state"], "stopped");
    assert_eq!(status["problem"], "firewall");
    assert!(h.source.dns_listener_requests().is_empty());
}

#[tokio::test]
async fn says_so_when_there_is_no_home_network() {
    let mut h = harness().await;
    h.source.set_network(None);
    turn_on(&mut h).await;

    let status = status(&h.router).await;
    assert_eq!(status["state"], "stopped");
    assert_eq!(status["problem"], "noNetwork");
    assert!(h.source.dns_listener_requests().is_empty());
}

#[tokio::test]
async fn says_so_when_there_is_no_name_server_to_pass_lookups_on_to() {
    let mut h = harness().await;
    let mut net = network();
    net.dns_servers.clear();
    net.gateways.clear();
    h.source.set_network(Some(net));
    turn_on(&mut h).await;

    let status = status(&h.router).await;
    assert_eq!(status["problem"], "noUpstream");
}

#[tokio::test]
async fn opens_the_ports_again_when_the_address_changes() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    let mut moved = network();
    moved.local_ips = vec![ip("192.168.1.99")];
    h.source.set_network(Some(moved));
    h.app.dns_sensor_now().await;

    assert_eq!(
        h.source.dns_listener_requests(),
        vec![
            Ipv4Addr::new(192, 168, 1, 57),
            Ipv4Addr::new(192, 168, 1, 99)
        ]
    );
    let status = status(&h.router).await;
    assert_eq!(status["state"], "running");
    assert_eq!(status["address"], "192.168.1.99");
}

#[tokio::test]
async fn reports_a_name_server_that_does_not_answer() {
    let mut h = harness().await;
    h.upstream.silent.store(true, Ordering::Relaxed);
    turn_on(&mut h).await;

    let status = status(&h.router).await;
    assert_eq!(status["answering"], true, "the sensor itself answers");
    assert_eq!(status["problem"], "upstreamFailing");
}

#[tokio::test]
async fn reports_what_windows_says_about_this_pc() {
    let mut h = harness().await;
    h.source.set_host_facts(HostFacts {
        has_battery: Some(true),
        sleep_after: Some(Duration::from_mins(30)),
        network_is_public: Some(false),
        address_from_router: Some(true),
    });
    let mut net = network();
    net.dns_servers = vec![ip("192.168.1.57"), ip("192.168.1.1")];
    h.source.set_network(Some(net));
    turn_on(&mut h).await;

    let checks = status(&h.router).await["checks"].clone();
    assert_eq!(checks["hasBattery"], true);
    assert_eq!(checks["sleepsAfterMinutes"], 30);
    assert_eq!(checks["networkIsPublic"], false);
    assert_eq!(checks["addressFromRouter"], true);
    assert_eq!(checks["pcUsesItself"], true);
    assert_eq!(checks["backupNameServer"], true);
    assert_eq!(checks["ipv6NameServer"], false);
}

#[tokio::test]
async fn tells_the_desktop_when_it_stops_working() {
    let mut h = harness().await;
    turn_on(&mut h).await;
    let (_, before) = get_json(&h.router, "/api/v1/alerts").await;
    assert!(before["items"].as_array().unwrap().is_empty());

    h.source.set_network(None);
    h.app.dns_sensor_now().await;

    let (_, after) = get_json(&h.router, "/api/v1/alerts").await;
    let items = after["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["title"], "Name lookups stopped");
    assert!(items[0]["body"].as_str().unwrap().contains("backup"));

    // The same outage is not announced twice.
    h.app.dns_sensor_now().await;
    let (_, again) = get_json(&h.router, "/api/v1/alerts").await;
    assert_eq!(again["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn announces_changes_with_an_event() {
    let mut h = harness().await;
    let response = send(
        &h.router,
        request("GET", "/api/v1/events")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let mut body = response.into_body();

    turn_on(&mut h).await;

    let mut text = String::new();
    while !text.contains("lookups.changed") {
        let frame = timeout(Duration::from_secs(2), body.frame())
            .await
            .expect("an event within 2 seconds")
            .expect("stream still open")
            .expect("readable frame");
        if let Ok(data) = frame.into_data() {
            text.push_str(&String::from_utf8_lossy(&data));
        }
    }
}

#[tokio::test]
async fn needs_the_service_even_when_the_setting_was_saved_before() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    store
        .update_settings(&spiderred_core::api::UpdateSettingsRequest {
            dns_sensor: Some(true),
            ..Default::default()
        })
        .unwrap();
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    let upstream = Upstream::start().await;
    let mut app = App::new(
        ADDR.parse().unwrap(),
        config(
            BackendMode::InProcess,
            &[&upstream],
            HEDGE,
            Duration::from_secs(5),
        ),
        Arc::clone(&source) as _,
        store,
        CancellationToken::new(),
    )
    .await
    .unwrap();
    app.dns_sensor_now().await;

    let status = status(&app.router()).await;
    assert_eq!(status["state"], "needsService");
    assert!(source.dns_listener_requests().is_empty());
    assert!(source.firewall_calls().is_empty(), "no rule is touched");
}
