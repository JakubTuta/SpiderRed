//! HTTP handler for `GET /api/v1/insights` (ADR-026).

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use spiderred_core::api::InsightReport;

use crate::blocking::with_store;
use crate::error::ApiError;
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
    let zone = state.time_zone.get();
    let filter = state.blocking.filter.current();
    let report = with_store(&state.store, move |store| {
        gather(store, &live, settings, now, &zone, &|name| {
            filter.is_listed(name)
        })
    })
    .await?;
    Ok(Json(report))
}
