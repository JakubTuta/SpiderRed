//! The router connector (ADR-035): connecting a router, reading its list of devices, and the
//! limits that keep a password from going anywhere it should not. A fake router answers on the
//! address and port a Halny router listens on.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::collections::HashMap;
use std::fmt::Write;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU8, Ordering};

use axum::http::StatusCode;
use serde_json::{Value, json};
use spiderred_core::api::{AdapterKind, BackendMode};
use spiderred_core::fake::FakeNetSource;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{CallerRights, NeighborState, RawNeighbor, RawNetwork};

#[path = "support/harness.rs"]
mod harness_support;

use harness_support::{Harness, START_MS, get_json, harness, harness_with, send_empty, send_json};

const PC: MacAddress = MacAddress::new([0x74, 0x56, 0x3c, 0xe5, 0xcb, 0xbe]);
const ROUTER: MacAddress = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
const IMPOSTOR: MacAddress = MacAddress::new([0x02, 0x00, 0x00, 0x00, 0x00, 0x99]);
const GATEWAY: Ipv4Addr = Ipv4Addr::new(192, 168, 33, 1);
const PHONE: &str = "da:a1:19:00:00:01";
/// `apiuser:15A0APIpass`, the usual user name and password of a router with this hardware address.
const RIGHT_LOGIN: &str = "YXBpdXNlcjoxNUEwQVBJcGFzcw==";
const PASSWORD: &str = "15A0APIpass";

/// What the fake router does with the next request.
const GOOD: u8 = 0;
const REFUSE: u8 = 1;
const DOWN: u8 = 2;
const GARBAGE: u8 = 3;

const LIST: &str = r#"{
  "1": {"active":"Yes","mac_address":"3C:28:6D:11:22:33","port":"wlan24_ssid1",
        "hostname":"N/A","ip_address":"192.168.33.120","power_level":"-58"},
  "2": {"active":"Yes","mac_address":"DA:A1:19:00:00:01","port":"wlan5_ssid1",
        "hostname":"Galaxy-S23.lan","ip_address":"192.168.33.105","power_level":"-76"},
  "3": {"active":"No","mac_address":"B8:27:EB:44:55:66","port":"lan3",
        "hostname":"printer","ip_address":"192.168.33.130","power_level":"N/A"}
}"#;

fn network() -> RawNetwork {
    RawNetwork {
        interface_index: 16,
        adapter_name: "Ethernet".into(),
        adapter_description: "Test adapter".into(),
        kind: AdapterKind::Ethernet,
        mac: PC,
        local_ips: vec!["192.168.33.57".parse().unwrap()],
        ipv4_prefix_len: Some(24),
        gateways: vec![GATEWAY.into()],
        dns_servers: vec![GATEWAY.into()],
        ipv6_prefixes: Vec::new(),
    }
}

