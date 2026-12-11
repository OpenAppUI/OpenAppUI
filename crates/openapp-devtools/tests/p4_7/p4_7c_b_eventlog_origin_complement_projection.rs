//! **P4.7c-B-REDX — the LIVE Event Log projection over the REAL shared ring
//! filters by trace ORIGIN window (the complement of the DevTools window), in
//! an N-window topology.** INTENTIONAL RED — compile-red until Option B's
//! origin-attribution layer + the origin-complement EventLog projection land.
//!
//! EXPECTED TO FAIL TO COMPILE (then RED) until:
//!   * `TraceRecord.origin_window: u64` exists and is stamped by
//!     `DevToolsSubscriber`'s converter via `current_trace_origin()`,
//!   * `openapp_trace::TraceOriginScope` exists,
//!   * `TraceFilter::UserEventsOnly` is the origin-complement test and
//!     `EventLog::entries` takes the DevTools window id.
//!
//! # Why a SECOND, live-ring witness (complementing the unit filter witness)
//!
//! `p4_7c_b_eventlog_origin_complement_filter` pins the projection contract at
//! the `DevToolsSubscriber` unit level. THIS witness pins the SAME contract over
//! the PROCESS-GLOBAL shared ring that the production pane actually reads
//! (`with_current_subscriber` → `EventLog::entries`), in a 3-window topology, so
//! a unit-only green cannot mask a wiring gap between the shared-ring read path
//! and the new projection signature. It reads the REAL ring, not a hand-built
//! `DevToolsSubscriber`.
//!
//! # The topology (N-window, complement-not-fixed)
//!
//! * W1 = the DevTools window (its records must be EXCLUDED from the log).
//! * W2, W3 = inspected windows (their records ARE shown — the complement).
//!
//! We stamp each seeded record's origin via `TraceOriginScope::enter(window)` —
//! the production attribution path a per-window `Runtime::tick` / `dispatch_event`
//! enters at its top (Option B, widget side). The seeded records carry UNIQUE
//! marker names so the delta is measured against ONLY this witness's records
//! (the shared ring is append-only across the test binary).
//!
//! # The load-bearing arm (denylist replacement)
//!
//! We seed a `widget::paint` Event from an INSPECTED window. Under the retired
//! `FRAMEWORK_INSTRUMENTATION_NAMESPACES` denylist that name was ALWAYS
//! excluded; under the new origin rule it is ADMITTED (it happened in the
//! inspected program). Asserting it appears in the live log is impossible for any
//! surviving namespace-denylist implementation — pinning the replacement.
//!
//! # Band-aid immunity
//!
//! * Reads the REAL shared ring via `with_current_subscriber` + the production
//!   `EventLog::entries`, keyed on `origin_window` (production attribution), not
//!   a per-test flag or a record name.
//! * Three distinct window ids (1 DevTools, 2 inspected) so neither a hardcoded
//!   inspected id nor a hardcoded DevTools id passes.
//! * Includes an inspected `widget::paint` (the namespace-inversion) + an
//!   unattributed (origin 0) exclusion + a DevTools-origin exclusion.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::EventLog;
use openapp_devtools::{
    current_subscriber_handle, install_devtools_with, with_current_subscriber, DevToolsConfig,
};
use openapp_trace::{Subscriber, Trace, TraceKind, TraceOriginScope};

/// W1 — the DevTools window id (records EXCLUDED).
const DEVTOOLS_WINDOW: u64 = 1;
/// W2 — an inspected window id (records SHOWN).
const INSPECTED_WINDOW_A: u64 = 2;
/// W3 — a SECOND inspected window id (records SHOWN — proves the complement).
const INSPECTED_WINDOW_B: u64 = 3;

/// Unique marker prefix so this witness's records are isolable from the
/// append-only shared ring's prior contents.
const MARK: &str = "p4_7c_b_proj::";

/// Push one `Trace::Event` named `name` into the SHARED ring under origin
/// `origin`, through the canonical `current_subscriber_handle()` mutex — the
/// SAME ring `with_current_subscriber` (and the pane) read. The
/// `TraceOriginScope::enter(origin)` stamps `record.origin_window` via the
/// production `current_trace_origin()` capture-time read.
fn seed_event(name: &'static str, origin: u64) {
    let _origin = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(origin));
    let handle =
        current_subscriber_handle().expect("install_devtools_with wired the shared subscriber");
    let mut guard = handle.lock().expect("shared subscriber mutex poisoned");
    guard.on_trace(Trace::Event {
        name,
        parent: None,
        fields: &[],
        wall_time_ns: 0,
    });
}

