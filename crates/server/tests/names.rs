//! Tests of device names found by "Search my network": mDNS, NetBIOS and reverse DNS, driven
//! with a fake operating system that answers UDP queries.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spiderred_core::api::AdapterKind;
use spiderred_core::discovery::allowed_udp_target;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::lan::dns::parse_message;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{RawNetwork, UdpQuery, UdpReply};
use spiderred_server::{App, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);
const TV: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e]);
const LAPTOP: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5f]);
const PRINTER: MacAddress = MacAddress::new([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x60]);

const TV_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 30);
const LAPTOP_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 31);
const PRINTER_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 32);

fn network(dns: &str) -> RawNetwork {
    RawNetwork {
        interface_index: 16,
        adapter_name: "Ethernet".into(),
        adapter_description: "Test adapter".into(),
        kind: AdapterKind::Ethernet,
        mac: PC,
        local_ips: vec!["192.168.1.57".parse().unwrap()],
        ipv4_prefix_len: Some(24),
        gateways: vec!["192.168.1.1".parse().unwrap()],
        dns_servers: vec![dns.parse().unwrap()],
    }
}

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
}

async fn harness(dns: &str) -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network(dns)));
    source.set_arp_replies(HashMap::from([
        (TV_IP, TV),
        (LAPTOP_IP, LAPTOP),
        (PRINTER_IP, PRINTER),
    ]));
    let config = ServerConfig {
        probe_spacing: Duration::ZERO,
        ..ServerConfig::default()
    };
    let app = App::new(
        ADDR.parse().unwrap(),
        config,
        Arc::clone(&source) as _,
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

async fn search_on(h: &Harness) {
    let request = Request::builder()
        .method("PATCH")
        .uri("/api/v1/settings")
        .header(header::HOST, ADDR)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "discoveryEnabled": true }).to_string()))
        .unwrap();
    h.router.clone().oneshot(request).await.unwrap();
}

async fn devices(h: &Harness) -> Value {
    let request = Request::builder()
        .uri("/api/v1/devices")
        .header(header::HOST, ADDR)
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// The device with this hardware address, from the API.
fn device(list: &Value, mac: MacAddress) -> &Value {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["mac"] == mac.to_string())
        .expect("the device is in the list")
}

// --- packets the fake network sends back ---

fn wire_name(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for label in name.trim_end_matches('.').split('.') {
        out.push(u8::try_from(label.len()).unwrap());
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out
}

fn record(name: &str, kind: u16, data: &[u8]) -> Vec<u8> {
    let mut out = wire_name(name);
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&[0x00, 0x01, 0, 0, 0, 120]);
    out.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
    out.extend_from_slice(data);
    out
}

fn ptr(name: &str, target: &str) -> Vec<u8> {
    record(name, 12, &wire_name(target))
}

fn srv(name: &str, host: &str) -> Vec<u8> {
    let mut data = vec![0, 0, 0, 0, 0x1F, 0x49];
    data.extend_from_slice(&wire_name(host));
    record(name, 33, &data)
}

fn txt(name: &str, entries: &[&str]) -> Vec<u8> {
    let data: Vec<u8> = entries
        .iter()
        .flat_map(|entry| {
            let mut out = vec![u8::try_from(entry.len()).unwrap()];
            out.extend_from_slice(entry.as_bytes());
            out
        })
        .collect();
    record(name, 16, &data)
}

fn dns_response(id: u16, records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = id.to_be_bytes().to_vec();
    out.extend_from_slice(&[0x84, 0x00, 0, 0]);
    out.extend_from_slice(&u16::try_from(records.len()).unwrap().to_be_bytes());
    out.extend_from_slice(&[0; 4]);
    for record in records {
        out.extend_from_slice(record);
    }
    out
}

fn netbios_response(name: &str) -> Vec<u8> {
    let mut packet = vec![0x00, 0x01, 0x84, 0x00, 0, 0, 0, 1, 0, 0, 0, 0, 0xC0, 0x0C];
    packet.extend_from_slice(&[0x00, 0x21, 0x00, 0x01, 0, 0, 0, 0]);
    let mut data = vec![1];
    data.extend_from_slice(format!("{name:<15}").as_bytes());
    data.extend_from_slice(&[0x00, 0x04, 0x00]);
    data.extend_from_slice(&[0; 46]);
    packet.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
    packet.extend_from_slice(&data);
    packet
}

