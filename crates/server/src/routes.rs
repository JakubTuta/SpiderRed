//! HTTP handlers for `/api/v1`.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{Stream, StreamExt, stream};
use spiderred_core::api::{
    AlertList, ConnectionList, Device, DeviceDetail, DeviceList, DeviceSource, DnsSensorState,
    DnsSensorStatus, FeedList, HISTORY_DAYS_CHOICES, Health, LIVE_INTERVAL_CHOICES, LiveSpeed,
    MergeDeviceRequest, NetworkSummary, OpenConnectionList, Quality, RemoteKind, Settings,
    TrafficList, UpdateDeviceRequest, UpdateSettingsRequest,
};
use spiderred_core::control::changes;
use spiderred_core::devices::display_name;
use spiderred_core::directory::{about_names, mark_listed};
use spiderred_core::history::week_start;
use spiderred_core::model::{DeviceId, DeviceName};
use spiderred_core::presence::Presence;
use spiderred_core::program_files::ProgramFiles;
use spiderred_store::MergeOutcome;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;

use crate::blocking::with_store;
use crate::blocking_routes;
use crate::caller::Caller;
use crate::error::{ApiError, ApiJson};
use crate::history_routes;
use crate::home_network::Accepted;
use crate::insight_routes;
use crate::list_routes;
use crate::router_routes;
use crate::state::AppState;

/// How often an idle event stream sends a comment so proxies and browsers keep it open.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/network", get(network))
        .route("/api/v1/network/home", post(accept_network))
        .route("/api/v1/discovery/scan", post(search_now))
        .route("/api/v1/devices", get(devices))
        .route(
            "/api/v1/devices/{id}",
            get(device_detail).patch(update_device),
        )
        .route("/api/v1/devices/{id}/merge", post(merge_device))
        .route("/api/v1/connections", get(connections))
        .route("/api/v1/traffic", get(traffic))
        .route("/api/v1/live", get(live_speed))
        .route("/api/v1/quality", get(quality))
        .route("/api/v1/feed", get(feed))
        .route("/api/v1/feed/open", get(open_connections))
        .route("/api/v1/alerts", get(alerts))
        .route("/api/v1/settings", get(settings).patch(update_settings))
        .route("/api/v1/lookups", get(lookups))
        .route("/api/v1/events", get(events))
        .merge(blocking_routes::router())
        .merge(history_routes::router())
        .merge(insight_routes::router())
        .merge(list_routes::router())
        .merge(router_routes::router())
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
}

async fn not_found() -> ApiError {
    ApiError::not_found("There is nothing at this address.")
}

async fn method_not_allowed() -> ApiError {
    ApiError::method_not_allowed()
}

async fn health(State(state): State<AppState>) -> Json<Health> {
    Json(Health {
        status: "ok".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        uptime_secs: state.started.elapsed().as_secs(),
        mode: state.mode(),
    })
}

async fn network(State(state): State<AppState>) -> Json<NetworkSummary> {
    let live = state.live.borrow().clone();
    Json(live.network.clone())
}

/// The person says the network this PC is on is theirs too. A search may run here from now on.
/// Anyone may say so: searching is not control (ground rule 1), and the switch for it is open too.
async fn accept_network(State(state): State<AppState>) -> Result<Json<NetworkSummary>, ApiError> {
    match state.home.accept().await? {
        Accepted::Done => {}
        Accepted::RouterUnknown => return Err(ApiError::network_unknown()),
    }
    let mut summary = state.live.borrow().network.clone();
    summary.other_network = false;
    Ok(Json(summary))
}

/// The person presses "Search now": the sweeper searches at once, at most once a minute
/// (ADR-044). Anyone may: searching is not control (ground rule 1). Answers before the search
/// has started, so the window watches the network summary for `searching`.
async fn search_now(
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<NetworkSummary>), ApiError> {
    if !state.settings.borrow().discovery_enabled {
        return Err(ApiError::cannot_search(
            "\"Search my network\" is off. Switch it on first.",
        ));
    }
    let summary = state.live.borrow().network.clone();
    if summary.other_network {
        return Err(ApiError::cannot_search(
            "This is not your home network, so it is not searched.",
        ));
    }
    // A search that is running already is the one the person wants.
    if !summary.searching
        && let Err(seconds) = state.home.search_now.ask()
    {
        return Err(ApiError::searched_just_now(seconds));
    }
    Ok((StatusCode::ACCEPTED, Json(summary)))
}

