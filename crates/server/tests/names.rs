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
use jiff::Timestamp;
use serde_json::{Value, json};
use spiderred_core::api::AdapterKind;
use spiderred_core::api::UpdateSettingsRequest;
use spiderred_core::devices::Sighting;
use spiderred_core::discovery::allowed_udp_target;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::lan::dns::parse_message;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{RawNetwork, UdpQuery, UdpReply};
use spiderred_server::{ApiToken, App, ServerConfig};
use spiderred_store::Store;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ADDR: &str = "127.0.0.1:47821";
/// The token the test servers accept (ADR-019).
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The usual settings with the test token.
fn config() -> ServerConfig {
    ServerConfig::new(ApiToken::from_hex(TOKEN).unwrap())
}

/// The `Authorization` header value the test token needs.
fn bearer() -> String {
    format!("Bearer {TOKEN}")
}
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
        ipv6_prefixes: Vec::new(),
    }
}

/// A new install searches the network. These tests start with the search off, as the first
/// installs did, so what they check does not depend on a sweep.
fn search_off_store() -> Arc<Store> {
    let store = Store::open_in_memory().unwrap();
    store
        .update_settings(&UpdateSettingsRequest {
            discovery_enabled: Some(false),
            ..UpdateSettingsRequest::default()
        })
        .unwrap();
    Arc::new(store)
}

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
    store: Arc<Store>,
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
        ..config()
    };
    let store = search_off_store();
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
    }
}

async fn search_on(h: &Harness) {
    let request = Request::builder()
        .method("PATCH")
        .uri("/api/v1/settings")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "discoveryEnabled": true }).to_string()))
        .unwrap();
    h.router.clone().oneshot(request).await.unwrap();
}

async fn devices(h: &Harness) -> Value {
    let request = Request::builder()
        .uri("/api/v1/devices")
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, bearer())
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
    assert_eq!(tv["kind"], "tv");
    assert_eq!(device(&list, LAPTOP)["kind"], "computer");
    assert_eq!(device(&list, PRINTER)["kind"], "printer");
    assert_eq!(device(&list, PC)["kind"], "computer");
    assert_eq!(device(&list, LAPTOP)["name"], "ANNA-LAPTOP");
    assert_eq!(device(&list, PRINTER)["name"], "office-printer");
}

#[tokio::test]
async fn keeps_found_names_when_saving_fails_and_saves_them_on_the_next_try() {
    let mut h = harness("192.168.1.1").await;
    install_network(&h.source);
    search_on(&h).await;
    h.store.refuse_writes(true).unwrap();
    h.app.sweep_now().await;
    h.store.refuse_writes(false).unwrap();

    h.app.poll_now().await;

    let list = devices(&h).await;
    assert_eq!(device(&list, TV)["name"], "Living Room TV");
    assert_eq!(device(&list, LAPTOP)["name"], "ANNA-LAPTOP");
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
        .header(header::AUTHORIZATION, bearer())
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
    let store = search_off_store();
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network("192.168.1.1")));
    source.set_arp_replies(HashMap::from([(TV_IP, TV)]));
    install_network(&source);
    let config = ServerConfig {
        probe_spacing: Duration::ZERO,
        ..config()
    };
    let build = |source: Arc<FakeNetSource>, store: Arc<Store>, config: ServerConfig| async move {
        App::new(
            ADDR.parse().unwrap(),
            config,
            Host::in_process(source),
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
        .header(header::AUTHORIZATION, bearer())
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
        .header(header::AUTHORIZATION, bearer())
        .body(Body::empty())
        .unwrap();
    let response = second.router().oneshot(request).await.unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let list: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(device(&list, TV)["name"], "Living Room TV");
}

// --- UPnP descriptions (ADR-017) ---

const SSDP_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);

const PRINTER_XML: &str = concat!(
    r#"<?xml version="1.0"?><root xmlns="urn:schemas-upnp-org:device-1-0"><device>"#,
    "<deviceType>urn:schemas-upnp-org:device:Printer:1</deviceType>",
    "<friendlyName>Office Printer</friendlyName><manufacturer>Acme</manufacturer>",
    "<modelName>LaserJet 400</modelName></device></root>",
);

fn http_ok(body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn ssdp_answer(location: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nLOCATION: {location}\r\nST: upnp:rootdevice\r\nSERVER: test\r\n\r\n"
    )
    .into_bytes()
}

/// The printer answers the SSDP search with `location` and serves its description over HTTP.
fn install_upnp(source: &FakeNetSource, location: &'static str) {
    source.set_udp_responder(move |query| {
        if *query.target.ip() != SSDP_GROUP {
            return Vec::new();
        }
        reply(SocketAddrV4::new(PRINTER_IP, 1900), ssdp_answer(location))
    });
    source.set_tcp_responder(|target, request| {
        let request = String::from_utf8_lossy(request);
        (*target.ip() == PRINTER_IP && request.starts_with("GET /desc.xml "))
            .then(|| http_ok(PRINTER_XML))
    });
}

#[tokio::test]
async fn names_a_device_from_its_upnp_description() {
    let mut h = harness("192.168.1.1").await;
    install_upnp(&h.source, "http://192.168.1.32:49152/desc.xml");
    search_on(&h).await;
    h.app.sweep_now().await;

    let list = devices(&h).await;
    let printer = device(&list, PRINTER);
    assert_eq!(printer["name"], "Office Printer");
    assert_eq!(printer["model"], "LaserJet 400");
    let fetched = h.source.tcp_sent();
    assert_eq!(fetched.len(), 1);
    assert_eq!(fetched[0].0, SocketAddrV4::new(PRINTER_IP, 49152));
}