/// Push one `Trace::Event` with NO surrounding `TraceOriginScope` → it captures
/// the unattributed `origin_window == 0` sentinel (EXCLUDED).
fn seed_unattributed_event(name: &'static str) {
    let handle =
        current_subscriber_handle().expect("install_devtools_with wired the shared subscriber");
    let mut guard = handle.lock().expect("shared subscriber mutex poisoned");
    guard.on_trace(Trace::Event {
        name,
        parent: None,
        fields: &[],
        wall_time_ns: 0,
    });
}

/// **RED until impl.** Over the real shared ring, in a 3-window topology, the
/// live Event Log (complement of the DevTools window) shows the inspected
/// windows' Events — including an inspected `widget::paint` — and excludes the
/// DevTools window's own records + the unattributed record.
///
/// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=ring-contents-witness; mechanism=the LIVE EventLog::entries(sub, devtools_window) over the REAL shared ring (with_current_subscriber) admits inspected-window-origin Events (W2, W3 — including a `widget::paint` that the retired FRAMEWORK_INSTRUMENTATION_NAMESPACES denylist excluded by name) and excludes DevTools-window-origin (W1) + unattributed (origin 0) records, in a 3-window topology so a hardcoded ==MAIN cannot pass — NOT a return-value / getter / per-test flag.
#[test]
fn live_event_log_shows_inspected_window_origins_and_excludes_devtools_origin() {
    on_main(|| {
        // Wire the shared ring (idempotent OnceLock — first install wins; the
        // handle is the canonical read+seed path the pane uses).
        let _ = install_devtools_with(DevToolsConfig::default());

        // ── Seed the topology (unique marker names; origin via TraceOriginScope) ──
        // Inspected-window Events (the complement → SHOWN).
        seed_event(concat!("p4_7c_b_proj::", "signal::set"), INSPECTED_WINDOW_A);
        // The denylist-inversion: an inspected `widget::paint` Event. Excluded
        // by the OLD name denylist; ADMITTED by the NEW origin rule.
        seed_event(
            concat!("p4_7c_b_proj::", "widget::paint"),
            INSPECTED_WINDOW_A,
        );
        // A second inspected window's Event (proves the complement is N-window).
        seed_event(concat!("p4_7c_b_proj::", "popup::open"), INSPECTED_WINDOW_B);
        // DevTools-window-origin Event (EXCLUDED).
        seed_event(concat!("p4_7c_b_proj::", "devtools::self"), DEVTOOLS_WINDOW);
        // Unattributed Event (origin 0 → EXCLUDED).
        seed_unattributed_event(concat!("p4_7c_b_proj::", "orphan"));

        // ── Read the LIVE projection: the Event Log of the complement of W1 ──
        let projected: Vec<(String, u64, TraceKind)> = with_current_subscriber(|sub| {
            EventLog
                .entries(sub, DEVTOOLS_WINDOW)
                .into_iter()
                .filter(|r| r.name.starts_with(MARK))
                .map(|r| (r.name.clone(), r.origin_window.raw(), r.kind.clone()))
                .collect::<Vec<_>>()
        })
        .expect("the shared subscriber is installed");

        // Non-vacuity + partition: exactly the three inspected-window Events,
        // in ring order, each Event-kind and originating in an inspected window.
        assert_eq!(
            projected
                .iter()
                .map(|(name, origin, _)| (name.as_str(), *origin))
                .collect::<Vec<_>>(),
            vec![
                (concat!("p4_7c_b_proj::", "signal::set"), INSPECTED_WINDOW_A),
                (
                    concat!("p4_7c_b_proj::", "widget::paint"),
                    INSPECTED_WINDOW_A
                ),
                (concat!("p4_7c_b_proj::", "popup::open"), INSPECTED_WINDOW_B),
            ],
            "the LIVE Event Log (complement of the DevTools window W1={DEVTOOLS_WINDOW}) \
             must surface exactly the inspected windows' Events in ring order — \
             INCLUDING the inspected `widget::paint` (proving origin-classification \
             REPLACES the framework-namespace denylist) and W3's event (proving the \
             complement is N-window-general) — and EXCLUDE the DevTools-origin \
             `devtools::self` (W1) and the unattributed `orphan` (origin 0). Got: \
             {projected:?}",
        );

        // Defensive: no DevTools-origin or unattributed record slipped past the
        // complement filter (redundant with the equality above but pins the
        // exclusion direction explicitly so a future re-seed cannot hide it).
        for (name, origin, kind) in &projected {
            assert_eq!(*kind, TraceKind::Event, "{name:?} is not an Event record");
            assert_ne!(
                *origin, DEVTOOLS_WINDOW,
                "{name:?} originated in the DevTools window (W1) and must be excluded",
            );
            assert_ne!(
                *origin, 0,
                "{name:?} is unattributed (origin 0) and must be excluded"
            );
        }
    });
}
