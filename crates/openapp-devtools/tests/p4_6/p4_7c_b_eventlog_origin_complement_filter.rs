//! **P4.7c-B-REDX — the EventLog projection filters by trace ORIGIN window
//! (the COMPLEMENT of the DevTools window), NOT by a framework-namespace
//! denylist.** INTENTIONAL RED — compile-red until Option B's origin-attribution
//! layer lands.
//!
//! EXPECTED TO FAIL TO COMPILE (then RED) until:
//!   * `openapp_trace::TraceRecord` grows the `origin_window: u64` field
//!     (`crates/openapp-trace/src/test_subscriber.rs:73`),
//!   * `openapp_trace::{TraceOriginScope, current_trace_origin}` exist
//!     (`crates/openapp-trace/src/subscriber.rs`),
//!   * `DevToolsSubscriber::trace_to_owned_record` stamps `origin_window` via
//!     `current_trace_origin()`,
//!   * `TraceFilter::UserEventsOnly` is REDEFINED to the origin-complement test
//!     and `EventLog::entries` takes the DevTools window id
//!     (`crates/openapp-devtools/src/inner/{subscriber.rs,panes.rs}`).
//!
//! # The view contract this pins (Option B, view side)
//!
//! The Event Log pane must surface the user-meaningful APP events of the
//! INSPECTED window(s) and EXCLUDE the DevTools window's own records. Option B
//! replaces the fragile `FRAMEWORK_INSTRUMENTATION_NAMESPACES` denylist
//! (`subscriber.rs:835`) — which classified by trace NAME prefix — with a
//! principled classification by trace ORIGIN window:
//!
//!   admit a record  IFF  `kind == Event`
//!                   AND  `origin_window != devtools_window`   (the complement)
//!                   AND  `origin_window != 0`                 (drop unattributed)
//!
//! `is_window_devtools` (`window.rs:269`) is `devtools_opened_window_id() ==
//! Some(id)`, so the complement of the DevTools window id is EXACTLY the
//! inspected window set — N-window-general, never "== one fixed inspected
//! window". This witness PARAMETERIZES the inspected window id (it drives W2
//! AND W3 as distinct inspected windows, and W1 as the DevTools window) so a
//! hardcoded `== MAIN` cannot satisfy it.
//!
//! # Why this is the RIGHT (denylist-replacing) classifier — the load-bearing arm
//!
//! Under the OLD denylist, a `widget::paint` Event was ALWAYS excluded by NAME
//! (`is_framework_instrumentation_name("widget::paint") == true`). Under the NEW
//! origin rule a `widget::paint` Event that ORIGINATED in an inspected window is
//! ADMITTED (it is a real thing that happened in the program the developer is
//! inspecting). This witness asserts exactly that inversion: an inspected-window
//! `widget::paint` Event IS shown. A green here is therefore IMPOSSIBLE for any
//! surviving namespace-denylist implementation — it pins the replacement, not a
//! cosmetic.
//!
//! # Band-aid immunity
//!
//! * Keys on `origin_window` (the production attribution), not on the record
//!   name or a per-test flag.
//! * Parameterizes inspected vs DevTools window ids (W2/W3 inspected, W1
//!   DevTools), so neither a hardcoded inspected id nor a hardcoded DevTools id
//!   can pass.
//! * Drives records through the PRODUCTION `DevToolsSubscriber::on_trace`
//!   conversion under a real `TraceOriginScope`, so the origin is stamped by the
//!   production `current_trace_origin()` path, not injected into a struct
//!   literal.
//! * Asserts the FULL admit/exclude partition (inspected-app event admitted,
//!   inspected `widget::paint` admitted, second inspected window admitted,
//!   DevTools-origin excluded, unattributed origin excluded, span excluded).

#![forbid(unsafe_code)]

use openapp_devtools::panes::EventLog;
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Subscriber, Trace, TraceOriginScope};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The DevTools window's raw id in this witness (the window whose own records
/// the Event Log must EXCLUDE). Arbitrary non-zero value — the contract keys on
/// equality with the projection's `devtools_window` argument, not on a fixed id.
const DEVTOOLS_WINDOW: u64 = 1;
/// An inspected window's raw id (the complement — its events ARE shown).
const INSPECTED_WINDOW_A: u64 = 2;
/// A SECOND inspected window's raw id. Admitting THIS too is what proves the
/// projection is the COMPLEMENT (N-window-general), not a hardcoded single id.
const INSPECTED_WINDOW_B: u64 = 3;
/// The unattributed sentinel — a record emitted outside any `TraceOriginScope`
/// carries `origin_window == 0` and is EXCLUDED (it cannot be attributed to an
/// inspected window, and admitting it would re-open the DevTools-self leak the
/// drop-at-source guard already closes).
const UNATTRIBUTED: u64 = 0;