/// One device, with what each source said about it and the services it offers.
async fn device_detail(
    State(state): State<AppState>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<Json<DeviceDetail>, ApiError> {
    let Path(id) = id?;
    let unknown = || ApiError::not_found("There is no device with this id.");
    let live = state.live.borrow().clone();
    let device = live
        .devices
        .iter()
        .find(|device| device.id == id)
        .ok_or_else(unknown)?
        .clone();
    let stored = with_store(&state.store, move |store| store.device(DeviceId(id)))
        .await?
        .ok_or_else(unknown)?;
    let mut details = stored.details;
    details.sort_by_key(|detail| detail.source);
    let mut services = stored.services;
    services.sort();
    services.dedup();
    Ok(Json(DeviceDetail {
        device,
        sources: details
            .into_iter()
            .map(|detail| DeviceSource {
                source: detail.source.into(),
                name: detail.name,
                model: detail.model,
            })
            .collect(),
        services,
    }))
}

async fn devices(State(state): State<AppState>) -> Json<DeviceList> {
    let live = state.live.borrow().clone();
    Json(DeviceList {
        items: live.devices.clone(),
    })
}

async fn connections(State(state): State<AppState>) -> Json<ConnectionList> {
    let live = state.live.borrow().clone();
    let filter = state.blocking.filter.current();
    let mut about = live.connection_about.clone();
    mark_listed(
        &mut about,
        live.connections
            .iter()
            .filter(|connection| connection.remote_kind == RemoteKind::Website)
            .map(|connection| connection.remote_name.as_str()),
        &|name| filter.is_listed(name),
    );
    Json(ConnectionList {
        items: live.connections.clone(),
        about,
    })
}

/// How fast each program uses the network, or that this cannot be measured right now.
async fn traffic(State(state): State<AppState>) -> Json<TrafficList> {
    let live = state.live.borrow().clone();
    Json(live.traffic.clone())
}

/// The last few alerts, oldest first. `?after=<id>` returns only newer ones.
async fn alerts(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<AlertList>, ApiError> {
    let after = parse_after(query.as_deref())?;
    // The desktop app asks every few seconds while it runs. That is how the weekly summary
    // knows a notification can be shown.
    state.alerts.note_reader();
    Ok(Json(AlertList {
        items: state.alerts.after(after),
    }))
}

/// Reads `after=<number>` from a query string. Missing means 0. Anything else is a bad request.
fn parse_after(query: Option<&str>) -> Result<u64, ApiError> {
    let Some(query) = query.filter(|query| !query.is_empty()) else {
        return Ok(0);
    };
    let mut after = 0;
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("after", value)) => {
                after = value
                    .parse()
                    .map_err(|_| ApiError::bad_request("\"after\" must be a whole number."))?;
            }
            _ => {
                return Err(ApiError::bad_request(
                    "Only \"after\" can be asked for here.",
                ));
            }
        }
    }
    Ok(after)
}

async fn settings(State(state): State<AppState>) -> Json<Settings> {
    Json(*state.settings.borrow())
}

/// How the DNS sensor is doing (ADR-027).
async fn lookups(State(state): State<AppState>) -> Result<Json<DnsSensorStatus>, ApiError> {
    let mut status = state.dns_status.borrow().clone();
    // Who asks only means something while the sensor is on.
    if !matches!(
        status.state,
        DnsSensorState::Off | DnsSensorState::NeedsService
    ) {
        status.coverage = history_routes::lookup_coverage(&state).await?;
    }
    Ok(Json(status))
}

/// Saves the settings that are present in the body. The sweeper notices the change right away.
async fn update_settings(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<UpdateSettingsRequest>,
) -> Result<Json<Settings>, ApiError> {
    if let Some(days) = request.history_days
        && !HISTORY_DAYS_CHOICES.contains(&days)
    {
        return Err(ApiError::invalid_setting(
            "SpiderRed can keep history for 7, 30, 90 or 365 days.",
        ));
    }
    if let Some(secs) = request.live_interval_secs
        && !LIVE_INTERVAL_CHOICES.contains(&secs)
    {
        return Err(ApiError::invalid_setting(
            "SpiderRed can read the speed every 1, 2, 5 or 10 seconds.",
        ));
    }
    // The home name server needs the background helper. Switching it either way changes
    // what the website and device rules do and opens or closes a firewall rule, so it needs an
    // administrator. Without the helper there is nothing to switch off.
    if request.dns_sensor.is_some() && state.service.is_some() {
        caller.require_admin(&state)?;
    }
    if request.dns_sensor == Some(true) && state.service.is_none() {
        return Err(ApiError::needs_service());
    }
    // Turning the weekly summary on starts it with the next week, not with a notification
    // right now (ADR-026). The week is marked before the setting is saved, so the sender never
    // sees the switch on with the old marker.
    let turning_digest_on =
        request.weekly_digest == Some(true) && !state.settings.borrow().weekly_digest;
    let this_week = week_start(state.clock.now(), &state.time_zone.get());
    let saved = with_store(&state.store, move |store| {
        if turning_digest_on {
            store.set_digest_week(this_week)?;
        }
        store.update_settings(&request)
    })
    .await?;
    state.settings.send_replace(saved);
    Ok(Json(saved))
}

