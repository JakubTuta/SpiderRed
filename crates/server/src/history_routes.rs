//! HTTP handlers for `/api/v1/history` (ADR-022).

use std::sync::Arc;

use axum::extract::{RawQuery, State};
use axum::http::StatusCode;
use axum::routing::{delete, get};
use axum::{Json, Router};
use jiff::Timestamp;
use spiderred_core::api::{
    DevicePresence, DevicePresenceList, HistoryRange, NamedUsage, NamedUsageList, UsageHistory,
};
use spiderred_core::directory::group_websites;
use spiderred_core::history::{self, NameKind, Scope};
use spiderred_core::live::Resource;
use spiderred_core::program_files::ProgramFiles;
use spiderred_store::StoreError;

use crate::error::ApiError;
use crate::state::AppState;

/// How many programs or websites a top list names. The rest is "everything else".
const TOP_NAMES: usize = 10;

/// How many websites are read before they are grouped by service. One service can have dozens of
/// names, so the busiest ten names would be one service and its helpers.
const WEBSITE_CANDIDATES: usize = 500;

/// How many devices the presence view lists.
const MOST_DEVICES: usize = 50;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/history", delete(delete_history))
        .route("/api/v1/history/usage", get(usage))
        .route("/api/v1/history/programs", get(programs))
        .route("/api/v1/history/websites", get(websites))
        .route("/api/v1/history/devices", get(devices))
}

/// Reads `range=<name>` from a query string. Missing means a day. Anything else is a bad
/// request.
fn parse_range(query: Option<&str>) -> Result<HistoryRange, ApiError> {
    let Some(query) = query.filter(|query| !query.is_empty()) else {
        return Ok(HistoryRange::Day);
    };
    let mut range = HistoryRange::Day;
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("range", value)) => {
                range = HistoryRange::parse(value).ok_or_else(|| {
                    ApiError::bad_request("\"range\" must be hour, day, week, month or year.")
                })?;
            }
            _ => {
                return Err(ApiError::bad_request(
                    "Only \"range\" can be asked for here.",
                ));
            }
        }
    }
    Ok(range)
}

/// The buckets of a range and the first and last start, for the database to look between.
struct Window {
    range: HistoryRange,
    starts: Vec<Timestamp>,
    from_ms: i64,
    to_ms: i64,
}

fn window(state: &AppState, query: Option<&str>) -> Result<Window, ApiError> {
    let range = parse_range(query)?;
    let starts = history::window(range, state.clock.now(), &state.time_zone);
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

/// Runs a database read off the async runtime.
pub(crate) async fn read<T: Send + 'static>(
    state: &AppState,
    task: impl FnOnce(&spiderred_store::Store) -> Result<T, StoreError> + Send + 'static,
) -> Result<T, ApiError> {
    let store = Arc::clone(&state.store);
    let done = tokio::task::spawn_blocking(move || task(&store))
        .await
        .map_err(|error| {
            tracing::error!(%error, "history task failed");
            ApiError::internal()
        })?;
    Ok(done?)
}

/// Data used per bucket of time: this PC and the whole home.
async fn usage(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<UsageHistory>, ApiError> {
    let window = window(&state, query.as_deref())?;
    let resolution = window.range.resolution();
    let (from, to) = (window.from_ms, window.to_ms);
    let rows = read(&state, move |store| store.usage_rows(resolution, from, to)).await?;
    Ok(Json(UsageHistory {
        range: window.range,
        resolution,
        items: history::usage_buckets(&window.starts, &rows),
    }))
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
        NameKind::Program => TOP_NAMES,
        NameKind::Website => WEBSITE_CANDIDATES,
    };
    let (items, files, total) = read(state, move |store| {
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
    let items = explain(kind, items, &files);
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
    }))
}

/// Adds the plain words: to a program from the directory or what its file says, and to websites
/// of one service together (ADR-025).
fn explain(kind: NameKind, items: Vec<NamedUsage>, files: &ProgramFiles) -> Vec<NamedUsage> {
    match kind {
        NameKind::Program => items
            .into_iter()
            .map(|item| NamedUsage {
                about: files.about(&item.name),
                ..item
            })
            .collect(),
        NameKind::Website => group_websites(items, TOP_NAMES),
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
    let (presence, usage) = read(&state, move |store| {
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

/// Deletes all history. Devices and settings stay.
async fn delete_history(State(state): State<AppState>) -> Result<StatusCode, ApiError> {
    read(&state, spiderred_store::Store::delete_history).await?;
    // The minute that was not written yet must not come back.
    state.history_reset.notify_one();
    // Nobody watching is normal.
    let _ = state.events.send(Resource::History);
    Ok(StatusCode::NO_CONTENT)
}