fn reply(from: SocketAddrV4, payload: Vec<u8>) -> Vec<UdpReply> {
    vec![UdpReply { from, payload }]
}

/// The name the query asks for, if it is a DNS question.
fn asked(query: &UdpQuery) -> Option<(u16, String)> {
    let message = parse_message(&query.payload)?;
    let question = message.questions.first()?;
    Some((message.id, question.name.text().to_ascii_lowercase()))
}

/// A network where the TV speaks mDNS, the laptop answers NetBIOS and the router knows the
/// printer's name.
fn install_network(source: &FakeNetSource) {
    source.set_udp_responder(|query| {
        let target = query.target;
        if *target.ip() == Ipv4Addr::new(224, 0, 0, 251) {
            let tv = SocketAddrV4::new(TV_IP, 5353);
            return match asked(query).map(|(_, name)| name).as_deref() {
                Some("_services._dns-sd._udp.local") => reply(
                    tv,
                    dns_response(
                        0,
                        &[ptr(
                            "_services._dns-sd._udp.local",
                            "_googlecast._tcp.local",
                        )],
                    ),
                ),
                Some("_googlecast._tcp.local") => {
                    let instance = "Chromecast-1a2b._googlecast._tcp.local";
                    reply(
                        tv,
                        dns_response(
                            0,
                            &[
                                ptr("_googlecast._tcp.local", instance),
                                srv(instance, "1a2b3c.local"),
                                txt(instance, &["fn=Living Room TV", "md=Chromecast Ultra"]),
                            ],
                        ),
                    )
                }
                _ => Vec::new(),
            };
        }
        match (target.port(), *target.ip()) {
            (137, ip) if ip == LAPTOP_IP => reply(target, netbios_response("ANNA-LAPTOP")),
            (53, _) => match asked(query) {
                Some((id, name)) if name == "32.1.168.192.in-addr.arpa" => reply(
                    target,
                    dns_response(id, &[ptr(&name, "office-printer.lan.")]),
                ),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    });
}

#[tokio::test]
async fn names_devices_from_mdns_netbios_and_the_routers_dns() {
    let mut h = harness("192.168.1.1").await;
    install_network(&h.source);
    search_on(&h).await;
    h.app.sweep_now().await;

    let list = devices(&h).await;
    let tv = device(&list, TV);
    assert_eq!(tv["name"], "Living Room TV");
    assert_eq!(tv["discoveredName"], "Living Room TV");
    assert_eq!(tv["model"], "Chromecast Ultra");
    assert_eq!(device(&list, LAPTOP)["name"], "ANNA-LAPTOP");
    assert_eq!(device(&list, PRINTER)["name"], "office-printer");
}

#[tokio::test]
async fn keeps_a_name_the_user_gave_over_a_discovered_one() {
    let mut h = harness("192.168.1.1").await;
    install_network(&h.source);
    search_on(&h).await;
    h.app.sweep_now().await;

    let id = device(&devices(&h).await, TV)["id"].as_i64().unwrap();
    let request = Request::builder()
        .method("PATCH")
        .uri(format!("/api/v1/devices/{id}"))
        .header(header::HOST, ADDR)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "name": "Big TV" }).to_string()))
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(body["name"], "Big TV");
    assert_eq!(body["discoveredName"], "Living Room TV");
}

#[tokio::test]
async fn sends_nothing_while_search_is_off() {
    let mut h = harness("192.168.1.1").await;
    install_network(&h.source);
    h.app.sweep_now().await;

    assert!(h.source.udp_sent().is_empty());
    assert!(h.source.probed().is_empty());
}

#[tokio::test]
async fn sends_only_to_allowed_targets() {
    let mut h = harness("192.168.1.1").await;
    install_network(&h.source);
    search_on(&h).await;
    h.app.sweep_now().await;

    let sent = h.source.udp_sent();
    assert!(!sent.is_empty());
    let net = network("192.168.1.1");
    for query in sent {
        assert!(
            allowed_udp_target(query.target, &net),
            "sent to {}",
            query.target
        );
    }
}