#[tokio::test]
async fn prefers_the_upnp_name_over_the_routers_dns_name() {
    let mut h = harness("192.168.1.1").await;
    install_upnp(&h.source, "http://192.168.1.32:49152/desc.xml");
    // The router also knows the printer, under another name.
    h.source.set_udp_responder(|query| {
        if *query.target.ip() == SSDP_GROUP {
            let location = "http://192.168.1.32:49152/desc.xml";
            return reply(SocketAddrV4::new(PRINTER_IP, 1900), ssdp_answer(location));
        }
        match asked(query) {
            Some((id, name)) if query.target.port() == 53 && name.starts_with("32.") => reply(
                query.target,
                dns_response(id, &[ptr(&name, "printer-dns.lan.")]),
            ),
            _ => Vec::new(),
        }
    });
    search_on(&h).await;
    h.app.sweep_now().await;

    let list = devices(&h).await;
    assert_eq!(device(&list, PRINTER)["name"], "Office Printer");
}

#[tokio::test]
async fn never_fetches_a_description_from_somewhere_else() {
    for location in [
        "http://192.168.1.99:80/desc.xml",
        "http://8.8.8.8/desc.xml",
        "https://192.168.1.32/desc.xml",
        "http://printer.lan/desc.xml",
        "http://127.0.0.1:80/desc.xml",
        "ftp://192.168.1.32/desc.xml",
    ] {
        let mut h = harness("192.168.1.1").await;
        install_upnp(&h.source, location);
        search_on(&h).await;
        h.app.sweep_now().await;

        assert!(h.source.tcp_sent().is_empty(), "fetched {location}");
        let list = devices(&h).await;
        assert_eq!(
            device(&list, PRINTER)["name"],
            "Unnamed device",
            "{location}"
        );
    }
}

#[tokio::test]
async fn sends_web_requests_only_to_allowed_targets() {
    let mut h = harness("192.168.1.1").await;
    install_upnp(&h.source, "http://192.168.1.32:49152/desc.xml");
    search_on(&h).await;
    h.app.sweep_now().await;

    let net = network("192.168.1.1");
    let sent = h.source.tcp_sent();
    assert!(!sent.is_empty());
    for (target, request) in sent {
        assert!(
            spiderred_core::discovery::allowed_tcp_target(target, &net),
            "sent to {target}"
        );
        assert!(request.starts_with(b"GET /desc.xml HTTP/1.1\r\n"));
    }
}

#[tokio::test]
async fn asks_a_device_for_its_description_only_once_an_hour() {
    let mut h = harness("192.168.1.1").await;
    install_upnp(&h.source, "http://192.168.1.32:49152/desc.xml");
    search_on(&h).await;
    h.app.sweep_now().await;
    h.app.sweep_now().await;

    assert_eq!(h.source.tcp_sent().len(), 1);
    assert_eq!(
        device(&devices(&h).await, PRINTER)["name"],
        "Office Printer"
    );
}

#[tokio::test]
async fn ignores_descriptions_that_are_broken_or_too_big() {
    let mut h = harness("192.168.1.1").await;
    install_upnp(&h.source, "http://192.168.1.32:49152/desc.xml");
    let big = format!(
        "<root><friendlyName>{}</friendlyName></root>",
        "x".repeat(70_000)
    );
    h.source.set_tcp_responder(move |_, _| Some(http_ok(&big)));
    search_on(&h).await;
    h.app.sweep_now().await;
    assert_eq!(
        device(&devices(&h).await, PRINTER)["name"],
        "Unnamed device"
    );

    h.source
        .set_tcp_responder(|_, _| Some(b"not http at all".to_vec()));
    h.app.sweep_now().await;
    assert_eq!(
        device(&devices(&h).await, PRINTER)["name"],
        "Unnamed device"
    );
}

#[tokio::test]
async fn does_not_ask_a_device_again_soon_when_its_description_could_not_be_read() {
    let mut h = harness("192.168.1.1").await;
    install_upnp(&h.source, "http://192.168.1.32:49152/desc.xml");
    h.source
        .set_tcp_responder(|_, _| Some(b"not http at all".to_vec()));
    search_on(&h).await;
    h.app.sweep_now().await;
    h.app.sweep_now().await;

    assert_eq!(
        h.source.tcp_sent().len(),
        1,
        "a device that cannot be read is not asked on every search"
    );
}

#[tokio::test]
async fn names_a_saved_device_that_does_not_answer_the_search_but_describes_itself() {
    let mut h = harness("192.168.1.1").await;
    // The printer was seen before and is saved. It sleeps now, so nobody answers for it.
    h.source.set_arp_replies(HashMap::new());
    h.store
        .record_sightings(
            &[Sighting {
                mac: PRINTER,
                ips: vec![PRINTER_IP.into()],
                confirmed: true,
                is_this_pc: false,
            }],
            Timestamp::now(),
        )
        .unwrap();
    h.app.poll_now().await;
    install_upnp(&h.source, "http://192.168.1.32:49152/desc.xml");
    search_on(&h).await;
    h.app.sweep_now().await;

    assert_eq!(
        device(&devices(&h).await, PRINTER)["name"],
        "Office Printer",
        "the name goes to the saved device that has this address"
    );
}

#[tokio::test]
async fn opens_no_connections_while_search_is_off() {
    let mut h = harness("192.168.1.1").await;
    install_upnp(&h.source, "http://192.168.1.32:49152/desc.xml");
    h.app.sweep_now().await;
    assert!(h.source.tcp_sent().is_empty());
}
