//! The page of one device (`GET /api/v1/devices/{id}`) and "Search now"
//! (`POST /api/v1/discovery/scan`, ADR-044).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use spiderred_core::discovery::{DeviceHint, HintSource};
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{NeighborState, RawNeighbor};

#[path = "support/harness.rs"]
mod harness_support;
#[path = "support/name_server.rs"]
mod name_server_support;

use harness_support::{get_json, send, send_empty, send_json};
use name_server_support::{Harness, PHONE, harness};

fn hint(
    source: HintSource,
    name: Option<&str>,
    model: Option<&str>,
    services: &[&str],
) -> DeviceHint {
    DeviceHint {
        ip: "192.168.1.20".parse().unwrap(),
        source,
        name: name.map(str::to_owned),
        model: model.map(str::to_owned),
        services: services.iter().map(|&service| service.to_owned()).collect(),
    }
}

fn neighbor(ip: &str, mac: MacAddress) -> RawNeighbor {
    RawNeighbor {
        interface_index: 16,
        ip: ip.parse().unwrap(),
        mac,
        state: NeighborState::Reachable,
    }
}

fn save(h: &Harness, hints: &[(MacAddress, DeviceHint)]) {
    h.store.record_hints(hints, jiff::Timestamp::now()).unwrap();
}

#[tokio::test]
async fn tells_what_each_source_said_and_which_services_the_device_offers() {
    let h = harness().await;
    let (_, phone) = h.device_ids();
    save(
        &h,
        &[
            (
                PHONE,
                hint(HintSource::Ssdp, Some("Living room"), Some("Cast 2"), &[]),
            ),
            (
                PHONE,
                hint(
                    HintSource::Mdns,
                    Some("Anna's phone"),
                    None,
                    &["_googlecast._tcp", "_airplay._tcp", "_googlecast._tcp"],
                ),
            ),
        ],
    );

    let (status, body) = get_json(&h.router, &format!("/api/v1/devices/{phone}")).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["device"]["id"], phone);
    assert_eq!(body["device"]["ips"], json!(["192.168.1.20"]));
    assert_eq!(
        body["sources"],
        json!([
            { "source": "mdns", "name": "Anna's phone", "model": null },
            { "source": "ssdp", "name": "Living room", "model": "Cast 2" },
        ]),
        "oldest kind of source first, one entry each"
    );
    assert_eq!(
        body["services"],
        json!(["_airplay._tcp", "_googlecast._tcp"]),
        "sorted, each once"
    );
}

#[tokio::test]
async fn has_nothing_to_list_for_a_device_that_said_nothing() {
    let h = harness().await;
    let (_, phone) = h.device_ids();

    let (_, body) = get_json(&h.router, &format!("/api/v1/devices/{phone}")).await;

    assert_eq!(body["sources"], json!([]));
    assert_eq!(body["services"], json!([]));
}

#[tokio::test]
async fn answers_404_for_an_unknown_device_and_400_for_a_bad_id() {
    let h = harness().await;

    let (status, body) = get_json(&h.router, "/api/v1/devices/9999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["status"], 404);

    let (status, _) = get_json(&h.router, "/api/v1/devices/abc").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn answers_404_for_a_device_that_was_merged_into_another() {
    let mut h = harness().await;
    // A second entry for the same phone, as a private address would make.
    h.source.set_neighbors(vec![
        neighbor("192.168.1.20", PHONE),
        neighbor("192.168.1.21", MacAddress::new([0x02, 0, 0, 0, 0, 0x21])),
    ]);
    h.app.poll_now().await;
    let (_, devices) = get_json(&h.router, "/api/v1/devices").await;
    let second = devices["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|device| device["mac"] == "02:00:00:00:00:21")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (_, phone) = h.device_ids();
    let (status, _) = send_json(
        &h.router,
        "POST",
        &format!("/api/v1/devices/{phone}/merge"),
        &json!({ "otherId": second }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = get_json(&h.router, &format!("/api/v1/devices/{second}")).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn needs_the_token() {
    let h = harness().await;
    let response = send(
        &h.router,
        Request::builder()
            .uri("/api/v1/devices/1")
            .header(header::HOST, harness_support::ADDR)
            .body(Body::empty())
            .unwrap(),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

async fn scan(h: &Harness) -> (StatusCode, Value) {
    send_empty(&h.router, "POST", "/api/v1/discovery/scan").await
}

async fn switch_search(h: &Harness, on: bool) {
    let (status, _) = send_json(
        &h.router,
        "PATCH",
        "/api/v1/settings",
        &json!({ "discoveryEnabled": on }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn refuses_to_search_now_while_search_is_off() {
    let h = harness().await;
    switch_search(&h, false).await;

    let (status, body) = scan(&h).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["type"], "urn:spiderred:problem:cannot-search");
}

#[tokio::test]
async fn accepts_a_search_now_but_only_once_a_minute() {
    let h = harness().await;
    switch_search(&h, true).await;

    let (status, body) = scan(&h).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert!(
        body["searching"].is_boolean(),
        "answers with the network: {body}"
    );

    h.move_clock_seconds(20);
    let (status, body) = scan(&h).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["type"], "urn:spiderred:problem:too-soon");
    assert!(
        body["detail"].as_str().unwrap().contains("40 seconds"),
        "{body}"
    );

    h.move_clock_seconds(41);
    let (status, _) = scan(&h).await;
    assert_eq!(status, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn refuses_to_search_now_on_a_network_that_is_not_home() {
    let mut h = harness().await;
    switch_search(&h, true).await;
    h.store
        .set_home_gateway(
            MacAddress::new([0x10, 0x20, 0x30, 0x40, 0x50, 0x60]),
            jiff::Timestamp::now(),
        )
        .unwrap();
    h.source.set_arp_replies(std::collections::HashMap::from([(
        "192.168.1.1".parse().unwrap(),
        MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]),
    )]));
    h.app.sweep_now().await;

    let (status, body) = scan(&h).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["type"], "urn:spiderred:problem:cannot-search");
}

#[tokio::test]
async fn needs_the_token_to_search_now() {
    let h = harness().await;
    let response = send(
        &h.router,
        Request::builder()
            .method("POST")
            .uri("/api/v1/discovery/scan")
            .header(header::HOST, harness_support::ADDR)
            .body(Body::empty())
            .unwrap(),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
