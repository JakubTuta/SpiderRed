//! `/api/v1/block-lists`: the block lists, and the one place a copy of a list comes in
//! (ADR-033).

use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, header};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use jiff::Timestamp;
use spiderred_core::api::{BlockList, BlockListList, BlockListState, UpdateBlockListRequest};
use spiderred_core::blocklists::{self, MAX_LIST_BYTES};
use spiderred_core::control::changes;
use spiderred_store::{BlockListRow, CopyCounts, Store};

use crate::blocking::with_store;
use crate::blocking_routes::announce;
use crate::caller::Caller;
use crate::error::{ApiError, ApiJson};
use crate::state::AppState;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/block-lists", get(list))
        .route("/api/v1/block-lists/{id}", patch(update))
        .route("/api/v1/block-lists/{id}/upload", post(upload))
}

/// Every list of the catalog, and what was chosen for it.
async fn list(State(state): State<AppState>) -> Result<Json<BlockListList>, ApiError> {
    let now = state.clock.now();
    let rows = with_store(&state.store, Store::block_lists).await?;
    Ok(Json(BlockListList {
        items: rows.iter().filter_map(|row| dto(row, now)).collect(),
    }))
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
    dto(&after, now).map(Json).ok_or_else(not_found)
}

/// Keeps a copy of a list that the desktop app downloaded. The body is the text of the list.
async fn upload(
    State(state): State<AppState>,
    caller: Caller,
    id: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<BlockList>, ApiError> {
    caller.require_admin(&state)?;
    let Path(id) = id?;
    if blocklists::source(&id).is_none() {
        return Err(not_found());
    }
    if !is_plain_text(&headers) {
        return Err(ApiError::unsupported_media_type(
            "Send the list as text/plain.",
        ));
    }
    // Only now is the body read, so a sender that may not change anything costs nothing.
    let bytes = axum::body::to_bytes(body, MAX_LIST_BYTES)
        .await
        .map_err(|_| ApiError::payload_too_large("The list is bigger than 16 MB."))?;
    let parsed = run_blocking(move || {
        blocklists::parse(&bytes).map(|parsed| {
            let counts = CopyCounts {
                names: count(parsed.blocked.len()),
                exceptions: count(parsed.exceptions.len()),
                skipped: count(parsed.skipped_lines),
            };
            (parsed.to_text(), counts)
        })
    })
    .await?;
    let (text, counts) = parsed.map_err(|error| ApiError::list_unusable(error.detail()))?;
    let now = state.clock.now();
    let saved = with_store(&state.store, {
        let id = id.clone();
        move |store| store.save_block_list(&id, &text, counts, now)
    })
    .await?;
    let Some(row) = saved else {
        return Err(not_found());
    };
    announce(&state);
    dto(&row, now).map(Json).ok_or_else(not_found)
}

fn count(number: usize) -> u64 {
    u64::try_from(number).unwrap_or(u64::MAX)
}

fn not_found() -> ApiError {
    ApiError::not_found("There is no block list with this id.")
}

/// The request says the body is plain text. A character set after it is fine.
fn is_plain_text(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("text/plain"))
}

/// Runs work that takes a while away from the async runtime (CLAUDE.md section 5).
async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        tracing::error!(%error, "a task that reads a list failed");
        ApiError::internal()
    })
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
