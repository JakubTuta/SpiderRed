//! `/api/v1/blocking`: how blocking is doing, and the pause (ADR-030).

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use jiff::Timestamp;
use spiderred_core::api::{
    BlockingState, BlockingStatus, ChangeList, CreateRuleRequest, DnsSensorState, NameCheck,
    NameCheckQuery, NameOutcome, PauseChoice, PauseReason, Rule, RuleAction, RuleList, RuleMode,
    RulePreview, RulePreviewQuery, RuleSubject, UpdateBlockingRequest, UpdateRuleRequest,
};
use spiderred_core::control::rules::{self, RuleError};
use spiderred_core::control::{changes, timing};
use spiderred_core::filter::Hit;
use spiderred_core::live::Resource;
use spiderred_core::model::DeviceId;
use spiderred_store::{CreateOutcome, PauseState, UndoOutcome};

use crate::blocking::{effective_pause, with_store};
use crate::caller::Caller;
use crate::error::{ApiError, ApiJson};
use crate::state::AppState;

/// A week in milliseconds: what a preview looks back over.
const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/blocking", get(status).patch(update))
        .route("/api/v1/rules", get(list_rules).post(create_rule))
        .route("/api/v1/rules/preview", get(preview))
        .route("/api/v1/rules/check", get(check))
        .route("/api/v1/rules/{id}", patch(update_rule).delete(delete_rule))
        .route("/api/v1/changes", get(list_changes))
        .route("/api/v1/changes/{id}/undo", post(undo_change))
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
    let (pause, last_change_id, rules, lists) = with_store(&state.store, move |store| {
        Ok((
            store.pause_state()?,
            store.newest_undoable_change()?,
            store.list_rules()?,
            store.block_lists()?,
        ))
    })
    .await?;
    let blocked_devices = rules
        .iter()
        .filter(|rule| {
            matches!(rule.subject, RuleSubject::Device { .. })
                && rule.mode == RuleMode::Enforce
                && rule.enabled
                && timing::is_active(&rule.timing, now, &state.time_zone.get())
        })
        .count();
    let uses_names = rules.iter().any(|rule| {
        matches!(
            rule.subject,
            RuleSubject::Device { .. } | RuleSubject::Websites { .. }
        ) && rule.action == RuleAction::Block
            && rule.mode == RuleMode::Enforce
            && rule.enabled
            && timing::is_active(&rule.timing, now, &state.time_zone.get())
    }) || lists.iter().any(|list| list.enabled && !list.watch_only);
    let pause = effective_pause(pause, now);
    let health = *state.blocking.health.borrow();
    let blocking_state = if state.service.is_none() {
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
        blocked_devices: if pause.is_some() {
            0
        } else {
            u32::try_from(blocked_devices).unwrap_or(u32::MAX)
        },
        name_rules_waiting: uses_names
            && pause.is_none()
            && state.service.is_some()
            && !matches!(
                state.dns_status.borrow().state,
                DnsSensorState::Running | DnsSensorState::Starting
            ),
        last_change_id,
    })
}

/// Tells the app and the Blocker that rules or the pause changed.
pub(crate) fn announce(state: &AppState) {
    state.blocking.wake.notify_one();
    let _ = state.events.send(Resource::Blocking);
}

/// A rule with `in_effect` filled in: switched on, and its timing says it applies now.
fn with_effect(mut rule: Rule, now: Timestamp, state: &AppState) -> Rule {
    rule.in_effect = rule.enabled && timing::is_active(&rule.timing, now, &state.time_zone.get());
    rule
}

/// The name of the device a rule is about, as the live list shows it.
fn device_name(state: &AppState, subject: &RuleSubject) -> Option<String> {
    let (RuleSubject::Websites {
        device_id: Some(id),
        ..
    }
    | RuleSubject::Device { device_id: id }) = subject
    else {
        return None;
    };
    let live = state.live.borrow().clone();
    Some(
        live.devices
            .iter()
            .find(|device| device.id == *id)
            .map_or_else(|| "a device".to_owned(), |device| device.name.clone()),
    )
}

