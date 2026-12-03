//! `/api/v1/blocking`: how blocking is doing, and the pause (ADR-030).

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use spiderred_core::api::{
    BackendMode, BlockingState, BlockingStatus, PauseChoice, PauseReason, UpdateBlockingRequest,
};
use spiderred_core::control::{changes, timing};
use spiderred_core::live::Resource;
use spiderred_store::PauseState;

use crate::blocking::{effective_pause, with_store};
use crate::caller::Caller;
use crate::error::{ApiError, ApiJson};
use crate::state::AppState;

pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/api/v1/blocking", get(status).patch(update))
}

/// How blocking is doing, and whether the sender may change it.
async fn status(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Json<BlockingStatus>, ApiError> {
    Ok(Json(build_status(&state, &caller).await?))
}

/// Pauses blocking, or ends the pause.
async fn update(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<UpdateBlockingRequest>,
) -> Result<Json<BlockingStatus>, ApiError> {
    caller.require_admin(&state)?;
    if let Some(choice) = request.pause {
        let now = state.clock.now();
        let changed = with_store(&state.store, move |store| {
            let paused_now = effective_pause(store.pause_state()?, now).is_some();
            match choice {
                PauseChoice::Resume => {
                    if !paused_now {
                        return Ok(false);
                    }
                    store.set_pause(None)?;
                    store.record_change(now, changes::resumed())?;
                }
                PauseChoice::FifteenMinutes | PauseChoice::OneHour | PauseChoice::UntilResumed => {
                    let until = match choice {
                        PauseChoice::FifteenMinutes => Some(timing::in_minutes(now, 15)),
                        PauseChoice::OneHour => Some(timing::in_minutes(now, 60)),
                        _ => None,
                    };
                    store.set_pause(Some(PauseState {
                        until,
                        reason: PauseReason::User,
                    }))?;
                    store.record_change(now, &changes::paused(choice))?;
                }
            }
            Ok(true)
        })
        .await?;
        if changed {
            state.blocking.wake.notify_one();
            let _ = state.events.send(Resource::Blocking);
        }
    }
    Ok(Json(build_status(&state, &caller).await?))
}

/// What blocking is doing now, from the database and from the Blocker.
pub(crate) async fn build_status(
    state: &AppState,
    caller: &Caller,
) -> Result<BlockingStatus, ApiError> {
    let now = state.clock.now();
    let (pause, last_change_id) = with_store(&state.store, move |store| {
        Ok((store.pause_state()?, store.newest_undoable_change()?))
    })
    .await?;
    let pause = effective_pause(pause, now);
    let health = *state.blocking.health.borrow();
    let blocking_state = if state.mode != BackendMode::Service {
        BlockingState::NeedsService
    } else if pause.is_some() {
        BlockingState::Paused
    } else if health.not_working {
        BlockingState::NotWorking
    } else {
        BlockingState::On
    };
    Ok(BlockingStatus {
        state: blocking_state,
        can_change: caller.can_change(),
        paused_until: pause.and_then(|pause| pause.until),
        pause_reason: pause.map(|pause| pause.reason),
        blocked_programs: if pause.is_some() {
            0
        } else {
            health.blocked_programs
        },
        last_change_id,
    })
}