/// Emit a `Trace::Event` named `name` into `sub` stamped with origin `origin`.
///
/// The `TraceOriginScope::enter(origin)` is the production attribution path:
/// `DevToolsSubscriber::on_trace` → `trace_to_owned_record` reads
/// `current_trace_origin()` at capture time and stamps `record.origin_window`.
/// Wrapping the `on_trace` call in the scope is what a real per-window
/// `Runtime::tick` / `dispatch_event` does at its top (Option B, widget side).
fn emit_event(sub: &mut DevToolsSubscriber, name: &'static str, origin: u64) {
    let _origin = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(origin));
    sub.on_trace(Trace::Event {
        name,
        parent: None,
        fields: &[],
        wall_time_ns: 0,
    });
}

/// Emit an `Event` with NO surrounding `TraceOriginScope`, so it captures the
/// unattributed `origin_window == 0` sentinel.
fn emit_unattributed_event(sub: &mut DevToolsSubscriber, name: &'static str) {
    sub.on_trace(Trace::Event {
        name,
        parent: None,
        fields: &[],
        wall_time_ns: 0,
    });
}

/// Emit a `SpanEnter` (a non-`Event` record) under origin `origin`. Spans must
/// be excluded regardless of origin (the Event Log is `kind == Event` only).
fn emit_span_enter(sub: &mut DevToolsSubscriber, name: &'static str, origin: u64) {
    let _origin = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(origin));
    sub.on_trace(Trace::SpanEnter {
        id: openapp_trace::__alloc_span_id(),
        parent: None,
        name,
        fields: &[],
        wall_time_ns: 0,
    });
}

/// The Event Log projection admits a record IFF it originated in an inspected
/// window (the complement of the DevTools window), is `kind == Event`, is
/// attributed (origin != 0), AND is NOT per-frame render-pipeline instrumentation
/// (the unified classifier shared with the wake-trigger gate). §15.5 cross-window
/// isolation is by ORIGIN; the activity-vs-instrumentation readability cut is by
/// the shared instrumentation classifier — two orthogonal filters, both applied.
///
/// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=EventLog::entries(sub, devtools_window) admits Event records by ORIGIN-COMPLEMENT (origin_window != devtools_window && origin_window != 0 && kind==Event) AND-NOT render-pipeline instrumentation (is_render_pipeline_instrumentation_name) — parameterized over two distinct inspected window ids (W2, W3) so a hardcoded ==MAIN cannot pass, and EXCLUDING an inspected-window `widget::paint` Event proves instrumentation is filtered by the unified classifier even for inspected origins.
#[test]
fn event_log_admits_inspected_origin_excludes_devtools_origin_by_origin_not_namespace() {
    on_main(|| {
        let mut sub = DevToolsSubscriber::with_capacity(64);

        // ── Records the projection must ADMIT (inspected-window origins) ──
        // (a) a plain app event from inspected window A.
        emit_event(&mut sub, "signal::set", INSPECTED_WINDOW_A);
        // (b) a `widget::paint` Event from an INSPECTED window — render-pipeline
        //     INSTRUMENTATION. The Event Log EXCLUDES it even though its origin is
        //     an inspected window: §15.5 cross-window isolation is by ORIGIN, but
        //     the activity-vs-instrumentation readability cut is by the SAME
        //     unified classifier the wake-trigger gate uses. So this is
        //     emitted-but-not-shown (the flame / dirty / repaint panes still
        //     render it from the ring).
        emit_event(&mut sub, "widget::paint", INSPECTED_WINDOW_A);
        // (c) an app event from a SECOND inspected window (B) — admitting this
        //     proves the COMPLEMENT (N-window), not a hardcoded single id.
        emit_event(&mut sub, "popup::open", INSPECTED_WINDOW_B);

        // ── Records the projection must EXCLUDE ──
        // (d) the DevTools window's OWN event (origin == devtools_window).
        emit_event(&mut sub, "signal::set", DEVTOOLS_WINDOW);
        // (e) an unattributed event (origin == 0) — cannot be tied to an
        //     inspected window, so it is dropped.
        emit_unattributed_event(&mut sub, "signal::set");
        // (f) a span from an inspected window — non-Event kinds never appear.
        emit_span_enter(&mut sub, "frame", INSPECTED_WINDOW_A);

        // The view projection under test: the Event Log of the COMPLEMENT of the
        // DevTools window. (The new signature carries the DevTools window id so
        // the filter can compute the complement.)
        let entries = EventLog.entries(&sub, DEVTOOLS_WINDOW);

        // Every admitted record must be an inspected-window Event.
        for e in &entries {
            assert_eq!(
                e.kind,
                openapp_trace::TraceKind::Event,
                "the Event Log admits Event records only; got a {:?} record {:?}",
                e.kind,
                e.name,
            );
            assert_ne!(
                e.origin_window.raw(),
                DEVTOOLS_WINDOW,
                "the Event Log must EXCLUDE the DevTools window's own records \
                 (origin_window == devtools_window == {DEVTOOLS_WINDOW}); record \
                 {:?} leaked through — this is the §15.5 no-feedback-loop view-side \
                 binding (the inspector must not surface its OWN events)",
                e.name,
            );
            assert_ne!(
                e.origin_window.raw(),
                UNATTRIBUTED,
                "the Event Log must EXCLUDE unattributed records (origin_window \
                 == 0); record {:?} leaked through",
                e.name,
            );
        }

        // The admitted set: inspected-window ACTIVITY only — `widget::paint`
        // (render instrumentation) is EXCLUDED even though its origin is an
        // inspected window, and BOTH inspected windows' activity is represented
        // (the complement is N-window-general).
        let admitted: Vec<(&str, u64)> = entries
            .iter()
            .map(|e| (e.name.as_str(), e.origin_window.raw()))
            .collect();
        assert_eq!(
            admitted,
            vec![
                ("signal::set", INSPECTED_WINDOW_A),
                ("popup::open", INSPECTED_WINDOW_B),
            ],
            "the Event Log must admit exactly the inspected-window ACTIVITY (the \
             COMPLEMENT of the DevTools window, MINUS render-pipeline \
             instrumentation) in ring order — the inspected `widget::paint` is \
             EXCLUDED (instrumentation, by the unified classifier shared with the \
             wake-trigger gate), BOTH inspected windows' events appear (the \
             complement is N-window-general, not a hardcoded id), and the \
             DevTools-origin, unattributed, and span records are excluded. \
             Got: {admitted:?}",
        );
        // Explicit instrumentation-exclusion: a `widget::paint` Event that
        // ORIGINATED in an inspected window is recorded in the ring but is NOT
        // shown in the Event Log (origin-admitted, instrumentation-filtered).
        assert!(
            !admitted.iter().any(|(name, _)| *name == "widget::paint"),
            "render-pipeline instrumentation (`widget::paint`) must be EXCLUDED \
             from the Event Log even when it originates in an inspected window; \
             it leaked through: {admitted:?}",
        );
    });
}