/// The rules, newest first.
async fn list_rules(State(state): State<AppState>) -> Result<Json<RuleList>, ApiError> {
    let now = state.clock.now();
    let rules = with_store(&state.store, spiderred_store::Store::list_rules).await?;
    Ok(Json(RuleList {
        items: rules
            .into_iter()
            .map(|rule| with_effect(rule, now, &state))
            .collect(),
    }))
}

/// Makes a rule. 422 when it cannot be made: 400-style mistakes, a program that is protected,
/// too many rules.
async fn create_rule(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<CreateRuleRequest>,
) -> Result<(StatusCode, Json<Rule>), ApiError> {
    caller.require_admin(&state)?;
    let now = state.clock.now();
    let request = rules::normalize(&request, now)?;
    refuse_unblockable_device(&state, &request.subject)?;

    let label = changes::subject_label(
        &request.subject,
        device_name(&state, &request.subject).as_deref(),
    );
    let text = changes::created(&request, &label);
    let saved = {
        let request = request.clone();
        with_store(&state.store, move |store| {
            store.create_rule(&request, now, &text)
        })
        .await?
    };
    match saved {
        CreateOutcome::Created { rule, .. } => {
            announce(&state);
            Ok((StatusCode::CREATED, Json(with_effect(*rule, now, &state))))
        }
        CreateOutcome::UnknownDevice => Err(ApiError::invalid_rule(
            "SpiderRed does not know this device. Pick one from the list.",
        )),
        CreateOutcome::ProgramHasRule => {
            Err(ApiError::invalid_rule(&RuleError::ProgramHasRule.detail()))
        }
        CreateOutcome::DeviceHasRule => {
            Err(ApiError::invalid_rule(&RuleError::DeviceHasRule.detail()))
        }
        CreateOutcome::NoRoom(error) => Err(error.into()),
    }
}

/// A rule that blocks all of a device's internet is refused for the router, which would cut the
/// whole home, and for this PC, which would cut SpiderRed itself (ADR-034). A device that is not
/// in the live list is left to the store, which says it does not know it.
fn refuse_unblockable_device(state: &AppState, subject: &RuleSubject) -> Result<(), ApiError> {
    let RuleSubject::Device { device_id } = subject else {
        return Ok(());
    };
    let live = state.live.borrow().clone();
    let protected = live
        .devices
        .iter()
        .any(|device| device.id == *device_id && (device.is_router || device.is_this_pc));
    if protected {
        return Err(ApiError::protected(
            "Blocking your router or this PC would cut the whole home or SpiderRed itself.",
        ));
    }
    Ok(())
}

/// Changes what the body names in a rule. 404 for a rule that does not exist.
async fn update_rule(
    State(state): State<AppState>,
    caller: Caller,
    id: Result<Path<i64>, PathRejection>,
    ApiJson(request): ApiJson<UpdateRuleRequest>,
) -> Result<Json<Rule>, ApiError> {
    caller.require_admin(&state)?;
    let Path(id) = id?;
    let now = state.clock.now();
    if let Some(new_timing) = &request.timing {
        timing::validate(new_timing, now).map_err(RuleError::from)?;
    }
    let Some(before) = with_store(&state.store, move |store| store.rule(id)).await? else {
        return Err(ApiError::not_found("There is no rule with this id."));
    };
    let label = changes::subject_label(
        &before.subject,
        device_name(&state, &before.subject).as_deref(),
    );
    let text = update_text(&before, &request, &label);
    let updated = {
        let request = request.clone();
        with_store(&state.store, move |store| {
            store.update_rule(id, &request, now, &text)
        })
        .await?
    };
    let Some(updated) = updated else {
        return Err(ApiError::not_found("There is no rule with this id."));
    };
    if updated.change_id.is_some() {
        announce(&state);
    }
    Ok(Json(with_effect(updated.after, now, &state)))
}

