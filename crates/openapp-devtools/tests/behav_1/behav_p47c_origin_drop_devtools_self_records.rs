//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║  phase4.7c-integrate — §15.5 ORIGIN-DROP witness (live-debug fix #6).    ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # The contract this pins
//!
//! Per ARCH §15.5 no-feedback-loop, a trace record ORIGINATING in the DevTools
//! window must never enter the inspected ring. The dispatch/tick
//! `DevToolsScopeGuard` (drop-at-source) covers the DevTools window's tick +
//! event dispatch, but NOT the platform's out-of-tick render records — the
//! pre-draw `clear_color` `signal::flush` and the post-draw `present::pass` —
//! which `DevToolsSubscriber::redraw` now stamps with the DevTools window's
//! origin. The fix drops them in `on_trace` itself, BEFORE the wake-epoch bump:
//! a record whose `current_trace_origin() == devtools_opened_window_raw()` (and
//! the devtools window id is set) is dropped entirely — it neither fills the
//! ring (FIFO pressure) nor re-arms the inspected window's repaint.
//!
//! Inspected-window records (a real, NON-DevTools origin) pass through; so do
//! unattributed (origin 0) records — the drop is keyed on a POSITIVE match
//! against the registered DevTools window, not on `!= inspected`.
//!
//! # Idiom
//!
//! The drop logic in `on_trace` consults two PROCESS-GLOBAL sources — the
//! registered DevTools window (`devtools_opened_window_raw()`, set here via the
//! test-only `__set_devtools_opened_window_raw_for_test`) and the ambient trace
//! origin (`current_trace_origin()`, stamped via `TraceOriginScope::enter`).
//! Neither reads anything off `self`, so a HAND-BUILT `DevToolsSubscriber` is a
//! fully ISOLATED observation surface (no shared-ring contamination): we set the
//! globals, drive `on_trace`, and read the local ring directly. Mirrors the
//! `TraceOriginScope::enter(window)` + `__set_devtools_opened_window_raw_for_test`
//! pattern in `behav_p47c_event_log_datasource_and_bounded_absorption.rs`.

#![cfg(all(
    feature = "devtools",
    feature = "widget-body",
    feature = "__test-support"
))]
#![forbid(unsafe_code)]

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Subscriber, Trace, TraceOriginScope};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The registered DevTools window — records carrying THIS origin are dropped.
const DEVTOOLS_WINDOW: u64 = 0x47_0DA0;
/// An inspected window — records carrying this origin are KEPT.
const INSPECTED_WINDOW: u64 = 0x47_0DA1;

/// Drive one `Trace::Event` named `name` through `sub.on_trace` under origin
/// `origin` (stamped via `TraceOriginScope::enter`, the production attribution
/// path the widget runtime enters at the top of its per-window tick/dispatch).
fn on_trace_under_origin(sub: &mut DevToolsSubscriber, name: &'static str, origin: u64) {
    let _o = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(origin));
    sub.on_trace(Trace::Event {
        name,
        parent: None,
        fields: &[],
        wall_time_ns: 0,
    });
}

// SEAM-TEST-TAXONOMY: cell=subscriber/15.5 × L4; kind=ring-contents-witness;
//   mechanism=DevToolsSubscriber::on_trace DROPS (does not enter the ring) a
//   record whose current_trace_origin() equals the registered DevTools window
//   (devtools_opened_window_raw, set via __set_devtools_opened_window_raw_for_test),
//   while an inspected-window-origin record (and an unattributed origin-0 record)
//   pass through — pinning the §15.5 origin-drop that keeps the inspector's OWN
//   out-of-tick render records (clear_color signal::flush / present::pass) out of
//   the inspected ring. NOT a getter / return value / per-test flag.
#[test]
fn devtools_origin_records_are_dropped_inspected_origin_records_are_kept() {
    on_main(|| {
        // Declare the DevTools window so `on_trace`'s §15.5 origin-drop arm
        // (devtools_window != 0 && current_trace_origin() == devtools_window)
        // engages.
        openapp_devtools::__set_devtools_opened_window_raw_for_test(DEVTOOLS_WINDOW);

        // A hand-built, fully isolated ring — the drop logic reads only the
        // process-global devtools-window + ambient trace origin, never `self`.
        let mut sub = DevToolsSubscriber::with_capacity(32);

        // (1) A record originating in the DevTools window — MUST be dropped (its
        //     own out-of-tick render bookkeeping, e.g. the post-draw present::pass
        //     or the pre-draw clear_color signal::flush stamped with the DevTools
        //     origin by `redraw`).
        on_trace_under_origin(&mut sub, "present::pass", DEVTOOLS_WINDOW);
        on_trace_under_origin(&mut sub, "signal::flush", DEVTOOLS_WINDOW);

        // (2) A record originating in an inspected window — MUST be kept.
        on_trace_under_origin(&mut sub, "signal::set", INSPECTED_WINDOW);

        // (3) An unattributed record (no TraceOriginScope → origin 0) — MUST be
        //     kept (the drop is a POSITIVE match against the DevTools window, not
        //     a `!= inspected` exclusion; origin 0 is never the DevTools window).
        sub.on_trace(Trace::Event {
            name: "popup::open",
            parent: None,
            fields: &[],
            wall_time_ns: 0,
        });

        // The DevTools-origin records are ABSENT; the kept records are PRESENT,
        // in order. Read the ring directly (isolated hand-built subscriber).
        let names: Vec<&str> = sub.records().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["signal::set", "popup::open"],
            "§15.5 origin-drop: a record whose origin == the registered DevTools \
             window ({DEVTOOLS_WINDOW:#x}) must NOT enter the inspected ring \
             (dropped in on_trace before the wake-epoch bump), while the \
             inspected-window-origin record and the unattributed record pass \
             through. Got ring names {names:?}. REGRESSION: removing the §15.5 \
             origin-drop arm lets the DevTools window's own render records \
             ('present::pass', 'signal::flush') flood the ring."
        );
        assert_eq!(
            sub.len(),
            2,
            "exactly the two non-DevTools-origin records reached the ring; the \
             two DevTools-origin records were dropped (FIFO pressure relief)."
        );
        // Pin the exclusion direction explicitly: NO DevTools-origin record's
        // distinctive name slipped past the drop.
        assert!(
            !names.contains(&"present::pass") && !names.contains(&"signal::flush"),
            "neither DevTools-origin record ('present::pass' / 'signal::flush') \
             may appear in the inspected ring; got {names:?}"
        );

        // Clear the per-test override so it cannot leak into a sibling test
        // sharing this binary's process-global state.
        openapp_devtools::__set_devtools_opened_window_raw_for_test(0);
    });
}
