//! HTTP handlers for `/api/v1/history` (ADR-022).

use std::collections::BTreeSet;

use axum::extract::{RawQuery, State};
use axum::http::StatusCode;
use axum::routing::{delete, get};
use axum::{Json, Router};
use jiff::Timestamp;
use spiderred_core::api::{
    BlockedStats, DeviceLookupList, DeviceLookups, DevicePresence, DevicePresenceList, DnsCoverage,
    HistoryRange, HistoryResolution, HistorySize, NamedLookup, NamedLookupList, NamedUsage,
    NamedUsageList, NewSpeedTest, QualityHistory, SpeedTestList, SpeedTestResult, UsageHistory,
};
use spiderred_core::directory::{group_websites, kinds_of};
use spiderred_core::dns_sensor::{coverage, is_encrypted_dns_name};
use spiderred_core::history::{self, NameKind, Scope};
use spiderred_core::live::Resource;
use spiderred_core::model::DeviceId;
use spiderred_core::program_files::ProgramFiles;
use spiderred_core::quality;
use spiderred_core::speed_test;

use spiderred_store::AskedName;

use crate::blocking::with_store;
use crate::error::{ApiError, ApiJson};
use crate::state::AppState;

/// How many programs or websites a top list names. The rest is "everything else".
const TOP_NAMES: usize = 10;

/// How many websites are read before they are grouped by service. One service can have dozens of
/// names, so the busiest ten names would be one service and its helpers.
const WEBSITE_CANDIDATES: usize = 500;

/// How many programs are read, so that the kinds add up what more than the top ten used.
const PROGRAM_CANDIDATES: usize = 100;

/// How many devices the presence view lists.
const MOST_DEVICES: usize = 50;

/// Coverage looks at this much time (ADR-027).
const COVERAGE_MS: i64 = 24 * 60 * 60 * 1000;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/history", delete(delete_history))
        .route("/api/v1/history/usage", get(usage))
        .route("/api/v1/history/quality", get(quality))
        .route(
            "/api/v1/speed-tests",
            get(speed_tests).post(save_speed_test),
        )
        .route("/api/v1/history/programs", get(programs))
        .route("/api/v1/history/websites", get(websites))
        .route("/api/v1/history/devices", get(devices))
        .route("/api/v1/history/lookup-devices", get(lookup_devices))
        .route("/api/v1/history/lookups", get(lookups))
        .route("/api/v1/history/blocked", get(blocked))
        .route("/api/v1/history/size", get(size))
}

/// What a query string asks for: a range, and for one view also a device.
struct Asked {
    range: HistoryRange,
    device: Option<i64>,
}

/// Reads `range=<name>` and, if `device_allowed`, `device=<id>` from a query string. A missing
/// range means a day. Anything else is a bad request.
fn parse_query(query: Option<&str>, device_allowed: bool) -> Result<Asked, ApiError> {
    let mut asked = Asked {
        range: HistoryRange::Day,
        device: None,
    };
    let Some(query) = query.filter(|query| !query.is_empty()) else {
        return Ok(asked);
    };
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("range", value)) => {
                asked.range = HistoryRange::parse(value).ok_or_else(|| {
                    ApiError::bad_request("\"range\" must be hour, day, week, month or year.")
                })?;
            }
            Some(("device", value)) if device_allowed => {
                asked.device = Some(value.parse().map_err(|_| {
                    ApiError::bad_request("\"device\" must be the id of a device.")
                })?);
            }
            _ => {
                return Err(ApiError::bad_request(if device_allowed {
                    "Only \"range\" and \"device\" can be asked for here."
                } else {
                    "Only \"range\" can be asked for here."
                }));
            }
        }
    }
    Ok(asked)
}

/// The buckets of a range and the first and last start, for the database to look between.
struct Window {
    range: HistoryRange,
    starts: Vec<Timestamp>,
    from_ms: i64,
    to_ms: i64,
}

fn window(state: &AppState, query: Option<&str>) -> Result<Window, ApiError> {
    window_of(state, parse_query(query, false)?.range)
}

fn window_of(state: &AppState, range: HistoryRange) -> Result<Window, ApiError> {
    let starts = history::window(range, state.clock.now(), &state.time_zone.get());
    let (Some(first), Some(last)) = (starts.first(), starts.last()) else {
        return Err(ApiError::internal());
    };
    Ok(Window {
        range,
        from_ms: first.as_millisecond(),
        to_ms: last.as_millisecond(),
        starts,
    })
}