fn answer(status: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// A home with a Halny router at the gateway, and a PC that asks it.
struct Home {
    h: Harness,
    router: Arc<AtomicU8>,
    list: Arc<std::sync::Mutex<String>>,
}

fn install(
    source: &FakeNetSource,
    arp: MacAddress,
) -> (Arc<AtomicU8>, Arc<std::sync::Mutex<String>>) {
    source.set_network(Some(network()));
    source.set_arp_replies(HashMap::from([(GATEWAY, arp)]));
    let mode = Arc::new(AtomicU8::new(GOOD));
    let list = Arc::new(std::sync::Mutex::new(LIST.to_owned()));
    let (seen_mode, seen_list) = (Arc::clone(&mode), Arc::clone(&list));
    source.set_tcp_responder(move |target, request| {
        // The router answers only on its own address and port.
        if target != SocketAddrV4::new(GATEWAY, 48_626) {
            return None;
        }
        let text = String::from_utf8_lossy(request);
        match seen_mode.load(Ordering::SeqCst) {
            DOWN => None,
            REFUSE => Some(answer("401 Unauthorized", "")),
            GARBAGE => Some(answer("200 OK", "<html>login</html>")),
            _ => {
                let right = text.starts_with("GET /api/v2/lan_hosts_info HTTP/1.1\r\n")
                    && text.contains(&format!("Authorization: Basic {RIGHT_LOGIN}\r\n"));
                if right {
                    Some(answer("200 OK", &seen_list.lock().unwrap()))
                } else {
                    Some(answer("401 Unauthorized", ""))
                }
            }
        }
    });
    (mode, list)
}

async fn home() -> Home {
    let h = harness(BackendMode::Service).await;
    let (router, list) = install(&h.source, ROUTER);
    let mut home = Home { h, router, list };
    home.h.source.set_neighbors(vec![RawNeighbor {
        interface_index: 16,
        ip: GATEWAY.into(),
        mac: ROUTER,
        state: NeighborState::Reachable,
    }]);
    home.h.app.poll_now().await;
    home
}

fn connect_body(password: &str) -> Value {
    json!({ "connector": "halny", "user": "apiuser", "password": password })
}

async fn connect(home: &Home, password: &str) -> (StatusCode, Value) {
    send_json(
        &home.h.router,
        "POST",
        "/api/v1/router/connect",
        &connect_body(password),
    )
    .await
}

fn requests_to_the_router(home: &Home) -> usize {
    home.h.source.tcp_sent().len()
}

async fn state_of(home: &Home) -> String {
    let (status, body) = get_json(&home.h.router, "/api/v1/router").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["state"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn offers_the_usual_login_of_a_halny_router_before_anything_is_connected() {
    let home = home().await;
    let (status, body) = get_json(&home.h.router, "/api/v1/router").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["state"], "notConnected");
    assert_eq!(body["connector"], Value::Null);
    assert_eq!(body["maker"], "Fibrain");
    assert_eq!(body["suggested"], "halny");
    assert_eq!(body["userHint"], "apiuser");
    assert_eq!(body["passwordHint"], PASSWORD);
    assert_eq!(body["canChange"], true);
    assert_eq!(
        requests_to_the_router(&home),
        0,
        "reading the state asks nobody"
    );
}

#[tokio::test]
async fn connects_when_the_router_accepts_and_never_gives_the_password_back() {
    let home = home().await;
    let (status, body) = connect(&home, PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "working");
    assert_eq!(body["connector"], "halny");
    assert_eq!(body["deviceCount"], 3);
    assert!(!body.to_string().contains(PASSWORD));
    assert_eq!(
        body["passwordHint"],
        Value::Null,
        "a router that works needs no hint"
    );

    let (_, again) = get_json(&home.h.router, "/api/v1/router").await;
    assert_eq!(again["state"], "working");
    assert!(!again.to_string().contains(PASSWORD));

    // The database holds the password only in sealed form.
    let sealed = home.h.store.router_password_sealed().unwrap().unwrap();
    assert!(
        !String::from_utf8_lossy(&sealed).contains(PASSWORD),
        "the saved password must not be readable"
    );
    let saved = home.h.store.router_connection().unwrap().unwrap();
    assert_eq!(saved.router_mac, ROUTER);
    assert_eq!(saved.user, "apiuser");
}

#[tokio::test]
async fn saves_nothing_when_the_router_says_no() {
    let home = home().await;
    let (status, body) = connect(&home, "wrong").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["type"], "urn:spiderred:problem:router-refused");
    assert_eq!(home.h.store.router_connection().unwrap(), None);
    assert_eq!(state_of(&home).await, "notConnected");
    assert_eq!(requests_to_the_router(&home), 1, "one press is one try");
}

#[tokio::test]
async fn says_so_when_the_router_does_not_answer_or_answers_with_something_else() {
    let home = home().await;
    home.router.store(DOWN, Ordering::SeqCst);
    let (status, body) = connect(&home, PASSWORD).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["type"], "urn:spiderred:problem:router-unreachable");

    home.router.store(GARBAGE, Ordering::SeqCst);
    let (status, body) = connect(&home, PASSWORD).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["type"], "urn:spiderred:problem:router-unreachable");
    assert_eq!(home.h.store.router_connection().unwrap(), None);
}