/// What a change to a rule says, in plain words.
fn update_text(before: &Rule, request: &UpdateRuleRequest, label: &str) -> String {
    let enabled = request.enabled.filter(|enabled| *enabled != before.enabled);
    let mode = request.mode.filter(|mode| *mode != before.mode);
    let timing = request
        .timing
        .as_ref()
        .filter(|timing| **timing != before.timing);
    match (enabled, mode, timing) {
        (Some(enabled), None, None) => changes::switched(enabled, label),
        (None, Some(mode), None) => changes::mode_set(mode, label),
        (None, None, Some(_)) => changes::timing_set(label),
        _ => changes::edited(label),
    }
}

/// Removes a rule. 204 when it is gone, 404 when there was none.
async fn delete_rule(
    State(state): State<AppState>,
    caller: Caller,
    id: Result<Path<i64>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    caller.require_admin(&state)?;
    let Path(id) = id?;
    let now = state.clock.now();
    let Some(before) = with_store(&state.store, move |store| store.rule(id)).await? else {
        return Err(ApiError::not_found("There is no rule with this id."));
    };
    let label = changes::subject_label(
        &before.subject,
        device_name(&state, &before.subject).as_deref(),
    );
    let text = changes::removed(&label);
    let removed = with_store(&state.store, move |store| store.delete_rule(id, now, &text)).await?;
    if removed.is_none() {
        return Err(ApiError::not_found("There is no rule with this id."));
    }
    announce(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// What the rules and block lists do with a name right now, and which one decides (ADR-045).
async fn check(
    State(state): State<AppState>,
    query: Result<Query<NameCheckQuery>, QueryRejection>,
) -> Result<Json<NameCheck>, ApiError> {
    let Query(query) =
        query.map_err(|_| ApiError::bad_request("Say which website to check with \"name\"."))?;
    let name = rules::name_to_check(&query.name)
        .ok_or_else(|| RuleError::InvalidName(query.name.clone()))?;
    if let Some(id) = query.device_id
        && !state
            .live
            .borrow()
            .devices
            .iter()
            .any(|device| device.id == id)
    {
        return Err(ApiError::not_found("There is no device with that id."));
    }
    let decision = state
        .blocking
        .filter
        .current()
        .decide(query.device_id.map(DeviceId), &name);
    let (outcome, hit) = if let Some(rule) = decision.allowed_by {
        (NameOutcome::Allowed, Some(Hit::Rule(rule)))
    } else if let Some(hit) = decision.verdict.block {
        (NameOutcome::Blocked, Some(hit))
    } else if let Some(hit) = decision.verdict.would_block.into_iter().next() {
        (NameOutcome::Watched, Some(hit))
    } else if let Some(hit) = decision.spared {
        (NameOutcome::Spared, Some(hit))
    } else {
        (NameOutcome::Open, None)
    };
    let (rule_id, list_id) = match hit {
        Some(Hit::Rule(rule)) => (Some(rule.0), None),
        Some(Hit::List(list)) => (None, Some(list.to_string())),
        None => (None, None),
    };
    Ok(Json(NameCheck {
        name,
        outcome,
        rule_id,
        list_id,
    }))
}

/// What a rule would have touched in the last week. The program or the names are checked like
/// they are for a new rule.
async fn preview(
    State(state): State<AppState>,
    query: Result<Query<RulePreviewQuery>, QueryRejection>,
) -> Result<Json<RulePreview>, ApiError> {
    let Query(query) = query.map_err(|_| {
        ApiError::bad_request("Ask for a program, or for websites and maybe a device.")
    })?;
    let subject = match (query.program, query.names, query.device_id) {
        (Some(program), None, _) => RuleSubject::Program { program },
        (None, Some(names), device_id) => RuleSubject::Websites {
            names: names.split(',').map(str::to_owned).collect(),
            device_id,
        },
        (None, None, Some(device_id)) => RuleSubject::Device { device_id },
        _ => {
            return Err(ApiError::bad_request(
                "Ask for a program, for websites, or for a device, not more than one.",
            ));
        }
    };
    let now = state.clock.now();
    let asked = CreateRuleRequest {
        subject,
        action: spiderred_core::api::RuleAction::Block,
        mode: spiderred_core::api::RuleMode::WatchOnly,
        timing: spiderred_core::api::RuleTiming::Always,
    };
    let asked = rules::normalize(&asked, now)?;
    refuse_unblockable_device(&state, &asked.subject)?;
    let to_ms = now.as_millisecond();
    let from_ms = to_ms.saturating_sub(WEEK_MS);
    let preview = match asked.subject {
        RuleSubject::Program { program } => {
            let activity = with_store(&state.store, move |store| {
                store.program_activity(&program, from_ms, to_ms)
            })
            .await?;
            RulePreview {
                bytes_last_week: Some(activity.bytes),
                lookups_last_week: None,
                days_seen: activity.days,
            }
        }
        RuleSubject::Device { device_id } => {
            let (listened, activity) = with_store(&state.store, move |store| {
                let listened = store
                    .sensor_rows(spiderred_core::api::HistoryResolution::Day, from_ms, to_ms)?
                    .iter()
                    .any(|row| row.measured_ms > 0);
                let activity = store.device_lookup_activity(DeviceId(device_id), from_ms, to_ms)?;
                Ok((listened, activity))
            })
            .await?;
            RulePreview {
                bytes_last_week: None,
                lookups_last_week: listened.then_some(activity.lookups),
                days_seen: activity.days,
            }
        }
        RuleSubject::Websites { names, device_id } => {
            let (listened, activity) = with_store(&state.store, move |store| {
                let listened = store
                    .sensor_rows(spiderred_core::api::HistoryResolution::Day, from_ms, to_ms)?
                    .iter()
                    .any(|row| row.measured_ms > 0);
                let activity =
                    store.lookup_activity(&names, device_id.map(DeviceId), from_ms, to_ms)?;
                Ok((listened, activity))
            })
            .await?;
            RulePreview {
                bytes_last_week: None,
                lookups_last_week: listened.then_some(activity.lookups),
                days_seen: activity.days,
            }
        }
    };
    Ok(Json(preview))
}

/// The last changes, newest first.
async fn list_changes(State(state): State<AppState>) -> Result<Json<ChangeList>, ApiError> {
    let items = with_store(&state.store, spiderred_store::Store::list_changes).await?;
    Ok(Json(ChangeList { items }))
}

/// Takes back the newest change that can be undone. 404 for a change that does not exist, 422
/// when it is not the newest one that can be undone or cannot be taken back any more.
async fn undo_change(
    State(state): State<AppState>,
    caller: Caller,
    id: Result<Path<i64>, PathRejection>,
) -> Result<Json<BlockingStatus>, ApiError> {
    caller.require_admin(&state)?;
    let Path(id) = id?;
    let now = state.clock.now();
    let protected: Vec<DeviceId> = state
        .live
        .borrow()
        .devices
        .iter()
        .filter(|device| device.is_router || device.is_this_pc)
        .map(|device| DeviceId(device.id))
        .collect();
    let outcome = with_store(&state.store, move |store| {
        store.undo_change(id, now, &protected)
    })
    .await?;
    match outcome {
        UndoOutcome::Undone { .. } => {
            announce(&state);
            Ok(Json(build_status(&state, &caller).await?))
        }
        UndoOutcome::UnknownChange => Err(ApiError::not_found("There is no change with this id.")),
        UndoOutcome::NotUndoable => {
            // The change may have been marked as gone: let the page look again.
            announce(&state);
            Err(ApiError::cannot_undo())
        }
    }
}
