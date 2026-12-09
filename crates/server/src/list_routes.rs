//! `/api/v1/block-lists`: the block lists, and a way to ask for their copies (ADR-033).

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use jiff::Timestamp;
use spiderred_core::api::{
    BlockList, BlockListList, BlockListState, RefreshBlockListsRequest, UpdateBlockListRequest,
};
use spiderred_core::blocklists;
use spiderred_core::control::changes;
use spiderred_store::{BlockListRow, Store};

use crate::blocking::with_store;
use crate::blocking_routes::announce;
use crate::caller::Caller;
use crate::error::{ApiError, ApiJson};
use crate::state::AppState;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/block-lists", get(list))
        .route("/api/v1/block-lists/refresh", post(refresh))
        .route("/api/v1/block-lists/{id}", patch(update))
}

/// Every list of the catalog, and what was chosen for it.
async fn list(State(state): State<AppState>) -> Result<Json<BlockListList>, ApiError> {
    let now = state.clock.now();
    let rows = with_store(&state.store, Store::block_lists).await?;
    Ok(Json(lists_of(&state, &rows, now)))
}

fn lists_of(state: &AppState, rows: &[BlockListRow], now: Timestamp) -> BlockListList {
    BlockListList {
        items: rows.iter().filter_map(|row| dto(row, now)).collect(),
        refresh: state.lists.status(),
    }
}

/// Downloads the lists that are switched on now, instead of when it is time. Answers at once,
/// with the lists and the work that was started.
async fn refresh(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<RefreshBlockListsRequest>,
) -> Result<(StatusCode, Json<BlockListList>), ApiError> {
    caller.require_admin(&state)?;
    if !state.lists.available() {
        return Err(ApiError::needs_service());
    }
    state.lists.look_now(request.force);
    let now = state.clock.now();
    let rows = with_store(&state.store, Store::block_lists).await?;
    Ok((StatusCode::ACCEPTED, Json(lists_of(&state, &rows, now))))
}

/// Switches a list on or off, or makes it only watch.
async fn update(
    State(state): State<AppState>,
    caller: Caller,
    id: Result<Path<String>, PathRejection>,
    ApiJson(request): ApiJson<UpdateBlockListRequest>,
) -> Result<Json<BlockList>, ApiError> {
    caller.require_admin(&state)?;
    let Path(id) = id?;
    let now = state.clock.now();
    let changed = with_store(&state.store, move |store| {
        store.update_block_list(&id, request.enabled, request.watch_only, now, change_text)
    })
    .await?;
    let Some((before, after)) = changed else {
        return Err(not_found());
    };
    if before != after {
        announce(&state);
    }
    if after.enabled && !before.enabled {
        // A list that was just switched on gets its copy at once, not at the next look.
        state.lists.look_now(false);
    }
    dto(&after, now).map(Json).ok_or_else(not_found)
}

fn not_found() -> ApiError {
    ApiError::not_found("There is no block list with this id.")
}

/// What a change to a list says, in plain words.
fn change_text(before: &BlockListRow, after: &BlockListRow) -> String {
    let title = blocklists::source(&after.id).map_or("a list", |source| source.title);
    match (
        before.enabled != after.enabled,
        before.watch_only != after.watch_only,
    ) {
        (true, false) => changes::list_switched(after.enabled, title),
        (false, true) => changes::list_mode_set(after.watch_only, title),
        _ => changes::list_edited(title),
    }
}

/// The list as the API shows it. `None` when the catalog has no such list.
fn dto(row: &BlockListRow, now: Timestamp) -> Option<BlockList> {
    let source = blocklists::source(&row.id)?;
    let state = match row.updated {
        None => BlockListState::WaitingForDownload,
        Some(updated) if blocklists::is_old(updated, now) => BlockListState::Old,
        Some(_) => BlockListState::Ready,
    };
    Some(BlockList {
        id: row.id.clone(),
        title: source.title.to_owned(),
        description: source.description.to_owned(),
        homepage: source.homepage.to_owned(),
        license: source.license.to_owned(),
        license_note: source.license_note.to_owned(),
        enabled: row.enabled,
        watch_only: row.watch_only,
        state,
        updated_at: row.updated,
        name_count: row.name_count,
        exception_count: row.exception_count,
        blocked_lookups: row.blocked_lookups,
        would_block_lookups: row.would_block_lookups,
    })
}