#[tokio::test]
async fn refuses_a_text_that_cannot_be_a_user_name_or_password_before_asking_anybody() {
    let home = home().await;
    for body in [
        json!({ "connector": "halny", "user": "", "password": "x" }),
        json!({ "connector": "halny", "user": "apiuser", "password": "" }),
        json!({ "connector": "halny", "user": "api\nuser", "password": "x" }),
        json!({ "connector": "halny", "user": "apiuser", "password": "a\r\nHost: evil" }),
        json!({ "connector": "halny", "user": "apiuser", "password": "x".repeat(200) }),
    ] {
        let (status, _) = send_json(&home.h.router, "POST", "/api/v1/router/connect", &body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    assert_eq!(requests_to_the_router(&home), 0);
}

#[tokio::test]
async fn needs_an_administrator_to_connect_or_forget_and_sends_nothing_without_one() {
    let home = home().await;
    home.h.source.set_caller_rights(CallerRights::Standard);
    let (status, body) = connect(&home, PASSWORD).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["type"], "urn:spiderred:problem:needs-admin");
    let (status, _) = send_empty(&home.h.router, "DELETE", "/api/v1/router").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(requests_to_the_router(&home), 0);

    // Reading is open to everybody, and says that this sender may not change it.
    let (status, body) = get_json(&home.h.router, "/api/v1/router").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["canChange"], false);
    assert_eq!(
        body["userHint"],
        Value::Null,
        "nobody else needs the usual login"
    );
    assert_eq!(
        body["passwordHint"],
        Value::Null,
        "nobody else needs the usual login"
    );
}

#[tokio::test]
async fn needs_the_background_helper() {
    let h = harness(BackendMode::InProcess).await;
    install(&h.source, ROUTER);
    let home = Home {
        h,
        router: Arc::new(AtomicU8::new(GOOD)),
        list: Arc::new(std::sync::Mutex::new(String::new())),
    };
    let (status, body) = connect(&home, PASSWORD).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["type"], "urn:spiderred:problem:needs-service");
    assert_eq!(state_of(&home).await, "needsService");
    assert_eq!(requests_to_the_router(&home), 0);
}

#[tokio::test]
async fn shows_a_device_only_the_router_knows_with_its_name_and_how_it_is_connected() {
    let mut home = home().await;
    let (status, _) = connect(&home, PASSWORD).await;
    assert_eq!(status, StatusCode::OK);
    home.h.app.read_router_now().await;

    let (_, devices) = get_json(&home.h.router, "/api/v1/devices").await;
    let items = devices["items"].as_array().unwrap();
    let phone = items.iter().find(|device| device["mac"] == PHONE).unwrap();
    assert_eq!(phone["online"], true);
    assert_eq!(phone["discoveredName"], "Galaxy-S23");
    assert_eq!(phone["ips"], json!(["192.168.33.105"]));
    assert_eq!(
        phone["link"],
        json!({ "kind": "wifi", "band": "ghz5", "signalDbm": -76 })
    );
    let tablet = items
        .iter()
        .find(|device| device["mac"] == "3c:28:6d:11:22:33")
        .unwrap();
    assert_eq!(tablet["link"]["band"], "ghz24");
    let printer = items
        .iter()
        .find(|device| device["mac"] == "b8:27:eb:44:55:66")
        .unwrap();
    assert_eq!(printer["online"], false, "the router says it is off");
    assert_eq!(
        printer["link"],
        Value::Null,
        "no link for a device that is off"
    );
    assert_eq!(printer["discoveredName"], "printer");
}

