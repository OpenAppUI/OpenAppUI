//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║  phase4.7c-integrate — FILTERED "events captured" count witness          ║
//! ║  (live-debug fix #4): the chrome status line counts INSPECTED-app user   ║
//! ║  events, NOT the raw ring size.                                          ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # The contract this pins
//!
//! `current_subscriber_inspected_event_count()` is the human-facing "N events
//! captured" tally the chrome status line shows. It must count ONLY the user's
//! app activity — the SAME `UserEventsOnly` origin-complement projection the
//! Event Log shows: an attributed (`origin != 0`), inspected-origin (NOT the
//! DevTools window), non-instrumentation `Event`. It must NOT count the raw ring
//! size: per-frame render bookkeeping (`present::` / `signal::flush` / `frame` /
//! `paint::` / …) is RECORDED in the ring for the flame/dirty/repaint panes but
//! must NOT climb the status number, so the count does not march on
//! DevTools-only interaction.
//!
//! `current_subscriber_len()` remains the RAW ring size (the FIFO-capacity
//! diagnostic). The two MUST diverge: this witness seeds a ring whose raw length
//! is strictly larger than its inspected-event count.
//!
//! # The three seeded records (the partition)
//!
//! 1. A DevTools-window-origin record → §15.5 origin-drop removes it at
//!    `on_trace`, so it is neither in the ring nor counted.
//! 2. An inspected-origin INSTRUMENTATION record (`present::pass`) → KEPT in the
//!    ring (raw len grows) but EXCLUDED from the count by
//!    `is_render_pipeline_instrumentation_name`.
//! 3. A real inspected `signal::set` Event → the ONE record that counts.
//!
//! ⇒ inspected count == 1, while the raw ring length is strictly larger.
//!
//! # Idiom
//!
//! Reads the REAL shared ring (`current_subscriber_inspected_event_count` /
//! `current_subscriber_len` both go through `with_current_subscriber`), so we
//! install via the production `install_devtools_with` and seed through the
//! canonical `current_subscriber_handle()` mutex under a `TraceOriginScope` —
//! the same shared-ring seeding idiom as
//! `p4_7c_b_eventlog_origin_complement_projection.rs` /
//! `behav_p47c_event_log_datasource_and_bounded_absorption.rs`. The shared ring
//! is append-only across the binary; this is the only test in this file that
//! seeds it, so absolute counts are deterministic. The count is keyed on
//! `devtools_opened_window_raw()`, set here via the test-only setter.

#![cfg(all(
    feature = "devtools",
    feature = "widget-body",
    feature = "__test-support"
))]
#![forbid(unsafe_code)]

use openapp_devtools::{
    current_subscriber_handle, current_subscriber_inspected_event_count, current_subscriber_len,
    install_devtools_with, DevToolsConfig,
};
use openapp_trace::{Subscriber, Trace, TraceOriginScope};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The registered DevTools window — its own records are dropped + never counted.
const DEVTOOLS_WINDOW: u64 = 0x47_0C70;
/// An inspected window — its attributed Events are the ones counted.
const INSPECTED_WINDOW: u64 = 0x47_0C71;

/// Seed one `Trace::Event` named `name` into the SHARED ring under origin
/// `origin`, through the canonical `current_subscriber_handle()` mutex (the SAME
/// ring `current_subscriber_inspected_event_count` reads).
fn seed_event(name: &'static str, origin: u64) {
    let _o = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(origin));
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

// SEAM-TEST-TAXONOMY: cell=subscriber/status × L4; kind=behavioral-witness;
//   mechanism=current_subscriber_inspected_event_count() counts ONLY attributed
//   inspected-origin non-instrumentation Events (the UserEventsOnly complement,
//   keyed on devtools_opened_window_raw), NOT the raw ring size — so a seeded
//   ring containing a dropped DevTools-origin record + a kept inspected-origin
//   `present::pass` instrumentation record + one real inspected `signal::set`
//   reports count == 1 while current_subscriber_len() is strictly larger.
#[test]
fn inspected_event_count_counts_only_real_app_events_not_raw_ring() {
    on_main(|| {
        // Wire the shared ring via the production install path (idempotent
        // OnceLock — first install wins; the handle is the canonical seed+read
        // path the chrome status line reads through).
        let _ = install_devtools_with(DevToolsConfig::default());
        // Declare the DevTools window so (a) the §15.5 origin-drop fires for the
        // DevTools-origin seed and (b) the UserEventsOnly filter excludes it.
        openapp_devtools::__set_devtools_opened_window_raw_for_test(DEVTOOLS_WINDOW);

        let count_before = current_subscriber_inspected_event_count();
        let len_before = current_subscriber_len();

        // (1) DevTools-window-origin record → dropped at on_trace (§15.5): never
        //     in the ring, never counted.
        seed_event("signal::set", DEVTOOLS_WINDOW);
        // (2) Inspected-origin INSTRUMENTATION record → KEPT in the ring (raw len
        //     grows) but EXCLUDED from the count (render bookkeeping).
        seed_event("present::pass", INSPECTED_WINDOW);
        // (3) Real inspected user event → the ONE record that counts.
        seed_event("signal::set", INSPECTED_WINDOW);

        let count_after = current_subscriber_inspected_event_count();
        let len_after = current_subscriber_len();

        // The FILTERED count grew by exactly ONE — only the real inspected
        // signal::set. The DevTools-origin record was dropped; the inspected
        // instrumentation record was excluded.
        assert_eq!(
            count_after - count_before,
            1,
            "current_subscriber_inspected_event_count() must count ONLY the one \
             real inspected-app Event (the signal::set), NOT the DevTools-origin \
             record (dropped) nor the inspected `present::pass` instrumentation \
             (recorded but excluded). Count went {count_before} -> {count_after}. \
             REGRESSION: counting the raw ring (or admitting instrumentation) \
             flips this RED."
        );

        // The RAW ring grew by MORE than the filtered count: the inspected
        // `present::pass` instrumentation record landed in the ring even though
        // it is not a counted user event (the DevTools-origin record did NOT, per
        // §15.5). So raw delta == 2 (present::pass + signal::set), strictly
        // greater than the filtered delta of 1.
        let raw_delta = len_after - len_before;
        assert_eq!(
            raw_delta, 2,
            "the raw ring grew by 2 (the kept inspected `present::pass` \
             instrumentation + the real signal::set); the DevTools-origin record \
             was dropped by §15.5 origin-drop. Got raw delta {raw_delta}."
        );
        assert!(
            raw_delta > (count_after - count_before),
            "current_subscriber_len() (raw ring, here +{raw_delta}) must be \
             strictly larger than current_subscriber_inspected_event_count() \
             (filtered, +{}). If they move together, the status line is counting \
             the raw ring (the fix-#4 regression) instead of inspected events.",
            count_after - count_before
        );

        // Clear the per-test override so it cannot leak into a sibling test.
        openapp_devtools::__set_devtools_opened_window_raw_for_test(0);
    });
}
