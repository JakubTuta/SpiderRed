//! HTTP handler for `GET /api/v1/insights` (ADR-026).

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use spiderred_core::api::InsightReport;

use crate::error::ApiError;
use crate::history_routes::read;
use crate::report::gather;
use crate::state::AppState;

pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/api/v1/insights", get(insights))
}

/// The week behind the "Your week" card, and what is worth a look.
async fn insights(State(state): State<AppState>) -> Result<Json<InsightReport>, ApiError> {
    let live = state.live.borrow().clone();
    let settings = *state.settings.borrow();
    let now = state.clock.now();
    let zone = state.time_zone.clone();
    let report = read(&state, move |store| {
        gather(store, &live, settings, now, &zone)
    })
    .await?;
    Ok(Json(report))
}