#[tokio::test]
async fn forgets_the_router_and_everything_it_gave() {
    let mut home = home().await;
    connect(&home, PASSWORD).await;
    home.h.app.read_router_now().await;

    let (status, _) = send_empty(&home.h.router, "DELETE", "/api/v1/router").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(home.h.store.router_connection().unwrap(), None);
    assert_eq!(home.h.store.router_password_sealed().unwrap(), None);
    assert_eq!(state_of(&home).await, "notConnected");

    let before = requests_to_the_router(&home);
    home.h.app.read_router_now().await;
    assert_eq!(
        requests_to_the_router(&home),
        before,
        "nothing is asked any more"
    );

    let (_, devices) = get_json(&home.h.router, "/api/v1/devices").await;
    let phone = devices["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|device| device["mac"] == PHONE)
        .unwrap();
    assert_eq!(phone["link"], Value::Null);
    assert_eq!(
        phone["discoveredName"],
        Value::Null,
        "the names it gave are gone"
    );
}

#[tokio::test]
async fn asks_only_the_router_at_the_gateway_and_never_another_one() {
    let mut home = home().await;
    connect(&home, PASSWORD).await;
    home.h.app.read_router_now().await;
    for (target, _) in home.h.source.tcp_sent() {
        assert_eq!(target, SocketAddrV4::new(GATEWAY, 48_626));
    }
    let asked = requests_to_the_router(&home);

    // Another router answers at the gateway address: nothing is sent to it.
    home.h
        .source
        .set_arp_replies(HashMap::from([(GATEWAY, IMPOSTOR)]));
    home.h.app.read_router_now().await;
    assert_eq!(requests_to_the_router(&home), asked);
    assert_eq!(state_of(&home).await, "otherRouter");
    let (_, devices) = get_json(&home.h.router, "/api/v1/devices").await;
    let phone = devices["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|device| device["mac"] == PHONE)
        .unwrap();
    assert_eq!(
        phone["link"],
        Value::Null,
        "an old list is not shown for another router"
    );

    // The right router is back: reading goes on without a new password.
    home.h
        .source
        .set_arp_replies(HashMap::from([(GATEWAY, ROUTER)]));
    home.h.app.read_router_now().await;
    assert_eq!(state_of(&home).await, "working");
    assert!(requests_to_the_router(&home) > asked);
}

#[tokio::test]
async fn sends_nothing_when_there_is_no_gateway() {
    let mut home = home().await;
    connect(&home, PASSWORD).await;
    let asked = requests_to_the_router(&home);
    let mut away = network();
    away.gateways.clear();
    home.h.source.set_network(Some(away));
    home.h.app.read_router_now().await;
    assert_eq!(requests_to_the_router(&home), asked);
    assert_eq!(state_of(&home).await, "unreachable");
}

#[tokio::test]
async fn says_the_saved_password_cannot_be_opened_and_does_not_blame_the_router() {
    let mut home = home().await;
    connect(&home, PASSWORD).await;
    let connection = home.h.store.router_connection().unwrap().unwrap();
    // Windows cannot open the sealed password, for example after the service account changed.
    home.h
        .store
        .save_router_connection(
            connection.connector,
            connection.router_mac,
            &connection.user,
            b"not what Windows sealed",
            connection.created,
        )
        .unwrap();
    let asked = requests_to_the_router(&home);

    home.h.app.read_router_now().await;
    home.h.app.read_router_now().await;

    assert_eq!(state_of(&home).await, "secretUnreadable");
    assert_eq!(requests_to_the_router(&home), asked, "nothing was sent");
    assert!(
        !home.h.store.router_connection().unwrap().unwrap().refused,
        "the router never said no, so nothing is parked for good"
    );

    // Connecting again seals the password anew and reading goes on.
    let (status, body) = connect(&home, PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(state_of(&home).await, "working");
}

#[tokio::test]
async fn stops_asking_for_good_when_the_router_refuses_even_after_a_restart() {
    let mut home = home().await;
    connect(&home, PASSWORD).await;
    home.router.store(REFUSE, Ordering::SeqCst);
    home.h.app.read_router_now().await;
    assert_eq!(state_of(&home).await, "wrongPassword");
    assert!(home.h.store.router_connection().unwrap().unwrap().refused);

    let asked = requests_to_the_router(&home);
    home.h.app.read_router_now().await;
    home.h.app.read_router_now().await;
    assert_eq!(requests_to_the_router(&home), asked, "no second try");

    // A restart: a new server on the same database.
    let again = harness_with(
        BackendMode::Service,
        Arc::clone(&home.h.store),
        Arc::new(AtomicI64::new(START_MS)),
    )
    .await;
    install(&again.source, ROUTER);
    let mut restarted = Home {
        h: again,
        router: Arc::new(AtomicU8::new(GOOD)),
        list: Arc::new(std::sync::Mutex::new(String::new())),
    };
    restarted.h.app.read_router_now().await;
    assert_eq!(requests_to_the_router(&restarted), 0, "still no try");
    assert_eq!(state_of(&restarted).await, "wrongPassword");

    // Connecting again with a password that works gives it a new try.
    install(&restarted.h.source, ROUTER);
    let (status, body) = connect(&restarted, PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(state_of(&restarted).await, "working");
}

#[tokio::test]
async fn leaves_the_router_alone_after_three_failures_in_a_row() {
    let mut home = home().await;
    connect(&home, PASSWORD).await;
    home.h.app.read_router_now().await;
    home.router.store(DOWN, Ordering::SeqCst);

    let asked = requests_to_the_router(&home);
    for _ in 0..3 {
        home.h.app.read_router_now().await;
    }
    assert_eq!(requests_to_the_router(&home), asked + 3);
    assert_eq!(state_of(&home).await, "unreachable");
    let (_, body) = get_json(&home.h.router, "/api/v1/router").await;
    assert_eq!(body["deviceCount"], 3, "the last good count stays");
    assert_ne!(body["lastReadAt"], Value::Null);

    home.h.app.read_router_now().await;
    home.h.app.read_router_now().await;
    assert_eq!(
        requests_to_the_router(&home),
        asked + 3,
        "ten minutes of quiet"
    );

    // The list of the router is not shown while it is left alone.
    let (_, devices) = get_json(&home.h.router, "/api/v1/devices").await;
    let phone = devices["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|device| device["mac"] == PHONE)
        .unwrap();
    assert_eq!(phone["link"], Value::Null);
}

#[tokio::test]
async fn keeps_no_password_when_the_answer_is_json_but_not_the_list() {
    let home = home().await;
    // Something else answers at this address and port, for example another page of the API.
    *home.list.lock().unwrap() = r#"{"status":"ok"}"#.to_owned();

    let (status, body) = connect(&home, PASSWORD).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["type"], "urn:spiderred:problem:router-unreachable");
    assert_eq!(home.h.store.router_connection().unwrap(), None);
    assert_eq!(home.h.store.router_password_sealed().unwrap(), None);
}

#[tokio::test]
async fn says_not_working_when_the_router_answers_with_something_else() {
    let mut home = home().await;
    connect(&home, PASSWORD).await;
    home.router.store(GARBAGE, Ordering::SeqCst);
    home.h.app.read_router_now().await;
    assert_eq!(state_of(&home).await, "notWorking");
}

#[tokio::test]
async fn reads_at_most_512_devices_from_a_huge_answer() {
    let mut home = home().await;
    connect(&home, PASSWORD).await;
    let mut big = String::from("{");
    for index in 0..700_u32 {
        if index > 0 {
            big.push(',');
        }
        let [_, _, high, low] = index.to_be_bytes();
        write!(
            big,
            r#""{index}":{{"mac_address":"02:00:00:00:{high:02x}:{low:02x}","ip_address":"192.168.33.{}","port":"lan1","active":"Yes"}}"#,
            (index % 200) + 2,
        )
        .unwrap();
    }
    big.push('}');
    *home.list.lock().unwrap() = big;
    home.h.app.read_router_now().await;
    let (_, body) = get_json(&home.h.router, "/api/v1/router").await;
    assert_eq!(body["state"], "working");
    assert_eq!(body["deviceCount"], 512);
}

#[tokio::test]
async fn does_not_call_the_devices_of_the_first_list_new_but_does_call_a_later_one() {
    let mut home = home().await;
    let mut alerts = home.h.app.new_device_alerts();
    connect(&home, PASSWORD).await;
    home.h.app.read_router_now().await;
    assert!(alerts.try_recv().is_err(), "the first list is not news");

    let more = LIST.replace(
        r#""3": {"#,
        r#""4": {"active":"Yes","mac_address":"AA:BB:CC:00:00:44","port":"lan2","hostname":"guest-laptop","ip_address":"192.168.33.140"},
           "5": {"active":"No","mac_address":"AA:BB:CC:00:00:55","port":"lan2","hostname":"old-phone","ip_address":"192.168.33.141"},
           "3": {"#,
    );
    *home.list.lock().unwrap() = more;
    home.h.app.read_router_now().await;
    let alert = alerts.try_recv().expect("a device that joined is news");
    assert_eq!(alert.devices.len(), 1, "a device that is off is not news");
    assert!(alerts.try_recv().is_err());
}