async fn update_device(
    State(state): State<AppState>,
    id: Result<Path<i64>, PathRejection>,
    ApiJson(request): ApiJson<UpdateDeviceRequest>,
) -> Result<Json<Device>, ApiError> {
    let Path(id) = id?;
    let name = request.name.as_deref().map(DeviceName::parse).transpose()?;

    let updated = with_store(&state.store, move |store| {
        store.rename_device(DeviceId(id), name.as_ref())
    })
    .await?;
    let Some(updated) = updated else {
        return Err(ApiError::not_found("There is no device with this id."));
    };

    // Ask the monitor to republish with the new name, and answer with it right away.
    state.refresh.notify_one();
    let live = state.live.borrow().clone();
    let device = live
        .devices
        .iter()
        .find(|device| device.id == id)
        .map_or_else(
            || {
                spiderred_core::devices::build_devices(
                    std::slice::from_ref(&updated),
                    &[],
                    None,
                    &Presence::new(),
                    jiff::Timestamp::now(),
                )
                .into_iter()
                .next()
            },
            |current| {
                let mut device: Device = current.clone();
                device.user_name.clone_from(&updated.user_name);
                device.name = display_name(
                    device.user_name.as_deref(),
                    device.is_router,
                    device.is_this_pc,
                    device.discovered_name.as_deref(),
                );
                Some(device)
            },
        );
    device.map(Json).ok_or_else(ApiError::internal)
}

/// Makes the device in the address and the device `otherId` one device. Answers with the
/// merged device. 404 when either does not exist, 422 when they are the same or one was merged
/// before.
async fn merge_device(
    State(state): State<AppState>,
    caller: Caller,
    id: Result<Path<i64>, PathRejection>,
    ApiJson(request): ApiJson<MergeDeviceRequest>,
) -> Result<Json<Device>, ApiError> {
    let Path(id) = id?;
    let other_id = request.other_id;
    {
        // The router and this PC are what the rest of SpiderRed stands on: a rule that moved onto
        // one of them could cut the whole home or SpiderRed itself. A device that is not in the
        // list is for the store to report.
        let live = state.live.borrow();
        let find = |wanted: i64| live.devices.iter().find(|device| device.id == wanted);
        if let (Some(first), Some(second)) = (find(id), find(other_id))
            && [first, second]
                .iter()
                .any(|device| device.is_router || device.is_this_pc)
        {
            return Err(ApiError::cannot_merge(
                "Your router and this PC cannot be combined with another device.",
            ));
        }
    }
    // Combining two devices moves the rules of one to the other, so it changes what is blocked.
    // Only a Windows administrator may do that, and the store looks at the rules in the same
    // transaction as the merge. Without a rule it is only a name.
    let admin = caller.require_admin(&state).is_ok();
    let outcome = with_store(&state.store, move |store| {
        store.merge_devices(DeviceId(id), DeviceId(other_id), admin)
    })
    .await?;
    let (merged, rules_moved) = match outcome {
        MergeOutcome::Merged {
            device,
            rules_moved,
        } => (*device, rules_moved),
        MergeOutcome::NeedsAdmin => {
            return Err(caller
                .require_admin(&state)
                .err()
                .unwrap_or_else(ApiError::needs_admin));
        }
        MergeOutcome::UnknownDevice => {
            return Err(ApiError::not_found("There is no device with this id."));
        }
        MergeOutcome::NotMergeable => {
            return Err(ApiError::cannot_merge(
                "Pick a different device. These two are the same entry, or one of them was merged already.",
            ));
        }
    };

    // Ask the monitor to republish without the merged entry, and answer with the result.
    state.refresh.notify_one();
    let live = state.live.borrow().clone();
    if rules_moved {
        let name_of = |device_id: i64| {
            live.devices
                .iter()
                .find(|device| device.id == device_id)
                .map_or_else(|| "a device".to_owned(), |device| device.name.clone())
        };
        let text = changes::rules_moved(&name_of(request.other_id), &name_of(id));
        let now = state.clock.now();
        with_store(&state.store, move |store| {
            store.record_change(now, &text).map(|_| ())
        })
        .await?;
        blocking_routes::announce(&state);
    }
    let online = live
        .devices
        .iter()
        .any(|device| (device.id == id || device.id == request.other_id) && device.online);
    let mut device = spiderred_core::devices::build_devices(
        std::slice::from_ref(&merged),
        &[],
        None,
        &Presence::new(),
        jiff::Timestamp::now(),
    )
    .into_iter()
    .next()
    .ok_or_else(ApiError::internal)?;
    device.online = online;
    Ok(Json(device))
}

