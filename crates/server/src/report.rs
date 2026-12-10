//! Gathers what the week report needs from the database and the live view (ADR-026).
//!
//! The rules themselves are in `spiderred_core::insights`. This only reads, so that the endpoint
//! and the weekly summary build the same report.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use spiderred_core::api::{
    HistoryResolution, InsightReport, NamedUsage, ServiceCategory, Settings,
};
use spiderred_core::directory::group_websites;
use spiderred_core::history::NameKind;
use spiderred_core::insights::{InsightFacts, WeekInput, insights, week_report, week_window};
use spiderred_core::live::LiveState;
use spiderred_core::program_files::ProgramFiles;
use spiderred_store::{Store, StoreError};

/// How many programs are read to find the updates among them.
const PROGRAMS_READ: usize = 100;

/// How many websites are read before they are grouped by service.
const WEBSITES_READ: usize = 500;

/// How many websites the report lists.
const WEBSITES_SHOWN: usize = 3;

/// The report for the weeks before `now`. `listed` says whether an enabled block list holds a
/// website name, so that an unknown name on a list is called ads. Blocking: call it off the async
/// runtime.
pub(crate) fn gather(
    store: &Store,
    live: &LiveState,
    settings: Settings,
    now: Timestamp,
    zone: &TimeZone,
    listed: &dyn Fn(&str) -> bool,
) -> Result<InsightReport, StoreError> {
    let window = week_window(now, zone);
    // Rows and names are read from the first to the last millisecond, both included. The week
    // ends where today starts.
    let before_ms = window.before_from.as_millisecond();
    let from_ms = window.from.as_millisecond();
    let last_ms = window.to.as_millisecond().saturating_sub(1);

    let rows = store.usage_rows(HistoryResolution::Day, before_ms, last_ms)?;
    let files = ProgramFiles::from_saved(store.program_files()?);
    let programs: Vec<NamedUsage> = store
        .top_names(
            NameKind::Program,
            HistoryResolution::Day,
            from_ms,
            last_ms,
            PROGRAMS_READ,
        )?
        .into_iter()
        .map(|item| NamedUsage {
            about: files.about(&item.name),
            ..item
        })
        .collect();
    let updates_bytes = programs
        .iter()
        .filter(|program| {
            program
                .about
                .as_ref()
                .is_some_and(|about| about.category == Some(ServiceCategory::Updates))
        })
        .fold(0_u64, |sum, program| {
            sum.saturating_add(program.received_bytes)
                .saturating_add(program.sent_bytes)
        });
    let mut websites = group_websites(
        store.top_names(
            NameKind::Website,
            HistoryResolution::Day,
            from_ms,
            last_ms,
            WEBSITES_READ,
        )?,
        listed,
    );
    websites.truncate(WEBSITES_SHOWN);

    let week = week_report(&WeekInput {
        window,
        rows: &rows,
        history_days: settings.history_days,
        top_programs: &programs,
        top_websites: &websites,
        devices: &live.devices,
    });
    let items = insights(&InsightFacts {
        report: &week,
        settings: &settings,
        devices: &live.devices,
        traffic_available: live.traffic.available,
        updates_bytes,
    });
    Ok(InsightReport { week, items })
}
