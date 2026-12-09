//! Tests of merging devices that are really one (`POST /api/v1/devices/{id}/merge`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spiderred_core::api::AdapterKind;
use spiderred_core::fake::FakeNetSource;
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{NeighborState, RawNeighbor, RawNetwork};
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
const ROUTER: MacAddress = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
const PHONE_A: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);
const PHONE_B: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);

fn network() -> RawNetwork {
    RawNetwork {
        interface_index: 16,
        adapter_name: "Ethernet".into(),
        adapter_description: "Test adapter".into(),
        kind: AdapterKind::Ethernet,
        mac: PC,
        local_ips: vec!["192.168.1.57".parse().unwrap()],
        ipv4_prefix_len: Some(24),
        gateways: vec!["192.168.1.1".parse().unwrap()],
        dns_servers: vec!["192.168.1.1".parse().unwrap()],
        ipv6_prefixes: Vec::new(),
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

struct Harness {
    app: App,
    router: Router,
    source: Arc<FakeNetSource>,
}

async fn harness_with(store: Arc<Store>, source: Arc<FakeNetSource>) -> Harness {
    let app = App::new(
        ADDR.parse().unwrap(),
        config(),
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
    }
}

/// An app that sees the router and two phones. The ids are 1 (this PC), 2 (router), 3 (A)
/// and 4 (B), in the order the devices were first saved.
async fn harness() -> Harness {
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.20", PHONE_A),
        neighbor("192.168.1.21", PHONE_B),
    ]);
    harness_with(Arc::new(Store::open_in_memory().unwrap()), source).await
}

fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, ADDR)
        .header(header::AUTHORIZATION, bearer())
}

async fn send(h: &Harness, request: Request<Body>) -> Response<Body> {
    h.router.clone().oneshot(request).await.unwrap()
}

