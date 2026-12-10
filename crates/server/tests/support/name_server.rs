//! What the tests of the home name server share: a fake name server on loopback, a server with a
//! fake operating system and a phone on the network, a clock that a test moves by hand, and the
//! lookups the tests send.
#![allow(
    dead_code,
    reason = "every test file uses some of these helpers, not all"
)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::StatusCode;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::json;
use spiderred_core::api::AdapterKind;
use spiderred_core::fake::{FakeHttpsFetch, FakeNetSource};
use spiderred_core::host::Host;
use spiderred_core::lan::dns::{QueryType, RecordData, build_query, first_question, parse_message};
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{NeighborState, RawNeighbor, RawNetwork};
use spiderred_server::{ApiToken, App, Clock, ServerConfig};
use spiderred_store::Store;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::harness_support::{ADDR, TOKEN, send_json};

pub const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);
pub const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);
pub const START: &str = "2026-12-03T10:00:00Z";

pub fn ip(text: &str) -> IpAddr {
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
/// address and remembers what it was asked.
pub struct Upstream {
    pub port: u16,
    received: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl Upstream {
    pub async fn start() -> Self {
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
        let received: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
        let seen = Arc::clone(&received);
        tokio::spawn(async move {
            let mut buffer = vec![0_u8; 4096];
            loop {
                let Ok((length, from)) = udp.recv_from(&mut buffer).await else {
                    continue;
                };
                let query = buffer[..length].to_vec();
                seen.lock().unwrap().push(query.clone());
                let _ = udp.send_to(&answer_for(&query), from).await;
            }
        });
        let seen = Arc::clone(&received);
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = tcp.accept().await else {
                    continue;
                };
                let seen = Arc::clone(&seen);
                tokio::spawn(async move {
                    let mut length = [0_u8; 2];
                    if stream.read_exact(&mut length).await.is_err() {
                        return;
                    }
                    let mut query = vec![0_u8; usize::from(u16::from_be_bytes(length))];
                    if stream.read_exact(&mut query).await.is_err() {
                        return;
                    }
                    seen.lock().unwrap().push(query.clone());
                    let reply = answer_for(&query);
                    let mut frame = u16::try_from(reply.len()).unwrap().to_be_bytes().to_vec();
                    frame.extend_from_slice(&reply);
                    let _ = stream.write_all(&frame).await;
                });
            }
        });
        Self { port, received }
    }

    pub fn asked(&self) -> usize {
        self.received.lock().unwrap().len()
    }
}

/// A name that the fake name server answers with an alias (CNAME) to [`CLOAKED_TARGET`].
pub const CLOAKED: &str = "metrics.shop.example";
/// Where [`CLOAKED`] leads: a name that a person may well block.
pub const CLOAKED_TARGET: &str = "t.adnet.example";

/// A name as it is written in a message, without compression.
fn wire_name(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for label in name.split('.') {
        out.push(u8::try_from(label.len()).unwrap());
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out
}

/// The answer a name server gives: one address, 93.184.216.34. For [`CLOAKED`] the address
/// comes after an alias.
fn answer_for(query: &[u8]) -> Vec<u8> {
    let question = first_question(query).unwrap();
    let asked = parse_message(query).unwrap().questions[0].name.text();
    let mut reply = query[..2].to_vec();
    if asked == CLOAKED {
        reply.extend_from_slice(&[0x81, 0x80, 0, 1, 0, 2, 0, 0, 0, 0]);
        reply.extend_from_slice(question);
        let target = wire_name(CLOAKED_TARGET);
        reply.extend_from_slice(&[0xC0, 0x0C, 0, 5, 0, 1, 0, 0, 0, 60]);
        reply.extend_from_slice(&u16::try_from(target.len()).unwrap().to_be_bytes());
        reply.extend_from_slice(&target);
        reply.extend_from_slice(&target);
        reply.extend_from_slice(&[0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 93, 184, 216, 34]);
        return reply;
    }
    reply.extend_from_slice(&[0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0]);
    reply.extend_from_slice(question);
    reply.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 93, 184, 216, 34]);
    reply
}

pub struct Harness {
    pub app: App,
    pub router: Router,
    pub source: Arc<FakeNetSource>,
    pub store: Arc<Store>,
    pub upstream: Upstream,
    pub now_ms: Arc<AtomicI64>,
    /// Answers the downloads of the block lists.
    pub fetch: Arc<FakeHttpsFetch>,
    /// Cancelled to stop the app, as when the service stops.
    pub shutdown: CancellationToken,
}