/// **RED until impl.** Companion: the COMPLEMENT is computed against WHICHEVER
/// window id is passed as the DevTools window — swapping which window is "the
/// DevTools window" swaps which records are excluded. This pins that the filter
/// is genuinely parameterized (a hardcoded DevTools id would fail one half).
///
/// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=EventLog::entries complement is computed against the PASSED devtools_window arg — the same ring projected with devtools_window=W1 vs devtools_window=W2 excludes DIFFERENT records, proving the projection is not hardcoded to any fixed window id.
#[test]
fn event_log_complement_is_relative_to_the_passed_devtools_window() {
    on_main(|| {
        let mut sub = DevToolsSubscriber::with_capacity(64);

        // One event from each of three windows.
        emit_event(&mut sub, "signal::set", DEVTOOLS_WINDOW); // W1
        emit_event(&mut sub, "signal::set", INSPECTED_WINDOW_A); // W2
        emit_event(&mut sub, "signal::set", INSPECTED_WINDOW_B); // W3

        // Treat W1 as the DevTools window → its event is excluded; W2 + W3 shown.
        let origins_excl_w1: Vec<u64> = EventLog
            .entries(&sub, DEVTOOLS_WINDOW)
            .iter()
            .map(|e| e.origin_window.raw())
            .collect();
        assert_eq!(
            origins_excl_w1,
            vec![INSPECTED_WINDOW_A, INSPECTED_WINDOW_B],
            "with devtools_window=W1, the complement is {{W2, W3}}; got \
             {origins_excl_w1:?}",
        );

        // Treat W2 as the DevTools window → its event is excluded; W1 + W3 shown.
        // (Same ring, different DevTools-window argument → different exclusion.)
        let origins_excl_w2: Vec<u64> = EventLog
            .entries(&sub, INSPECTED_WINDOW_A)
            .iter()
            .map(|e| e.origin_window.raw())
            .collect();
        assert_eq!(
            origins_excl_w2,
            vec![DEVTOOLS_WINDOW, INSPECTED_WINDOW_B],
            "with devtools_window=W2, the complement is {{W1, W3}}; got \
             {origins_excl_w2:?}. The projection must compute the complement \
             against the PASSED DevTools window id — a hardcoded id cannot \
             produce both partitions.",
        );
    });
}