async fn json_of(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

fn post_merge(id: i64, body: &Value) -> Request<Body> {
    request("POST", &format!("/api/v1/devices/{id}/merge"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn devices(h: &Harness) -> Value {
    let response = send(
        h,
        request("GET", "/api/v1/devices")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    json_of(response).await
}

fn id_of(list: &Value, mac: MacAddress) -> i64 {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["mac"] == mac.to_string())
        .expect("the device is listed")["id"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn merges_two_devices_and_lists_them_as_one() {
    let h = harness().await;
    let list = devices(&h).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 4);
    let (a, b) = (id_of(&list, PHONE_A), id_of(&list, PHONE_B));

    let response = send(&h, post_merge(a, &json!({ "otherId": b }))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let merged = json_of(response).await;
    assert_eq!(merged["id"], a);
    assert_eq!(merged["mac"], PHONE_A.to_string());
    assert_eq!(merged["otherMacs"], json!([PHONE_B.to_string()]));
    assert_eq!(merged["online"], true);

    let mut h = h;
    h.app.poll_now().await;
    let list = devices(&h).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 3);
    let phone = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == a)
        .unwrap();
    assert_eq!(phone["otherMacs"], json!([PHONE_B.to_string()]));
    assert_eq!(phone["ips"], json!(["192.168.1.20", "192.168.1.21"]));
    assert_eq!(phone["online"], true);
}

#[tokio::test]
async fn keeps_one_device_after_the_merged_address_shows_up_again() {
    let mut h = harness().await;
    let list = devices(&h).await;
    let (a, b) = (id_of(&list, PHONE_A), id_of(&list, PHONE_B));
    send(&h, post_merge(a, &json!({ "otherId": b }))).await;

    h.source.set_neighbors(vec![
        neighbor("192.168.1.1", ROUTER),
        neighbor("192.168.1.77", PHONE_B),
    ]);
    h.app.poll_now().await;

    let list = devices(&h).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 3);
    let phone = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == a)
        .unwrap();
    assert_eq!(phone["online"], true, "seen again under its other address");
    assert!(
        phone["ips"]
            .as_array()
            .unwrap()
            .contains(&json!("192.168.1.77"))
    );
}

#[tokio::test]
async fn the_kept_device_takes_the_other_ones_name_when_it_has_none() {
    let h = harness().await;
    let list = devices(&h).await;
    let (a, b) = (id_of(&list, PHONE_A), id_of(&list, PHONE_B));
    let rename = request("PATCH", &format!("/api/v1/devices/{b}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "name": "Anna phone" }).to_string()))
        .unwrap();
    send(&h, rename).await;

    let merged = json_of(send(&h, post_merge(a, &json!({ "otherId": b }))).await).await;
    assert_eq!(merged["userName"], "Anna phone");
    assert_eq!(merged["name"], "Anna phone");
}

#[tokio::test]
async fn answers_404_for_a_device_that_does_not_exist() {
    let h = harness().await;
    let a = id_of(&devices(&h).await, PHONE_A);

    for (id, other) in [(a, 999), (999, a)] {
        let response = send(&h, post_merge(id, &json!({ "otherId": other }))).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
    }
}

#[tokio::test]
async fn answers_422_for_the_same_device_and_for_one_that_was_merged_already() {
    let h = harness().await;
    let list = devices(&h).await;
    let (a, b) = (id_of(&list, PHONE_A), id_of(&list, PHONE_B));

    let same = send(&h, post_merge(a, &json!({ "otherId": a }))).await;
    assert_eq!(same.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let problem = json_of(same).await;
    assert_eq!(problem["status"], 422);
    assert!(!problem["detail"].as_str().unwrap().contains("SELECT"));

    assert_eq!(
        send(&h, post_merge(a, &json!({ "otherId": b })))
            .await
            .status(),
        StatusCode::OK
    );
    let again = send(&h, post_merge(a, &json!({ "otherId": b }))).await;
    assert_eq!(again.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        devices(&h).await["items"].as_array().unwrap().len(),
        4,
        "nothing changed"
    );
}

#[tokio::test]
async fn refuses_to_combine_the_router_or_this_pc_with_another_device() {
    let h = harness().await;
    let list = devices(&h).await;
    let (a, router, pc) = (
        id_of(&list, PHONE_A),
        id_of(&list, ROUTER),
        id_of(&list, PC),
    );

    for (id, other) in [(a, router), (router, a), (a, pc), (pc, a), (router, pc)] {
        let response = send(&h, post_merge(id, &json!({ "otherId": other }))).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let problem = json_of(response).await;
        assert!(
            problem["detail"]
                .as_str()
                .unwrap()
                .contains("router and this PC"),
            "{problem}"
        );
    }
    assert_eq!(
        devices(&h).await["items"].as_array().unwrap().len(),
        4,
        "nothing changed"
    );
}

#[tokio::test]
async fn rejects_a_merge_body_that_is_wrong() {
    let h = harness().await;
    let a = id_of(&devices(&h).await, PHONE_A);
    for body in [
        json!({}),
        json!({ "otherId": "4" }),
        json!({ "otherId": 4, "extra": true }),
    ] {
        let response = send(&h, post_merge(a, &body)).await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{body}"
        );
    }
    let bad_id = send(&h, post_merge(0, &json!({ "otherId": 1 }))).await;
    assert_eq!(bad_id.status(), StatusCode::NOT_FOUND);
    let text_id = send(
        &h,
        request("POST", "/api/v1/devices/abc/merge")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{\"otherId\":1}"))
            .unwrap(),
    )
    .await;
    assert_eq!(text_id.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_desktop_app_may_send_the_merge_request() {
    let h = harness().await;
    let preflight = request("OPTIONS", "/api/v1/devices/3/merge")
        .header(header::ORIGIN, "http://tauri.localhost")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
        .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "content-type")
        .body(Body::empty())
        .unwrap();
    let response = send(&h, preflight).await;
    assert!(response.status().is_success());
    let allowed = response.headers()[header::ACCESS_CONTROL_ALLOW_METHODS]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(allowed.contains("POST"), "{allowed}");
}

#[tokio::test]
async fn keeps_the_merge_after_the_server_starts_again() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let source = Arc::new(FakeNetSource::new());
    source.set_network(Some(network()));
    source.set_neighbors(vec![
        neighbor("192.168.1.20", PHONE_A),
        neighbor("192.168.1.21", PHONE_B),
    ]);
    let first = harness_with(Arc::clone(&store), Arc::clone(&source)).await;
    let list = devices(&first).await;
    let (a, b) = (id_of(&list, PHONE_A), id_of(&list, PHONE_B));
    send(&first, post_merge(a, &json!({ "otherId": b }))).await;
    drop(first);

    let second = harness_with(store, source).await;
    let list = devices(&second).await;
    assert_eq!(
        list["items"].as_array().unwrap().len(),
        2,
        "this PC and the merged phone"
    );
}