impl Harness {
    pub fn move_clock_seconds(&self, seconds: i64) {
        self.now_ms.fetch_add(seconds * 1000, Ordering::SeqCst);
    }

    /// The device ids of this PC and of the phone.
    pub fn device_ids(&self) -> (i64, i64) {
        let devices = self.store.list_devices().unwrap();
        let find = |mac| {
            devices
                .iter()
                .find(|device| device.mac == mac)
                .unwrap()
                .id
                .0
        };
        (find(PC), find(PHONE))
    }

    pub fn sensor_port(&self) -> SocketAddr {
        *self.source.dns_listener_addrs().last().unwrap()
    }

    /// Lets the Blocker look at the rules once, so the name server follows them.
    pub async fn settle(&mut self) {
        self.app.blocking_now().await;
    }
}

pub async fn harness() -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_neighbors(vec![
        RawNeighbor {
            interface_index: 16,
            ip: ip("192.168.1.20"),
            mac: PHONE,
            state: NeighborState::Reachable,
        },
        RawNeighbor {
            interface_index: 16,
            ip: ip("192.168.1.1"),
            mac: MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]),
            state: NeighborState::Reachable,
        },
    ]);
    let upstream = Upstream::start().await;
    let store = Arc::new(Store::open_in_memory().unwrap());
    let now_ms = Arc::new(AtomicI64::new(
        START.parse::<Timestamp>().unwrap().as_millisecond(),
    ));
    let mut config = ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap());
    config.time_zone = TimeZone::UTC.into();
    config.dns_upstream_addresses = vec![SocketAddr::from((Ipv4Addr::LOCALHOST, upstream.port))];
    config.dns_lookup_budget = Duration::from_millis(300);
    let fetch = Arc::new(FakeHttpsFetch::new());
    let shutdown = CancellationToken::new();
    let clock_ms = Arc::clone(&now_ms);
    config.clock = Clock::from_fn(move || {
        Timestamp::from_millisecond(clock_ms.load(Ordering::SeqCst)).unwrap()
    });
    let mut app = App::new(
        ADDR.parse().unwrap(),
        config,
        Host::service(Arc::clone(&source)).with_list_fetch(Arc::clone(&fetch) as _),
        Arc::clone(&store),
        shutdown.clone(),
    )
    .await
    .unwrap();
    let router = app
        .router()
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    app.poll_now().await;
    let (status, _) = send_json(
        &router,
        "PATCH",
        "/api/v1/settings",
        &json!({ "dnsSensor": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    app.dns_sensor_now().await;
    Harness {
        app,
        router,
        source,
        store,
        upstream,
        now_ms,
        fetch,
        shutdown,
    }
}

/// A lookup of type `kind` (1 is an address, 28 an IPv6 address) with "recursion desired".
pub fn lookup(id: u16, name: &str, kind: u16) -> Vec<u8> {
    let mut packet = build_query(id, name, QueryType::A, false).unwrap();
    packet[2] |= 0x01;
    let at = packet.len() - 4;
    packet[at..at + 2].copy_from_slice(&kind.to_be_bytes());
    packet
}

pub async fn ask(target: SocketAddr, query: &[u8]) -> Vec<u8> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    socket.send_to(query, target).await.unwrap();
    let mut buffer = vec![0_u8; 4096];
    let (length, _) = timeout(Duration::from_secs(3), socket.recv_from(&mut buffer))
        .await
        .expect("an answer in time")
        .unwrap();
    buffer[..length].to_vec()
}

/// Like [`ask`], from another loopback address, so the name server sees another device.
pub async fn ask_from(source: Ipv4Addr, target: SocketAddr, query: &[u8]) -> Vec<u8> {
    let socket = UdpSocket::bind((source, 0)).await.unwrap();
    socket.send_to(query, target).await.unwrap();
    let mut buffer = vec![0_u8; 4096];
    let (length, _) = timeout(Duration::from_secs(3), socket.recv_from(&mut buffer))
        .await
        .expect("an answer in time")
        .unwrap();
    buffer[..length].to_vec()
}

pub fn address_of(answer: &[u8]) -> Option<Ipv4Addr> {
    parse_message(answer)?
        .records
        .into_iter()
        .find_map(|record| match record.data {
            RecordData::A(address) => Some(address),
            _ => None,
        })
}