#[tokio::test]
async fn skips_reverse_lookups_when_this_pc_uses_a_public_dns_server() {
    let mut h = harness("8.8.8.8").await;
    install_network(&h.source);
    search_on(&h).await;
    h.app.sweep_now().await;

    let sent = h.source.udp_sent();
    assert!(sent.iter().all(|query| query.target.port() != 53));
    let list = devices(&h).await;
    assert_eq!(
        device(&list, PRINTER)["name"],
        "Unnamed device",
        "nobody else knows the printer"
    );
    assert_eq!(device(&list, LAPTOP)["name"], "ANNA-LAPTOP");
}

#[tokio::test]
async fn asks_netbios_only_about_devices_without_a_name() {
    let mut h = harness("192.168.1.1").await;
    install_network(&h.source);
    search_on(&h).await;
    h.app.sweep_now().await;

    let netbios: Vec<Ipv4Addr> = h
        .source
        .udp_sent()
        .iter()
        .filter(|query| query.target.port() == 137)
        .map(|query| *query.target.ip())
        .collect();
    assert!(!netbios.contains(&TV_IP), "the TV already has a name");
    assert!(netbios.contains(&LAPTOP_IP));
    assert!(netbios.contains(&PRINTER_IP));
}

#[tokio::test]
async fn ignores_broken_answers() {
    let mut h = harness("192.168.1.1").await;
    h.source.set_udp_responder(|query| {
        vec![UdpReply {
            from: query.target,
            payload: vec![0xFF; 40],
        }]
    });
    search_on(&h).await;
    h.app.sweep_now().await;

    let list = devices(&h).await;
    assert_eq!(device(&list, TV)["name"], "Unnamed device");
    assert_eq!(device(&list, LAPTOP)["discoveredName"], Value::Null);
}

#[tokio::test]
async fn ignores_answers_from_outside_the_subnet() {
    let mut h = harness("192.168.1.1").await;
    h.source.set_udp_responder(|query| {
        if *query.target.ip() != Ipv4Addr::new(224, 0, 0, 251) {
            return Vec::new();
        }
        let stranger = SocketAddrV4::new(Ipv4Addr::new(10, 9, 9, 9), 5353);
        reply(
            stranger,
            dns_response(
                0,
                &[ptr(
                    "_services._dns-sd._udp.local",
                    "_googlecast._tcp.local",
                )],
            ),
        )
    });
    search_on(&h).await;
    h.app.sweep_now().await;

    let queried: Vec<String> = h
        .source
        .udp_sent()
        .iter()
        .filter(|query| *query.target.ip() == Ipv4Addr::new(224, 0, 0, 251))
        .filter_map(|query| asked(query).map(|(_, name)| name))
        .collect();
    assert_eq!(
        queried,
        ["_services._dns-sd._udp.local"],
        "no follow-up question for a type that a stranger announced"
    );
}

#[tokio::test]
async fn keeps_names_after_the_server_starts_again() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network("192.168.1.1")));
    source.set_arp_replies(HashMap::from([(TV_IP, TV)]));
    install_network(&source);
    let config = ServerConfig {
        probe_spacing: Duration::ZERO,
        ..ServerConfig::default()
    };
    let build = |source: Arc<FakeNetSource>, store: Arc<Store>, config: ServerConfig| async move {
        App::new(
            ADDR.parse().unwrap(),
            config,
            source as _,
            store,
            CancellationToken::new(),
        )
        .await
        .unwrap()
    };

    let mut first = build(Arc::clone(&source), Arc::clone(&store), config.clone()).await;
    let first_router = first.router();
    let request = Request::builder()
        .method("PATCH")
        .uri("/api/v1/settings")
        .header(header::HOST, ADDR)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "discoveryEnabled": true }).to_string()))
        .unwrap();
    first_router.oneshot(request).await.unwrap();
    first.sweep_now().await;
    drop(first);

    // A new server with a source that sees nothing: the name comes from the database.
    let quiet = Arc::new(FakeNetSource::new());
    quiet.set_network(Some(network("192.168.1.1")));
    let second = build(quiet, store, config).await;
    let request = Request::builder()
        .uri("/api/v1/devices")
        .header(header::HOST, ADDR)
        .body(Body::empty())
        .unwrap();
    let response = second.router().oneshot(request).await.unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let list: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(device(&list, TV)["name"], "Living Room TV");
}