/// Server-sent events: `network.changed`, `devices.changed`, `connections.changed`.
///
/// Events carry no data. The UI refetches the matching resource. If a slow client misses events
/// it receives `resync` and should refetch everything.
/// The speed of this PC over the last minutes (ADR-040).
/// What the echo requests to the router and the name server showed lately (ADR-041).
/// The newest lines of the live feed (ADR-043). `?after=<id>` returns only newer ones.
async fn feed(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<FeedList>, ApiError> {
    let after = parse_after(query.as_deref())?;
    let devices = Arc::clone(&state.live.borrow()).devices.clone();
    let (items, latest_id) = state.feed.read(after, &devices);
    let files = with_store(&state.store, |store| {
        Ok(ProgramFiles::from_saved(store.program_files()?))
    })
    .await?;
    let mut about = about_names(
        items.iter().filter_map(|line| line.program.as_deref()),
        items.iter().filter_map(|line| line.website.as_deref()),
        &files,
    );
    let filter = state.blocking.filter.current();
    mark_listed(
        &mut about,
        items.iter().filter_map(|line| line.website.as_deref()),
        &|name| filter.is_listed(name),
    );
    Ok(Json(FeedList {
        items,
        latest_id,
        about,
    }))
}

/// The connections that are open now, with when each opened and how much data it moved (ADR-048).
async fn open_connections(
    State(state): State<AppState>,
) -> Result<Json<OpenConnectionList>, ApiError> {
    let usage_measured = state.live.borrow().traffic.available;
    let items = state.feed.open_connections(usage_measured);
    let files = with_store(&state.store, |store| {
        Ok(ProgramFiles::from_saved(store.program_files()?))
    })
    .await?;
    let websites: Vec<&str> = items
        .iter()
        .filter(|row| row.remote_kind == RemoteKind::Website)
        .map(|row| row.remote_name.as_str())
        .collect();
    let mut about = about_names(
        items.iter().map(|row| row.program.as_str()),
        websites.iter().copied(),
        &files,
    );
    let filter = state.blocking.filter.current();
    mark_listed(&mut about, websites.iter().copied(), &|name| {
        filter.is_listed(name)
    });
    Ok(Json(OpenConnectionList {
        items,
        usage_measured,
        about,
    }))
}

async fn quality(State(state): State<AppState>) -> Json<Quality> {
    Json(state.quality.snapshot())
}

async fn live_speed(State(state): State<AppState>) -> Json<LiveSpeed> {
    Json(state.live_speed.snapshot())
}

/// What changed, as events without data, and the newest speed, as `live.changed` with its point
/// (ADR-008, ADR-040).
async fn events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let changes = BroadcastStream::new(state.events.subscribe()).map(|received| {
        let event = match received {
            Ok(resource) => Event::default().event(resource.event_name()),
            Err(BroadcastStreamRecvError::Lagged(_)) => Event::default().event("resync"),
        };
        // A non-empty data line is required: browsers drop events without data.
        Ok(event.data("{}"))
    });
    // A point that was missed is only a gap in the chart, so a lagging stream just skips it.
    let points = BroadcastStream::new(state.live_speed.subscribe()).filter_map(|received| {
        std::future::ready(
            received
                .ok()
                .and_then(|point| Event::default().event("live.changed").json_data(point).ok())
                .map(Ok),
        )
    });
    let stream =
        stream::select(changes, points).take_until(state.shutdown.clone().cancelled_owned());
    Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
}