/// Data used per bucket of time: this PC and the whole home.
async fn usage(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<UsageHistory>, ApiError> {
    let window = window(&state, query.as_deref())?;
    let resolution = window.range.resolution();
    let (from, to) = (window.from_ms, window.to_ms);
    let rows = with_store(&state.store, move |store| {
        store.usage_rows(resolution, from, to)
    })
    .await?;
    Ok(Json(UsageHistory {
        range: window.range,
        resolution,
        items: history::usage_buckets(&window.starts, &rows),
    }))
}

/// How good the connection was per bucket of time (ADR-041).
async fn quality(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<QualityHistory>, ApiError> {
    let window = window(&state, query.as_deref())?;
    let resolution = window.range.resolution();
    let (from, to) = (window.from_ms, window.to_ms);
    let rows = with_store(&state.store, move |store| {
        store.quality_rows(resolution, from, to)
    })
    .await?;
    Ok(Json(QualityHistory {
        range: window.range,
        resolution,
        items: quality::buckets(&window.starts, &rows),
    }))
}

/// How many speed tests the list holds.
const SPEED_TESTS_LISTED: u32 = 50;

/// The newest speed tests (ADR-042).
async fn speed_tests(State(state): State<AppState>) -> Result<Json<SpeedTestList>, ApiError> {
    let items = with_store(&state.store, |store| store.speed_tests(SPEED_TESTS_LISTED)).await?;
    Ok(Json(SpeedTestList { items }))
}

/// Saves a speed test that the desktop app ran (ADR-042). The time is the server's.
async fn save_speed_test(
    State(state): State<AppState>,
    ApiJson(test): ApiJson<NewSpeedTest>,
) -> Result<(StatusCode, Json<SpeedTestResult>), ApiError> {
    speed_test::validate(&test).map_err(ApiError::bad_request)?;
    let at = state.clock.now();
    let saved = test.clone();
    with_store(&state.store, move |store| {
        store.record_speed_test(at.as_millisecond(), &saved)
    })
    .await?;
    let _ = state.events.send(Resource::SpeedTests);
    Ok((StatusCode::CREATED, Json(speed_test::result(at, test))))
}

/// The programs that used the most data.
async fn programs(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<NamedUsageList>, ApiError> {
    top_list(&state, query.as_deref(), NameKind::Program, Scope::Pc).await
}

/// The websites that used the most data.
async fn websites(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<NamedUsageList>, ApiError> {
    top_list(&state, query.as_deref(), NameKind::Website, Scope::Internet).await
}

/// The busiest names of `kind`, and what everything else used: the total of `scope` minus what
/// the listed names used.
async fn top_list(
    state: &AppState,
    query: Option<&str>,
    kind: NameKind,
    scope: Scope,
) -> Result<Json<NamedUsageList>, ApiError> {
    let window = window(state, query)?;
    let resolution = window.range.resolution();
    let (from, to) = (window.from_ms, window.to_ms);
    let candidates = match kind {
        NameKind::Program => PROGRAM_CANDIDATES,
        NameKind::Website => WEBSITE_CANDIDATES,
    };
    let (items, files, total) = with_store(&state.store, move |store| {
        let items = store.top_names(kind, resolution, from, to, candidates)?;
        let files = match kind {
            NameKind::Program => ProgramFiles::from_saved(store.program_files()?),
            NameKind::Website => ProgramFiles::default(),
        };
        let total = store
            .usage_rows(resolution, from, to)?
            .iter()
            .filter(|row| row.scope == scope)
            .fold((0_u64, 0_u64), |(received, sent), row| {
                (
                    received.saturating_add(row.totals.received),
                    sent.saturating_add(row.totals.sent),
                )
            });
        Ok((items, files, total))
    })
    .await?;
    let filter = state.blocking.filter.current();
    let mut items = explain(kind, items, &files, &|name| filter.is_listed(name));
    let kinds = kinds_of(&items);
    items.truncate(TOP_NAMES);
    let listed = items.iter().fold((0_u64, 0_u64), |(received, sent), item| {
        (
            received.saturating_add(item.received_bytes),
            sent.saturating_add(item.sent_bytes),
        )
    });
    Ok(Json(NamedUsageList {
        range: window.range,
        items,
        other_received_bytes: total.0.saturating_sub(listed.0),
        other_sent_bytes: total.1.saturating_sub(listed.1),
        kinds,
    }))
}

/// Adds the plain words: to a program from the directory or what its file says, and to websites
/// of one service or owner together (ADR-025, ADR-046). Returns every row, biggest first.
fn explain(
    kind: NameKind,
    items: Vec<NamedUsage>,
    files: &ProgramFiles,
    listed: &dyn Fn(&str) -> bool,
) -> Vec<NamedUsage> {
    match kind {
        NameKind::Program => items
            .into_iter()
            .map(|item| NamedUsage {
                about: files.about(&item.name),
                ..item
            })
            .collect(),
        NameKind::Website => group_websites(items, listed),
    }
}

/// How long each device was online, per bucket. The router and this PC are always there, so
/// they are left out.
async fn devices(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<DevicePresenceList>, ApiError> {
    let window = window(&state, query.as_deref())?;
    let resolution = window.range.resolution();
    let (from, to) = (window.from_ms, window.to_ms);
    let (presence, usage) = with_store(&state.store, move |store| {
        Ok((
            store.presence_rows(resolution, from, to)?,
            store.usage_rows(resolution, from, to)?,
        ))
    })
    .await?;

    let watched_seconds = history::usage_buckets(&window.starts, &usage)
        .iter()
        .map(|bucket| bucket.watched_seconds)
        .collect();
    let live = state.live.borrow().clone();
    let mut items: Vec<DevicePresence> = history::presence_by_device(&window.starts, &presence)
        .into_iter()
        .filter_map(|(device_id, buckets)| {
            let device = live
                .devices
                .iter()
                .find(|device| device.id == device_id.0)?;
            if device.is_router || device.is_this_pc {
                return None;
            }
            Some(DevicePresence {
                device_id: device.id,
                name: device.name.clone(),
                kind: device.kind,
                online_seconds: buckets
                    .iter()
                    .fold(0_u32, |sum, cell| sum.saturating_add(*cell)),
                buckets,
            })
        })
        .collect();
    items.sort_by(|a, b| {
        b.online_seconds
            .cmp(&a.online_seconds)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    items.truncate(MOST_DEVICES);

    Ok(Json(DevicePresenceList {
        range: window.range,
        resolution,
        starts: window.starts,
        watched_seconds,
        items,
    }))
}

/// Name lookups are kept by the hour and the day, so a range of minutes cannot be answered.
fn lookup_window(state: &AppState, asked: &Asked) -> Result<Window, ApiError> {
    if asked.range == HistoryRange::Hour {
        return Err(ApiError::bad_request(
            "Name lookups are kept by the hour and the day. Use day, week, month or year.",
        ));
    }
    window_of(state, asked.range)
}

/// How often each device asked for names, and how long the name server was on. The
/// router and this PC are left out.
async fn lookup_devices(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<DeviceLookupList>, ApiError> {
    let asked = parse_query(query.as_deref(), false)?;
    let window = lookup_window(&state, &asked)?;
    let resolution = window.range.resolution();
    let (from, to) = (window.from_ms, window.to_ms);
    let (by_device, sensor) = with_store(&state.store, move |store| {
        Ok((
            store.lookups_by_device(resolution, from, to)?,
            store.sensor_rows(resolution, from, to)?,
        ))
    })
    .await?;

    let live = state.live.borrow().clone();
    let mut items: Vec<DeviceLookups> = by_device
        .into_iter()
        .filter_map(|(device_id, lookups)| {
            let device = live
                .devices
                .iter()
                .find(|device| device.id == device_id.0)?;
            if device.is_router || device.is_this_pc {
                return None;
            }
            Some(DeviceLookups {
                device_id: device.id,
                name: device.name.clone(),
                kind: device.kind,
                lookups,
            })
        })
        .collect();
    items.truncate(MOST_DEVICES);
    Ok(Json(DeviceLookupList {
        range: window.range,
        items,
        total_lookups: sensor
            .iter()
            .fold(0_u64, |sum, row| sum.saturating_add(row.lookups)),
        measured_seconds: measured_seconds(&sensor),
    }))
}

/// The names one device asked for most. Names of one service are put together, as for websites.
async fn lookups(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<NamedLookupList>, ApiError> {
    let asked = parse_query(query.as_deref(), true)?;
    let Some(device_id) = asked.device else {
        return Err(ApiError::bad_request("Say which device with \"device\"."));
    };
    if !state
        .live
        .borrow()
        .devices
        .iter()
        .any(|device| device.id == device_id)
    {
        return Err(ApiError::not_found("There is no device with that id."));
    }
    let window = lookup_window(&state, &asked)?;
    let resolution = window.range.resolution();
    let (from, to) = (window.from_ms, window.to_ms);
    let (names, total) = with_store(&state.store, move |store| {
        let names = store.lookups_of_device(
            DeviceId(device_id),
            resolution,
            from,
            to,
            WEBSITE_CANDIDATES,
        )?;
        let total = store
            .lookups_by_device(resolution, from, to)?
            .into_iter()
            .find(|(device, _)| device.0 == device_id)
            .map_or(0, |(_, lookups)| lookups);
        Ok((names, total))
    })
    .await?;

    let filter = state.blocking.filter.current();
    let mut items = named_lookups(names, &|name| filter.is_listed(name));
    items.truncate(TOP_NAMES);
    let listed = items
        .iter()
        .fold(0_u64, |sum, item| sum.saturating_add(item.lookups));
    Ok(Json(NamedLookupList {
        range: window.range,
        device_id,
        items,
        other_lookups: total.saturating_sub(listed),
    }))
}

/// Names with how often they were asked for and blocked, put together by service or owner
/// (ADR-025, ADR-046), the ones asked for most first.
fn named_lookups(names: Vec<AskedName>, listed: &dyn Fn(&str) -> bool) -> Vec<NamedLookup> {
    // Grouping works on bytes. Lookups go in as "received" and blocked ones as "sent", and both
    // come out as counts.
    let counted = names
        .into_iter()
        .map(|asked| NamedUsage {
            name: asked.name,
            received_bytes: asked.lookups,
            sent_bytes: asked.blocked,
            about: None,
            includes: Vec::new(),
        })
        .collect();
    group_websites(counted, listed)
        .into_iter()
        .map(|group| NamedLookup {
            name: group.name,
            lookups: group.received_bytes,
            blocked: group.sent_bytes,
            about: group.about,
            includes: group.includes,
        })
        .collect()
}

/// How many lookups were answered with "no" over a range, and the names that were blocked most
/// (ADR-045). No device is part of the answer.
async fn blocked(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<BlockedStats>, ApiError> {
    let asked = parse_query(query.as_deref(), false)?;
    let window = lookup_window(&state, &asked)?;
    let resolution = window.range.resolution();
    let (from, to) = (window.from_ms, window.to_ms);
    let (names, sensor) = with_store(&state.store, move |store| {
        Ok((
            store.blocked_names(resolution, from, to, WEBSITE_CANDIDATES)?,
            store.sensor_rows(resolution, from, to)?,
        ))
    })
    .await?;
    // Services are put together first and then ordered by what was blocked, not by what was asked.
    let filter = state.blocking.filter.current();
    let mut items = named_lookups(names, &|name| filter.is_listed(name));
    items.sort_by(|a, b| b.blocked.cmp(&a.blocked).then_with(|| a.name.cmp(&b.name)));
    items.truncate(TOP_NAMES);
    let sum = |value: fn(&spiderred_core::history::SensorRow) -> u64| {
        sensor
            .iter()
            .fold(0_u64, |sum, row| sum.saturating_add(value(row)))
    };
    Ok(Json(BlockedStats {
        range: window.range,
        blocked_lookups: sum(|row| row.blocked),
        total_lookups: sum(|row| row.lookups),
        measured_seconds: measured_seconds(&sensor),
        items,
        buckets: history::blocked_buckets(&window.starts, &sensor),
    }))
}

/// Which devices asked through the sensor in the last 24 hours.
pub(crate) async fn lookup_coverage(state: &AppState) -> Result<DnsCoverage, ApiError> {
    let now = state.clock.now().as_millisecond();
    let from = history::bucket_start(
        HistoryResolution::Hour,
        jiff::Timestamp::from_millisecond(now.saturating_sub(COVERAGE_MS))
            .unwrap_or(jiff::Timestamp::UNIX_EPOCH),
        &state.time_zone.get(),
    )
    .as_millisecond();
    let (pairs, sensor) = with_store(&state.store, move |store| {
        Ok((
            store.lookup_pairs_since(from)?,
            store.sensor_rows(HistoryResolution::Hour, from, now)?,
        ))
    })
    .await?;
    let asked: BTreeSet<DeviceId> = pairs.iter().map(|(device, _)| *device).collect();
    let encrypted: BTreeSet<DeviceId> = pairs
        .iter()
        .filter(|(_, name)| is_encrypted_dns_name(name))
        .map(|(device, _)| *device)
        .collect();
    let live = state.live.borrow().clone();
    Ok(coverage(
        &live.devices,
        &asked,
        &encrypted,
        measured_seconds(&sensor),
    ))
}

fn measured_seconds(rows: &[spiderred_core::history::SensorRow]) -> u64 {
    rows.iter()
        .fold(0_u64, |sum, row| sum.saturating_add(row.measured_ms))
        / 1000
}

/// How much room the saved data takes. Reading is open to every user, as for the rest of the history.
async fn size(State(state): State<AppState>) -> Result<Json<HistorySize>, ApiError> {
    let used_bytes = with_store(&state.store, spiderred_store::Store::used_bytes).await?;
    Ok(Json(HistorySize { used_bytes }))
}

/// Deletes all history. Devices and settings stay.
async fn delete_history(State(state): State<AppState>) -> Result<StatusCode, ApiError> {
    {
        // Waits for a save that is running, so it cannot write after the delete.
        let mut deletions = state.history_gate.lock().await;
        with_store(&state.store, spiderred_store::Store::delete_history).await?;
        // The monitor drops the minute it had not saved yet when it sees this change.
        *deletions += 1;
    }
    // Nobody watching is normal.
    state.feed.clear();
    let _ = state.events.send(Resource::History);
    let _ = state.events.send(Resource::SpeedTests);
    Ok(StatusCode::NO_CONTENT)
}
